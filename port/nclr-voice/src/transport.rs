use super::*;
use aes_gcm::{aead::Aead, Aes128Gcm, KeyInit, Nonce};
use rusty_opus::{Application, OpusDecoder, OpusEncoder};
use std::{
    collections::{HashMap, VecDeque},
    net::UdpSocket,
    time::{Duration, Instant},
};

fn array<'a>(buf: &mut &'a [u8]) -> Option<&'a [u8]> {
    let mut n = 0;
    for shift in [0, 7] {
        let [b] = take::<1>(buf)?;
        n |= usize::from(b & 127) << shift;
        if b < 128 && n <= 2048 {
            let (a, b) = buf.split_at_checked(n)?;
            *buf = b;
            return Some(a);
        }
    }
    None
}
fn put(v: &mut Vec<u8>, s: &[u8]) {
    let n = s.len();
    if n >= 128 {
        v.push(n as u8 | 128);
        v.push((n >> 7) as u8)
    } else {
        v.push(n as u8)
    }
    v.extend(s)
}
fn seal(c: &Aes128Gcm, id: &[u8], p: &[u8]) -> Option<Vec<u8>> {
    let mut iv = [0; 12];
    getrandom::getrandom(&mut iv).ok()?;
    let mut b = iv.to_vec();
    b.extend(c.encrypt(Nonce::from_slice(&iv), p).ok()?);
    let mut out = vec![255];
    out.extend(id);
    put(&mut out, &b);
    Some(out)
}
fn open(c: &Aes128Gcm, mut data: &[u8]) -> Option<Vec<u8>> {
    if take::<1>(&mut data)? != [255] {
        return None;
    }
    let b = array(&mut data)?;
    if !data.is_empty() {
        return None;
    }
    let (iv, ct) = b.split_at_checked(12)?;
    c.decrypt(Nonce::from_slice(iv), ct).ok()
}
struct Stream {
    sender: u128,
    place: space::Placement,
    range: f32,
    decoder: OpusDecoder,
    queue: VecDeque<([f32; 960], bool)>,
    last: Instant,
    seq: i64,
    started: bool,
}
#[derive(Default)]
struct Mixer(HashMap<[u8; 16], Stream>);
impl Mixer {
    fn push(&mut self, mut data: &[u8], kind: u8) -> Option<()> {
        let id = take(&mut data)?;
        let sender = u128::from_be_bytes(take(&mut data)?);
        let place = match kind {
            2 => space::Placement::Player(sender),
            3 => space::Placement::Group,
            4 => space::Placement::Location([
                f64::from_be_bytes(take(&mut data)?),
                f64::from_be_bytes(take(&mut data)?),
                f64::from_be_bytes(take(&mut data)?),
            ]),
            _ => return None,
        };
        let opus = array(&mut data)?;
        let seq = i64::from_be_bytes(take(&mut data)?);
        let range = if kind == 3 {
            1.
        } else {
            f32::from_be_bytes(take(&mut data)?)
        };
        // The first flags bit follows the distance on entity audio only.
        // Keep it with its PCM frame, including during jitter-buffer playback.
        let whisper = kind == 2 && data.first().is_some_and(|flags| flags & 1 != 0);
        if opus.is_empty() {
            return None;
        }
        if !self.0.contains_key(&id) {
            if self.0.len() >= 16 {
                return None;
            }
            self.0.insert(
                id,
                Stream {
                    sender,
                    place: space::Placement::Group,
                    range,
                    decoder: OpusDecoder::new(48000, 1).ok()?,
                    queue: VecDeque::with_capacity(6),
                    last: Instant::now(),
                    seq: i64::MIN,
                    started: false,
                },
            );
        }
        let s = self.0.get_mut(&id)?;
        if seq <= s.seq {
            return None;
        }
        let mut pcm = [0.; 960];
        if s.decoder.decode(opus, 960, &mut pcm).ok()? != 960 {
            return None;
        }
        if s.queue.len() >= 6 {
            s.queue.pop_front();
        }
        s.sender = sender;
        s.place = place;
        s.range = range;
        s.queue.push_back((pcm, whisper));
        s.seq = seq;
        s.last = Instant::now();
        Some(())
    }
    fn mix(&mut self) -> [i16; 1920] {
        let mut out = [0f32; 1920];
        let o = options::opts();
        self.0.retain(|_, s| {
            if s.last.elapsed() > Duration::from_secs(2) {
                return false;
            }
            if !s.started && s.queue.len() < 2 && s.last.elapsed() < Duration::from_millis(35) {
                return true;
            }
            if let Some((f, whisper)) = s.queue.pop_front() {
                s.started = true;
                let [l, r] = space::gains(&s.place, s.range);
                let gain = options::volume(s.sender, whisper) * o.output as f32 / 100.;
                let (l, r) = if o.spatial {
                    (l * gain, r * gain)
                } else {
                    let v = l.max(r) * gain;
                    (v, v)
                };
                for (a, b) in out.chunks_exact_mut(2).zip(f) {
                    a[0] += b * l;
                    a[1] += b * r
                }
            } else {
                s.started = false
            }
            true
        });
        out.map(|v| (v * 30000.) as i16)
    }
}

