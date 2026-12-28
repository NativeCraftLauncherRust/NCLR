//! The selection is a property of a saved row. Only the server's reported
//! protocol is shared by address, and only for the lifetime of a short ping.
use crate::{lang::get_or, multiplayer::ButtonSpec};
use horizon_protocol::{
    PROTOCOL_VERSION as NATIVE,
    adapter::pre_config::{self, CombatMode, supported},
    servers,
};
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

const TTL: Duration = Duration::from_secs(30);
const CAPACITY: usize = 256;
type Destination = (String, u16);

#[derive(Default)]
struct Cache {
    generation: u64,
    rows: HashMap<Destination, (u64, Instant, Option<i32>)>,
}
static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Default::default);

fn key(address: &str) -> Option<Destination> {
    let (host, port) = servers::parse_address(address)?;
    Some((host.to_ascii_lowercase(), port))
}

impl Cache {
    fn begin(&mut self, key: Destination, now: Instant) -> u64 {
        if self.rows.len() >= CAPACITY
            && !self.rows.contains_key(&key)
            && let Some(old) = self
                .rows
                .iter()
                .min_by_key(|(_, v)| v.1)
                .map(|(k, _)| k.clone())
        {
            self.rows.remove(&old);
        }
        self.generation = self.generation.wrapping_add(1);
        self.rows.insert(key, (self.generation, now, None));
        self.generation
    }
    fn finish(&mut self, key: &Destination, ticket: u64, reported: Option<i32>, now: Instant) {
        if let Some(v) = self.rows.get_mut(key)
            && v.0 == ticket
        {
            v.1 = now;
            v.2 = reported;
        }
    }
    fn read(&self, key: &Destination, now: Instant) -> Option<i32> {
        self.rows
            .get(key)
            .filter(|v| now.saturating_duration_since(v.1) < TTL)
            .and_then(|v| v.2)
    }
}

pub(crate) fn begin(address: &str) -> Option<u64> {
    let target = key(address)?;
    Some(CACHE.lock().unwrap().begin(target, Instant::now()))
}
pub(crate) fn report(address: &str, ticket: Option<u64>, number: i64) {
    if let (Some(key), Some(ticket)) = (key(address), ticket) {
        CACHE
            .lock()
            .unwrap()
            .finish(&key, ticket, i32::try_from(number).ok(), Instant::now());
    }
}
pub(crate) fn reported(address: &str) -> Option<i32> {
    let target = key(address)?;
    CACHE.lock().unwrap().read(&target, Instant::now())
}

fn choose(
    enabled: bool,
    manual: Option<i32>,
    probe: impl FnOnce() -> Option<i32>,
) -> Result<i32, &'static str> {
    if !enabled {
        return Ok(NATIVE);
    }
    if let Some(p) = manual {
        return supported(p)
            .then_some(p)
            .ok_or("unsupported server protocol");
    }
    // Some proxies hide their version. One native attempt, never a scan.
    Ok(probe().filter(|&p| supported(p)).unwrap_or(NATIVE))
}

pub(crate) fn resolve(
    address: &str,
    manual: Option<i32>,
    transfer: bool,
) -> Result<i32, &'static str> {
    if address.starts_with(crate::net::FRIEND) {
        return Ok(NATIVE);
    }
    if let Some(profile) = horizon_mod_package::mod_list::java_native_profile() {
        // A Java Native Server version selects one exact wire release. Do not
        // ping or fall back to the ordinary native protocol for that profile.
        return Ok(profile.protocol());
    }
    let protocol = choose(crate::net::older_servers_enabled(), manual, || {
        if let Some(p) = reported(address) {
            return Some(p);
        }
        let ticket = begin(address);
        let (response, _) = crate::net::ping(address, Duration::from_secs(5)).ok()?;
        let p = response["version"]["protocol"].as_i64()?;
        report(address, ticket, p);
        i32::try_from(p).ok()
    })?;
    if transfer && protocol < 766 {
        return Err("server does not support Transfer");
    }
    Ok(protocol)
}

