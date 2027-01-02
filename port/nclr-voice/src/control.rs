use super::*;
use std::{
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
#[derive(Default)]
struct Link {
    cached: Option<Vec<u8>>,
    // SVC replies to the original endpoint until its keep-alive expires.
    // Remember the port, never a live socket, while voice is switched off.
    endpoint: Option<(std::net::SocketAddr, u16)>,
    asked: bool,
    inbox: std::collections::VecDeque<Vec<u8>>,
    outbox: Option<(&'static str, Vec<u8>)>,
    announced: bool,
    owner: usize,
    host: String,
    uuid: u128,
    token: u64,
    cmd: [u8; 13],
    state: u8,
    beat: Option<Instant>,
    requested: Option<Instant>,
    started: bool,
    pcm: PcmSource,
}
static LINK: LazyLock<Mutex<Link>> = LazyLock::new(Default::default);
impl Link {
    fn forget_secret(&mut self) {
        if let Some(mut bytes) = self.cached.take() {
            bytes.fill(0)
        }
        self.endpoint = None;
    }
    fn clear_session(&mut self) {
        nametags::clear();
        self.forget_secret();
        self.asked = false;
        self.off();
        self.announced = false
    }
    fn off(&mut self) {
        options::reset_audio();
        self.pcm.reset();
        self.inbox.clear();
        self.outbox = None;
        self.token = self.token.wrapping_add(1);
        self.state = 0;
        self.beat = None;
        self.started = false;
        self.requested = None;
    }
    fn timeout(&mut self) {
        if self.state < 3
            && self
                .beat
                .is_some_and(|t| t.elapsed() > Duration::from_secs(30))
        {
            self.off();
            self.state = 11;
        }
        if !self.started
            && self
                .requested
                .is_some_and(|t| t.elapsed() > Duration::from_secs(8))
        {
            self.off();
            self.state = 5
        }
    }
}
pub fn join(owner: usize, host: String, uuid: u128) {
    let mut l = LINK.lock().unwrap();
    l.clear_session();
    l.owner = owner;
    l.host = host;
    l.uuid = uuid;
}
pub fn leave(owner: usize) {
    let mut l = LINK.lock().unwrap();
    if l.owner == owner {
        l.clear_session();
        l.owner = 0;
        l.host.clear()
    }
}
pub fn read() -> Vec<u8> {
    let mut l = LINK.lock().unwrap();
    l.timeout();
    // Third byte: 0 detached, 1 attached, 2 attached and able to hold uplink
    // without discarding the user's free-microphone mode. Configuration changes
    // clear the voice state but keep the session, so only a real leave revokes
    // the guest's microphone opt-in. Older guests read the first two bytes.
    let attached = match l.owner != 0 {
        false => 0,
        true => 2,
    };
    vec![1, l.state, attached]
}
pub fn command(b: &[u8]) {
    let Ok(cmd) = <[u8; 13]>::try_from(b) else {
        return;
    };
    if cmd[0] != 1
        || cmd[1] > 3
        || cmd[2] == 0
        || cmd[3..]
            .iter()
            .enumerate()
            .any(|(i, k)| *k == 0 || cmd[3..3 + i].contains(k))
    {
        return;
    }
    let mut l = LINK.lock().unwrap();
    l.timeout();
    if cmd[1] == 0 {
        l.off();
        return;
    }
    if l.owner == 0 || l.state >= 3 {
        return;
    }
    if l.state == 0 {
        l.state = 1
    }
    if l.requested.is_some() && l.cmd[2..] != cmd[2..] {
        return;
    }
    if cmd[1] == 3 {
        l.pcm.frames.clear();
    }
    l.cmd = cmd;
    l.beat = Some(Instant::now())
}
pub fn request(owner: usize) -> Option<Vec<u8>> {
    let mut l = LINK.lock().unwrap();
    l.timeout();
    if l.owner != owner || l.state != 1 || l.requested.is_some() {
        return None;
    }
    l.requested = Some(Instant::now());
    if l.cached.is_some() {
        // Serialize cache selection with server-pushed replacements. A copy
        // made before unlocking must never supersede a newer server packet.
        start(&mut l);
        return None;
    }
    l.asked = true;
    Some(i32::from(l.cmd[2]).to_be_bytes().to_vec())
}
pub fn accept(owner: usize, b: &[u8]) {
    let mut l = LINK.lock().unwrap();
    l.timeout();
    if l.owner != owner || !l.asked || l.cached.as_deref() == Some(b) {
        return;
    }
    if let Err(code) = validate(&l, b) {
        if l.state == 1 && !l.started && l.requested.is_some() {
            l.state = code;
        }
        return;
    }
    // On a keep-alive timeout the server invalidates its old secret and
    // sends a replacement over the Minecraft connection without a request.
    // Cache it even while off. Only a currently opted-in session may run.
    l.forget_secret();
    l.cached = Some(b.to_vec());
    if l.requested.is_none() || !matches!(l.state, 1 | 2 | 3 | 8..=10) {
        return;
    }
    if l.started {
        if !l
            .beat
            .is_some_and(|t| t.elapsed() < Duration::from_secs(30))
        {
            return;
        }
        l.token = l.token.wrapping_add(1);
        options::reset_audio();
        l.pcm.reset();
        // A held finger must not turn the mic on in a new session.
        l.cmd[1] = 1;
        l.state = 1;
    }
    start(&mut l);
}

fn validate(l: &Link, b: &[u8]) -> Result<(), u8> {
    let s = parse_secret(b).ok_or(7u8)?;
    if s.player != l.uuid.to_be_bytes() || s.codec > 2 || !(128..=65535).contains(&s.mtu) {
        return Err(7);
    }
    Ok(())
}

fn start(l: &mut Link) {
    let Some(bytes) = l.cached.clone() else {
        return;
    };
    let host = l.host.clone();
    let ids = l.cmd[3..].try_into().unwrap();
    l.started = true;
    let token = l.token;
    if std::thread::Builder::new()
        .name("nclr-voice".into())
        .spawn(move || {
            if transport::run(token, host, bytes, ids).is_none() {
                status(token, 3)
            }
        })
        .is_err()
    {
        l.state = 3
    }
}
pub(crate) fn previous_port(token: u64, dst: std::net::SocketAddr) -> Option<u16> {
    let l = LINK.lock().unwrap();
    if token != l.token || !l.started || l.state != 1 {
        return None;
    }
    Some(
        l.endpoint
            .filter(|(peer, _)| *peer == dst)
            .map_or(0, |(_, port)| port),
    )
}
pub(crate) fn remember_port(token: u64, dst: std::net::SocketAddr, port: u16) -> bool {
    let mut l = LINK.lock().unwrap();
    if token != l.token || !l.started || l.state != 1 {
        return false;
    }
    l.endpoint = Some((dst, port));
    true
}
// Stop uplink promptly without discarding the UDP session or changing
// its source port while an iOS permission sheet stalls game ticks.
pub(crate) fn fresh(token: u64) -> bool {
    let l = LINK.lock().unwrap();
    l.token == token
        && l.started
        && l.state == 2
        // Command 3 holds uplink (menus, death screen) while keeping RX,
        // keep-alives and the chosen speaking mode intact.
        && l.cmd[1] != 3
        && l.beat
            .is_some_and(|b| b.elapsed() < Duration::from_millis(400))
}
pub(crate) fn alive(token: u64) -> Option<bool> {
    let mut l = LINK.lock().unwrap();
    l.timeout();
    (l.token == token && l.started && l.state < 3).then(|| {
        l.cmd[1] == 2
            && l.beat
                .is_some_and(|t| t.elapsed() < Duration::from_millis(400))
    })
}
pub(crate) fn status(token: u64, state: u8) {
    let mut l = LINK.lock().unwrap();
    if l.token == token && l.state < 3 {
        l.state = state;
        if state != 2 {
            l.pcm.reset();
        }
        options::ACTIVE.store(state == 2, std::sync::atomic::Ordering::Release);
    }
}
#[no_mangle]
pub extern "C" fn nclr_voice_denied(token: u64) {
    status(token, 4)
}
#[no_mangle]
pub extern "C" fn nclr_voice_live(token: u64) -> bool {
    alive(token).is_some()
}

#[cfg(any(test, target_os = "ios"))]
pub(crate) fn current_token() -> u64 {
    LINK.lock().unwrap().token
}
include!("groups.rs");
include!("pcm.rs");

#[cfg(test)]
#[test]
fn stalled_guest_expires() {
    let mut link = Link {
        started: true,
        state: 2,
        beat: Some(Instant::now() - Duration::from_secs(31)),
        ..Link::default()
    };
    link.timeout();
    assert_eq!(link.state, 11);
    assert!(!link.started);
}
