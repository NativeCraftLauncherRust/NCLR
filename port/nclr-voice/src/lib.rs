// Simple Voice Chat 2.6.28+26.3. Only the Minecraft payload body.
pub const REQUEST_CHANNEL: &str = "voicechat:request_secret";
pub const RESPONSE_CHANNEL: &str = "voicechat:secret";
pub const REQUEST: [u8; 4] = 20i32.to_be_bytes();

pub struct Session<'a> {
    pub key: [u8; 16],
    pub port: u16,
    pub player: [u8; 16],
    pub codec: u8,
    pub mtu: i32,
    pub distance: f64,
    pub keep_alive: i32,
    pub groups: bool,
    pub host: &'a str,
    pub allow_recording: bool,
}
fn take<const N: usize>(buf: &mut &[u8]) -> Option<[u8; N]> {
    let (head, tail) = buf.split_at_checked(N)?;
    *buf = tail;
    head.try_into().ok()
}
pub fn parse_secret(mut buf: &[u8]) -> Option<Session<'_>> {
    let key = take(&mut buf)?;
    let port = u16::try_from(i32::from_be_bytes(take(&mut buf)?)).ok()?;
    let player = take(&mut buf)?;
    let [codec] = take(&mut buf)?;
    let mtu = i32::from_be_bytes(take(&mut buf)?);
    let distance = f64::from_be_bytes(take(&mut buf)?);
    let keep_alive = i32::from_be_bytes(take(&mut buf)?);
    let groups = take::<1>(&mut buf)?[0] != 0;
    if port == 0 || !distance.is_finite() || mtu <= 0 || keep_alive <= 0 {
        return None;
    }
    let mut len = 0usize;
    for shift in [0, 7, 14] {
        let [b] = take(&mut buf)?;
        len |= usize::from(b & 127) << shift;
        if b < 128 {
            if len > 32767 * 3 || buf.len() != len + 1 {
                return None;
            }
            let host = std::str::from_utf8(&buf[..len]).ok()?;
            if host.encode_utf16().count() > 32767 {
                return None;
            }
            return Some(Session {
                key,
                port,
                player,
                codec,
                mtu,
                distance,
                keep_alive,
                groups,
                host,
                allow_recording: buf[len] != 0,
            });
        }
    }
    None
}
#[test]
fn synthetic_handshake() {
    assert_eq!(REQUEST, [0, 0, 0, 20]);
    let mut b = vec![1; 16];
    b.extend(24454i32.to_be_bytes());
    b.extend([2; 16]);
    b.push(0);
    b.extend(1024i32.to_be_bytes());
    b.extend(48f64.to_be_bytes());
    b.extend(1000i32.to_be_bytes());
    b.extend([1, 0, 0]);
    let s = parse_secret(&b).unwrap();
    assert_eq!(
        (s.port, s.distance, s.groups, s.host),
        (24454, 48., true, "")
    );
    for i in 0..b.len() {
        assert!(parse_secret(&b[..i]).is_none())
    }
    b.truncate(b.len() - 2);
    b.extend([128, 1]);
    b.extend([97; 128]);
    b.push(1);
    assert_eq!(parse_secret(&b).unwrap().host.len(), 128);
    b.push(0);
    assert!(parse_secret(&b).is_none());
}
mod options;
pub use options::{settings_read, settings_write};
mod nametags;
pub use nametags::{NameIcon, NameTags};
mod space;
pub use space::listener;
mod control;
pub use control::*;
mod device;
mod endpoint;
mod transport;
#[cfg(feature = "loopback")]
static FRAMES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
#[cfg(feature = "loopback")]
pub fn loopback_frames() -> usize {
    FRAMES.load(std::sync::atomic::Ordering::Relaxed)
}