pub(crate) fn version(protocol: i32) -> String {
    let range = match protocol {
        4 => "1.7.2–1.7.5",
        5 => "1.7.6–1.7.10",
        47 => "1.8–1.8.9",
        110 => "1.9.3–1.9.4",
        210 => "1.10–1.10.2",
        316 => "1.11.1–1.11.2",
        754 => "1.16.4–1.16.5",
        757 => "1.18–1.18.1",
        760 => "1.19.1–1.19.2",
        763 => "1.20–1.20.1",
        765 => "1.20.3–1.20.4",
        766 => "1.20.5–1.20.6",
        767 => "1.21–1.21.1",
        768 => "1.21.2–1.21.3",
        772 => "1.21.7–1.21.8",
        773 => "1.21.9–1.21.10",
        775 => "26.1–26.1.2",
        _ => pre_config::versions()
            .find(|&(p, _)| p == protocol)
            .map_or("?", |v| v.1),
    };
    range.to_owned()
}
fn auto() -> String {
    get_or("nclr.protocol.auto", "Auto")
}
fn label(p: Option<i32>) -> String {
    match p {
        None => auto(),
        Some(NATIVE) => get_or("nclr.protocol.native", "Native 26.4.1"),
        Some(p) => version(p),
    }
}
pub(crate) fn button(p: Option<i32>) -> String {
    if let Some(profile) = horizon_mod_package::mod_list::java_native_profile() {
        return format!("Fabric · {}", profile.version());
    }
    if !crate::net::older_servers_enabled() {
        return get_or("nclr.protocol.off", "More versions off · 26.4.1");
    }
    format!(
        "{} · {}",
        get_or("nclr.protocol.title", "Server version"),
        label(p)
    )
}
pub(crate) fn detail(address: &str, p: Option<i32>) -> String {
    let status = reported(address);
    let target = horizon_mod_package::mod_list::java_native_profile().map_or_else(
        || choose(crate::net::older_servers_enabled(), p, || status).unwrap_or(NATIVE),
        |profile| profile.protocol(),
    );
    let from = status.map_or_else(|| "?".into(), |v| v.to_string());
    format!(
        "{} {}   {} {} ({target})",
        get_or("nclr.protocol.reported", "Reported"),
        from,
        get_or("nclr.protocol.join", "Join"),
        version(target)
    )
}
pub(crate) fn warning() -> String {
    get_or(
        "nclr.protocol.experimental",
        "Cross-version play is experimental",
    )
}

pub(crate) const PICK: u8 = 66;
pub(crate) const FIRST: u8 = 70;
pub(crate) const PREV: u8 = 85;
pub(crate) const NEXT: u8 = 86;
pub(crate) const CANCEL: u8 = 87;
const PAGE: usize = 15;
fn choices() -> impl Iterator<Item = Option<i32>> {
    std::iter::once(None).chain(pre_config::versions().map(|v| Some(v.0)))
}
pub(crate) fn pages() -> usize {
    choices().count().div_ceil(PAGE)
}
pub(crate) fn page_of(selected: Option<i32>) -> usize {
    choices().position(|p| p == selected).unwrap_or(0) / PAGE
}
pub(crate) fn pick(page: usize, id: u8) -> Option<Option<i32>> {
    if !(FIRST..PREV).contains(&id) || page >= pages() {
        return None;
    }
    choices().nth(page * PAGE + usize::from(id - FIRST))
}
pub(crate) fn buttons(w: f32, h: f32, page: usize, current: Option<i32>) -> Vec<ButtonSpec> {
    let left = (w * 0.5).floor() - 152.;
    let y = (h * 0.5).floor() - 70.;
    let mut buttons = Vec::new();
    for (i, opt) in choices().skip(page * PAGE).take(PAGE).enumerate() {
        let mut title = label(opt);
        if opt == current {
            title = format!("> {title}");
        }
        buttons.push((
            left + (i % 3) as f32 * 103.,
            y + (i / 3) as f32 * 23.,
            98.,
            title,
            true,
            FIRST + i as u8,
        ));
    }
    buttons.push((left, y + 125., 65., "<".into(), page > 0, PREV));
    buttons.push((
        left + 69.,
        y + 125.,
        166.,
        get_or("gui.cancel", "Cancel"),
        true,
        CANCEL,
    ));
    buttons.push((
        left + 239.,
        y + 125.,
        65.,
        ">".into(),
        page + 1 < pages(),
        NEXT,
    ));
    buttons
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn force_off_and_manual_are_probe_free() {
        assert_eq!(choose(false, Some(4), || panic!()), Ok(NATIVE));
        assert_eq!(choose(false, None, || panic!()), Ok(NATIVE));
        assert_eq!(choose(true, Some(777), || panic!()), Ok(777));
        assert_eq!(choose(true, Some(4), || panic!()), Ok(4));
        assert!(choose(true, Some(6), || panic!()).is_err());
        for unknown in [None, Some(-1), Some(9999)] {
            assert_eq!(choose(true, None, || unknown), Ok(NATIVE));
        }
    }
    #[test]
    fn transfers_keep_explicit_choices_without_overwriting_target_status() {
        let address = "transfer.example:25566";
        report(address, begin(address), 768);
        if !crate::net::older_servers_enabled() {
            assert_eq!(resolve(address, Some(767), true), Ok(NATIVE));
            assert_eq!(resolve(address, None, true), Ok(NATIVE));
            return;
        }
        for (p, _) in pre_config::versions() {
            if p >= 766 {
                assert_eq!(resolve(address, Some(p), true), Ok(p));
            } else {
                assert!(resolve(address, Some(p), true).is_err());
            }
        }
        assert!(resolve(address, Some(6), true).is_err());
        assert_eq!(resolve(address, None, true), Ok(768));
        assert_eq!(resolve(address, None, false), Ok(768));
        report(address, begin(address), 765);
        assert!(resolve(address, None, true).is_err());
        assert_eq!(resolve(address, None, false), Ok(765));
    }
    #[test]
    fn every_supported_release_can_be_selected() {
        let choices = choices().collect::<Vec<_>>();
        assert_eq!(choices.len(), 53);
        for (i, &v) in choices.iter().enumerate() {
            let page = page_of(v);
            assert_eq!(pick(page, FIRST + (i % PAGE) as u8), Some(v));
            assert_eq!(choose(true, None, || v), Ok(v.unwrap_or(NATIVE)));
        }
        assert_eq!(pick(pages(), FIRST), None);
    }
    #[test]
    fn status_expires_and_late_results_do_not_overwrite_a_refresh() {
        let mut c = Cache::default();
        let now = Instant::now();
        let k = key("Example.org").unwrap();
        let old = c.begin(k.clone(), now);
        let fresh = c.begin(k.clone(), now);
        c.finish(&k, fresh, Some(763), now);
        c.finish(&k, old, Some(4), now);
        assert_eq!(c.read(&key("example.org:25565").unwrap(), now), Some(763));
        assert_eq!(c.read(&key("example.org:25566").unwrap(), now), None);
        assert_eq!(c.read(&k, now + TTL), None);
    }
}

