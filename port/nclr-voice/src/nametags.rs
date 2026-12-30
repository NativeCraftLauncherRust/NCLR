//! Simple Voice Chat 2.6.28 play payloads. The server reports disabled audio,
//! not whether somebody has locally muted their microphone.
use crate::{options, take};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        LazyLock, Mutex,
    },
    time::{Duration, Instant},
};

const MAX_PLAYERS: usize = 8192;
const HOLD: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameIcon {
    Whisper,
    Speaker,
    Disconnected,
    Group,
    Disabled,
}

impl NameIcon {
    pub fn sprite(self) -> &'static str {
        match self {
            Self::Whisper => "nclr/voice/speaker_whisper",
            Self::Speaker => "nclr/voice/speaker",
            Self::Disconnected => "nclr/voice/disconnected",
            Self::Group => "nclr/voice/group",
            Self::Disabled => "nclr/voice/speaker_off",
        }
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
struct State {
    disabled: bool,
    disconnected: bool,
    group: Option<u128>,
}

pub(crate) struct Peer {
    state: State,
    name: String,
}

#[derive(Default)]
struct Roster {
    players: HashMap<u128, Peer>,
    group: Option<u128>,
    own: u128,
}

pub(crate) enum Update {
    All(HashMap<u128, Peer>),
    Set(u128, Peer),
    Remove(u128),
    Joined(Option<u128>),
}

fn boolean(data: &mut &[u8]) -> Option<bool> {
    match take(data)? {
        [0] => Some(false),
        [1] => Some(true),
        _ => None,
    }
}
fn optional_id(data: &mut &[u8]) -> Option<Option<u128>> {
    if boolean(data)? {
        Some(Some(u128::from_be_bytes(take(data)?)))
    } else {
        Some(None)
    }
}
fn peer(data: &mut &[u8]) -> Option<(u128, Peer)> {
    let disabled = boolean(data)?;
    let disconnected = boolean(data)?;
    let id = u128::from_be_bytes(take(data)?);
    let mut len = 0;
    for shift in [0, 7, 14] {
        let [b] = take(data)?;
        len |= usize::from(b & 127) << shift;
        if b < 128 {
            if len > 3 * 32767 {
                return None;
            }
            let (name, rest) = data.split_at_checked(len)?;
            let name = std::str::from_utf8(name).ok()?;
            if name.encode_utf16().count() > 32767 {
                return None;
            }
            let name = name.chars().filter(|c| !c.is_control()).take(16).collect();
            *data = rest;
            let group = optional_id(data)?;
            return Some((
                id,
                Peer {
                    name,
                    state: State {
                        disabled,
                        disconnected,
                        group,
                    },
                },
            ));
        }
    }
    None
}

// Decode before acquiring session or audio locks. A malformed snapshot must
// never partially replace good state, nor allocate from an unchecked count.
pub(crate) fn decode(channel: &str, mut data: &[u8]) -> Option<Update> {
    let update = match channel {
        "voicechat:states" => {
            let count = u32::from_be_bytes(take(&mut data)?) as usize;
            if count > MAX_PLAYERS || count > data.len() / 20 {
                return None;
            }
            let mut peers = HashMap::with_capacity(count);
            for _ in 0..count {
                let (id, value) = peer(&mut data)?;
                if peers.insert(id, value).is_some() {
                    return None;
                }
            }
            Update::All(peers)
        }
        "voicechat:state" => {
            let (id, value) = peer(&mut data)?;
            Update::Set(id, value)
        }
        "voicechat:remove_state" => Update::Remove(u128::from_be_bytes(take(&mut data)?)),
        "voicechat:joined_group" => {
            let id = optional_id(&mut data)?;
            if boolean(&mut data)? {
                return None;
            } // Bad password: keep previous membership.
            Update::Joined(id)
        }
        _ => return None,
    };
    data.is_empty().then_some(update)
}

static ROSTER: LazyLock<Mutex<Roster>> = LazyLock::new(Default::default);
static REVISION: AtomicU64 = AtomicU64::new(1);

pub(crate) fn clear() {
    *ROSTER.lock().unwrap() = Roster::default();
    REVISION.fetch_add(1, Ordering::Release);
}
pub(crate) fn apply(own: u128, update: Update) {
    let mut roster = ROSTER.lock().unwrap();
    roster.own = own;
    let removed = match &update {
        Update::Remove(id) => Some(*id),
        _ => None,
    };
    roster.update(update);
    REVISION.fetch_add(1, Ordering::Release);
    drop(roster);
    if let Some(id) = removed {
        options::forget_talker(id);
    }
}

impl Roster {
    fn update(&mut self, update: Update) {
        match update {
            Update::All(peers) => {
                self.group = peers.get(&self.own).and_then(|v| v.state.group);
                self.players = peers;
            }
            Update::Set(id, peer) => {
                if id == self.own {
                    self.group = peer.state.group;
                }
                if self.players.len() < MAX_PLAYERS || self.players.contains_key(&id) {
                    self.players.insert(id, peer);
                }
            }
            Update::Remove(id) => {
                if id == self.own {
                    self.group = None;
                }
                self.players.remove(&id);
            }
            Update::Joined(group) => self.group = group,
        }
    }
}

// Fill the existing volume panel's names even for a speaker outside the camera.
pub(crate) fn copy_name(id: u128, out: &mut String) {
    if let Ok(roster) = ROSTER.try_lock() {
        if let Some(peer) = roster.players.get(&id) {
            out.clone_from(&peer.name);
        }
    }
}

#[derive(Default)]
pub struct NameTags {
    revision: u64,
    states: HashMap<u128, State>,
    group: Option<u128>,
    speech: Vec<(u128, Instant, bool)>,
    audio_revision: u64,
    active: bool,
}

impl NameTags {
    // Once per visible HUD frame. The renderer never holds a mutex while
    // measuring names or emitting vertices. On contention keep the last view.
    pub fn refresh(&mut self) {
        if !options::ACTIVE.load(Ordering::Acquire) {
            if self.active {
                self.active = false;
                self.speech.clear();
                self.states.clear();
                self.revision = 0;
                self.audio_revision = 0;
            }
            return;
        }
        let revision = REVISION.load(Ordering::Acquire);
        if self.revision != revision {
            if let Ok(r) = ROSTER.try_lock() {
                self.sync(&r);
                self.revision = revision;
            }
        }
        options::refresh_speech(&mut self.audio_revision, &mut self.speech);
        if !self.speech.is_empty() {
            self.expire(Instant::now());
        }
        self.active = true;
    }