fn connect(token: u64, targets: impl Iterator<Item = std::net::SocketAddr>) -> Option<UdpSocket> {
    for dst in targets {
        let port = previous_port(token, dst)?;
        let bind = if dst.is_ipv4() { "0.0.0.0" } else { "::" };
        let Ok(sock) = UdpSocket::bind((bind, port)).or_else(|e| {
            if port == 0 {
                Err(e)
            } else {
                UdpSocket::bind((bind, 0))
            }
        }) else {
            continue;
        };
        if sock.connect(dst).is_ok() {
            return remember_port(token, dst, sock.local_addr().ok()?.port()).then_some(sock);
        }
    }
    None
}

pub(super) fn run(token: u64, host: String, bytes: Vec<u8>, ids: [u8; 10]) -> Option<()> {
    let s = parse_secret(&bytes)?;
    // Resolve once per session, before locking the transport or opening audio.
    // A cached secret may be reused, but a replacement must choose its own host.
    use std::net::ToSocketAddrs;
    alive(token)?;
    let target = endpoint::parse(&host, s.port, s.host);
    let mut targets = target
        .to_socket_addrs()
        .ok()?
        .filter(|&dst| endpoint::allowed(&host, dst))
        .peekable();
    if targets.peek().is_none() {
        status(token, 6);
        return None;
    }
    alive(token)?;
    // A fresh worker may already be starting when its predecessor is
    // finishing recv(). Wait only on this worker, never on the game thread.
    // Drop order releases audio and the socket before handing over the port.
    static TRANSPORT: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _transport = TRANSPORT.lock().ok()?;
    // If one address family is unavailable, try the next resolved address.
    let sock = connect(token, targets)?;
    let app = match s.codec {
        0 => Application::Voip,
        1 => Application::Audio,
        2 => Application::RestrictedLowDelay,
        _ => return None,
    };
    let mut enc = OpusEncoder::new(48000, 1, app).ok()?;
    let c = Aes128Gcm::new_from_slice(&s.key).ok()?;
    let send = |p: &[u8]| {
        let b = seal(&c, &s.player, p)?;
        sock.send(&b).ok()
    };
    let mut auth = vec![ids[4]];
    auth.extend(s.player);
    auth.extend(s.key);
    let mut phase = 0;
    let mut next = Instant::now();
    let mut tick = next;
    let mut last = next;
    let mut buf = [0; 2100];
    let mut mixer = Mixer::default();
    let mut seq = 0i64;
    let mut talking = false;
    let mut audio = None;
    let mut gate = options::Gate::default();
    while let Some(ptt) = alive(token) {
        if last.elapsed()
            > Duration::from_millis(if phase == 2 {
                (s.keep_alive as u64 * 10).clamp(5000, 60000)
            } else {
                10000
            })
        {
            status(token, 8 + phase);
            return None;
        }
        if phase < 2 && Instant::now() >= next {
            if phase == 0 {
                send(&auth)?;
            } else {
                send(&[ids[8]])?;
            }
            next = Instant::now() + Duration::from_millis(500);
        }
        if phase == 2 && Instant::now() >= tick {
            tick += Duration::from_millis(20);
            if tick < Instant::now() {
                tick = Instant::now() + Duration::from_millis(20)
            }
            let pcm = mixer.mix();
            let mut input = [0i16; 960];
            let o = options::opts();
            let custom = pcm_input(token);
            let using_mic = matches!(&custom, PcmInput::Microphone);
            let got = device::process(
                &pcm,
                &mut input,
                using_mic && fresh(token) && (o.mode == 1 || (ptt && o.mode != 3)),
            );
            let (tx, generation) = match custom {
                PcmInput::Microphone => (gate.capture(&mut input, o, got, ptt), None),
                PcmInput::Custom(frame) => {
                    // In custom mode we never capture the physical microphone.
                    let present = frame.is_some();
                    let generation = frame.map(|(generation, samples)| {
                        input = samples;
                        generation
                    });
                    let mut custom_opts = o;
                    custom_opts.gate = false;
                    custom_opts.mode = 0;
                    (
                        gate.capture(&mut input, custom_opts, present, present),
                        generation,
                    )
                }
            };
            let allowed = || match generation {
                Some(generation) => pcm_can_send(token, generation),
                None => {
                    using_mic
                        && pcm_mic_allowed(token)
                        && fresh(token)
                        && alive(token).is_some_and(|pressed| pressed || o.mode == 1)
                        && options::opts().mode == o.mode
                }
            };
            let whisper = using_mic && o.mode == 2;
            if tx && allowed() {
                let mut packet = [0; 1275];
                let len = enc
                    .encode(&input.map(|v| v as f32 / 32768.), 960, &mut packet)
                    .ok()?;
                if len + 60 <= s.mtu as usize && allowed() {
                    let mut m = vec![ids[0]];
                    put(&mut m, &packet[..len]);
                    m.extend(seq.to_be_bytes());
                    m.push(whisper as u8);
                    send(&m)?;
                    seq += 1;
                    talking = true;
                }
            } else if talking {
                let mut m = vec![ids[0], 0];
                m.extend(seq.to_be_bytes());
                m.push(whisper as u8);
                send(&m)?;
                seq += 1;
                talking = false;
            }
        }
        // Sleep until the next mix deadline or an incoming packet, whichever comes first.
        let wait = if phase == 2 {
            tick.saturating_duration_since(Instant::now())
                .clamp(Duration::from_millis(1), Duration::from_millis(20))
        } else {
            Duration::from_millis(40)
        };
        sock.set_read_timeout(Some(wait)).ok()?;
        let n = match sock.recv(&mut buf) {
            Ok(n) => n,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                continue
            }
            _ => return None,
        };
        let Some(p) = open(&c, &buf[..n]) else {
            continue;
        };
        let Some((&kind, body)) = p.split_first() else {
            continue;
        };
        if kind == ids[5] && phase == 0 {
            phase = 1;
            next = Instant::now();
            last = next
        } else if kind == ids[9] && phase == 1 {
            phase = 2;
            last = Instant::now();
            if alive(token).is_none() {
                break;
            }
            audio = Some(device::start(token));
            status(token, 2)
        } else if phase == 2 {
            last = Instant::now();
            if kind == ids[7] {
                send(&[kind])?;
            } else if kind == ids[6] && body.len() == 24 {
                send(&p)?;
            } else if ids[1..4].contains(&kind) {
                mixer.push(body, 2 + ids[1..4].iter().position(|id| *id == kind)? as u8);
            }
        }
    }
    drop(audio);
    Some(())
}
#[cfg(test)]
#[path = "tests.rs"]
mod tests;