/// Features of the server at the other end of the socket. The normalization
/// codec used to reach that server may advertise newer capabilities.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Capabilities {
    pub combat: CombatMode,
    pub local_chunk_center: bool,
    pub configuration: bool,
    pub chat_sessions: bool,
    pub chat_limit: usize,
}

impl Capabilities {
    pub(crate) fn for_protocol(protocol: i32) -> Self {
        Self {
            combat: CombatMode::for_protocol(protocol),
            local_chunk_center: protocol < 477,
            configuration: protocol >= 764,
            chat_sessions: protocol >= 761,
            chat_limit: if protocol < 315 { 100 } else { 256 },
        }
    }
}

#[test]
fn capabilities_track_wire_releases() {
    let caps = Capabilities::for_protocol;
    assert!(caps(47).combat.swing_first());
    assert!(!caps(107).combat.swing_first());
    assert_eq!(caps(210).chat_limit, 100);
    assert_eq!(caps(315).chat_limit, 256);
    assert!(caps(404).local_chunk_center);
    assert!(!caps(477).local_chunk_center);
    assert!(!caps(760).chat_sessions);
    assert!(caps(761).chat_sessions);
    assert!(!caps(763).configuration);
    assert!(caps(764).configuration);
}

#[cfg(test)]
mod loopback;

#[test]
#[ignore = "run separately because the launcher profile is process-wide"]
fn java_profiles_pin_the_wire_without_probing() {
    use horizon_mod_package::mod_list::{JavaProfile, set_java_native_profile};
    for (profile, wire) in [(JavaProfile::V26_3, 777), (JavaProfile::V1_21_1, 767)] {
        set_java_native_profile(Some(profile));
        assert_eq!(resolve("example.invalid", Some(47), false), Ok(wire));
        assert_eq!(resolve("example.invalid", None, true), Ok(wire));
        // A transfer can carry a previously saved choice for ordinary play.
        assert_eq!(resolve("example.invalid", Some(768), true), Ok(wire));
        loopback::verify_transfer_handshake(Some(wire));
        assert_eq!(resolve(crate::net::FRIEND, None, false), Ok(NATIVE));
        assert!(button(None).contains(profile.version()));
        assert!(detail("example.invalid", None).contains(&format!("({wire})")));
    }
    set_java_native_profile(None);
}