    // Drop expired entries once per frame so silent players never pay for
    // the full history of the volume panel. Retain preserves UUID order.
    fn expire(&mut self, now: Instant) {
        self.speech
            .retain(|&(_, last, _)| now.saturating_duration_since(last) < HOLD);
    }

    fn sync(&mut self, r: &Roster) {
        self.group = r.group;
        self.states.clear();
        self.states
            .extend(r.players.iter().map(|(&id, p)| (id, p.state)));
    }

    pub fn active(&self) -> bool {
        self.active
    }

    pub fn icon(&self, id: u128) -> Option<NameIcon> {
        if !self.active {
            return None;
        }
        if let Ok(i) = self.speech.binary_search_by_key(&id, |s| s.0) {
            return Some(if self.speech[i].2 {
                NameIcon::Whisper
            } else {
                NameIcon::Speaker
            });
        }
        let state = self.states.get(&id)?;
        if state.disconnected {
            Some(NameIcon::Disconnected)
        } else if state.group.is_some() && state.group != self.group {
            Some(NameIcon::Group)
        } else {
            state.disabled.then_some(NameIcon::Disabled)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(id: u128, disabled: bool, disconnected: bool, group: Option<u128>) -> Vec<u8> {
        let mut b = vec![u8::from(disabled), u8::from(disconnected)];
        b.extend(id.to_be_bytes());
        b.extend(b"\x03Ada");
        b.push(u8::from(group.is_some()));
        if let Some(group) = group {
            b.extend(group.to_be_bytes());
        }
        b
    }

    #[test]
    fn full_snapshot_atomicity_and_wire_bounds() {
        let mut bytes = 2i32.to_be_bytes().to_vec();
        bytes.extend(record(7, false, true, None));
        bytes.extend(record(8, true, false, Some(42)));
        for end in 0..bytes.len() {
            assert!(decode("voicechat:states", &bytes[..end]).is_none());
        }
        let mut r = Roster::default();
        r.update(decode("voicechat:states", &bytes).unwrap());
        assert_eq!(r.players.len(), 2);
        assert_eq!(r.players[&8].name, "Ada");
        assert_eq!(r.players[&8].state.group, Some(42));
        assert!(r.players[&7].state.disconnected);
        bytes.push(0);
        assert!(decode("voicechat:states", &bytes).is_none());
        assert!(decode("voicechat:states", &(-1i32).to_be_bytes()).is_none());
        let mut invalid = record(9, false, false, None);
        invalid[18..21].fill(255);
        assert!(decode("voicechat:state", &invalid).is_none());
        let mut long = vec![0; 18];
        long.extend([0x80, 1]);
        long.extend([b'a'; 128]);
        long.push(0);
        r.update(decode("voicechat:state", &long).unwrap());
        assert_eq!(r.players[&0].name.len(), 16);
        r.update(decode("voicechat:states", &[0; 4]).unwrap());
        assert!(r.players.is_empty());
    }

    #[test]
    fn priority_and_exact_talk_timeout() {
        let mut view = NameTags::default();
        let mut roster = Roster::default();
        let now = Instant::now();
        view.active = true;
        assert_eq!(view.icon(7), None);
        for (disabled, disconnected, group, expected) in [
            (false, false, None, None),
            (true, false, None, Some(NameIcon::Disabled)),
            (true, false, Some(42), Some(NameIcon::Group)),
            (true, true, Some(42), Some(NameIcon::Disconnected)),
        ] {
            roster.update(
                decode("voicechat:state", &record(7, disabled, disconnected, group)).unwrap(),
            );
            view.sync(&roster);
            assert_eq!(view.icon(7), expected);
            for whisper in [false, true] {
                view.speech = vec![(7, now, whisper)];
                view.expire(now + Duration::from_millis(249));
                assert_eq!(
                    view.icon(7),
                    Some(if whisper {
                        NameIcon::Whisper
                    } else {
                        NameIcon::Speaker
                    })
                );
                view.expire(now + Duration::from_millis(250));
                assert_eq!(view.icon(7), expected);
            }
        }
    }

    #[test]
    fn expiring_one_player_keeps_the_others_and_their_order() {
        let start = Instant::now();
        let later = start + Duration::from_millis(100);
        let mut view = NameTags {
            active: true,
            speech: vec![(3, later, true), (5, start, true), (9, later, false)],
            ..Default::default()
        };
        view.states.insert(
            5,
            State {
                disabled: true,
                ..Default::default()
            },
        );
        view.expire(start + HOLD);
        assert_eq!(view.speech.len(), 2);
        assert_eq!(view.icon(3), Some(NameIcon::Whisper));
        assert_eq!(view.icon(5), Some(NameIcon::Disabled));
        assert_eq!(view.icon(9), Some(NameIcon::Speaker));
        view.expire(later + HOLD);
        assert!(view.speech.is_empty());
        assert_eq!(view.icon(3), None);
        assert_eq!(view.icon(9), None);
    }

    #[test]
    fn own_group_and_wrong_password() {
        let mut r = Roster::default();
        let mut tags = NameTags {
            active: true,
            ..Default::default()
        };
        r.update(decode("voicechat:state", &record(9, false, false, Some(123))).unwrap());
        let mut joined = vec![1];
        joined.extend(123u128.to_be_bytes());
        joined.push(0);
        r.update(decode("voicechat:joined_group", &joined).unwrap());
        assert!(decode("voicechat:joined_group", &[0, 1]).is_none());
        tags.sync(&r);
        assert_eq!(tags.icon(9), None);
        r.update(decode("voicechat:joined_group", &[0, 0]).unwrap());
        tags.sync(&r);
        assert_eq!(tags.icon(9), Some(NameIcon::Group));
        r.update(decode("voicechat:remove_state", &9u128.to_be_bytes()).unwrap());
        tags.sync(&r);
        assert_eq!(tags.icon(9), None);
    }
}
