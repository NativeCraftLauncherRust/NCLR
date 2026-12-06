//! UDP 音频链路：认证、心跳、上下行。
//!
//! 数据报格式见 [`crate::envelope`]；这里只负责「连上、发包、收包」，
//! 抖动缓冲和 Opus 编解码由调用方接。

use std::io;
use std::net::{SocketAddr, UdpSocket};
#[cfg(test)]
use std::time::Duration;

use crate::crypto::Secret;
use crate::envelope;
use crate::packet::{self, PacketKind, Sound};

/// 上行一帧最多多少字节（Opus 上限）。
pub const MAX_FRAME: usize = packet::MAX_OPUS_PAYLOAD;

/// 链路事件。
#[derive(Debug, PartialEq)]
pub enum Event {
    /// 服务端确认认证成功（type 6）。
    Authenticated,
    /// 服务端心跳（type 8）。
    KeepAlive,
    /// 下行声音（type 2/3/4）。
    Sound(Sound),
    /// 服务端要我们回报连通性（type 9）。
    ConnectionCheck,
}

/// 一条已建立的语音链路。
pub struct Link {
    socket: UdpSocket,
    secret: Secret,
    player: u128,
    sequence: i64,
}

impl Link {
    /// 绑定本地端口并连到 `remote`（只建 socket，认证要显式调用）。
    pub fn connect(remote: SocketAddr, secret: Secret, player: u128) -> io::Result<Self> {
        let socket = UdpSocket::bind("0.0.0.0:0")?;
        socket.connect(remote)?;
        socket.set_nonblocking(true)?;
        Ok(Self { socket, secret, player, sequence: 0 })
    }

    /// Independent sending handle for the capture worker (its own sequence).
    pub fn mic_sender(&self) -> io::Result<Self> {
        Ok(Self { socket: self.socket.try_clone()?, secret: self.secret.clone(), player: self.player, sequence: 0 })
    }

    pub fn player(&self) -> u128 {
        self.player
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.socket.local_addr()
    }

    /// 发认证包（type 5）：UUID + 密钥原文，用密钥本身加密。
    pub fn authenticate(&self) -> io::Result<()> {
        let payload = packet::Authenticate { player: self.player, key: *self.secret.as_bytes() }.encode();
        self.send_payload(&payload)
    }

    /// 发给服务端的心跳（type 8）。
    pub fn keep_alive(&self) -> io::Result<()> {
        self.send_payload(&packet::keep_alive())
    }

    /// 回服务端的连通性检查（type 10）。
    /// Ask the server to promote this connection (type 9). Until it answers with an
    /// ack the server keeps the player in `unCheckedConnections` and forwards no audio.
    pub fn connection_check(&self) -> io::Result<()> {
        self.send_payload(&packet::connection_check())
    }

    pub fn connection_check_ack(&self) -> io::Result<()> {
        self.send_payload(&[PacketKind::ConnectionCheckAck.to_byte()])
    }

    /// 发一帧上行音频；序号自增。
    pub fn send_mic(&mut self, data: &[u8], whispering: bool) -> io::Result<()> {
        if data.len() > MAX_FRAME {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "frame too large"));
        }
        let mic = packet::Mic { data: data.to_vec(), sequence: self.sequence, whispering };
        self.sequence = self.sequence.wrapping_add(1);
        self.send_payload(&mic.encode())
    }

    /// Poll one datagram without ever waiting for network input.
    pub fn recv(&mut self) -> Option<Event> {
        let mut buffer = [0u8; envelope::MAX_BODY + 32];
        let read = self.socket.recv(&mut buffer).ok()?;
        let parsed = envelope::parse_clientbound(&buffer[..read])?;
        let plaintext = self.secret.decrypt(parsed.body)?;
        let kind = PacketKind::from_byte(*plaintext.first()?);
        match kind {
            PacketKind::AuthenticateAck => Some(Event::Authenticated),
            PacketKind::KeepAlive => Some(Event::KeepAlive),
            PacketKind::ConnectionCheck => Some(Event::ConnectionCheck),
            // The ack to our check is the server's confirmation: audio may flow now.
            PacketKind::ConnectionCheckAck => Some(Event::Authenticated),
            PacketKind::PlayerSound | PacketKind::GroupSound | PacketKind::LocationSound => {
                packet::decode_sound(&plaintext).map(Event::Sound)
            }
            _ => None,
        }
    }

    fn send_payload(&self, payload: &[u8]) -> io::Result<()> {
        let bytes = envelope::sealed_datagram(self.player, &self.secret, payload);
        self.socket.send(&bytes).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // UDP delivery is asynchronous even over loopback on macOS. Production recv
    // must stay nonblocking; only tests wait for a packet they just sent.
    fn receive_event(link: &mut Link) -> Option<Event> {
        let deadline = std::time::Instant::now() + Duration::from_secs(1);
        loop {
            if let Some(event) = link.recv() { return Some(event); }
            if std::time::Instant::now() >= deadline { return None; }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn server() -> (UdpSocket, SocketAddr) {
        let socket = UdpSocket::bind("127.0.0.1:0").expect("bind");
        let addr = socket.local_addr().expect("addr");
        socket.set_read_timeout(Some(Duration::from_secs(2))).expect("timeout");
        (socket, addr)
    }

    fn sound_payload(kind: PacketKind, distance: Option<f32>) -> Vec<u8> {
        let mut out = Vec::new();
        out.push(kind.to_byte());
        out.extend_from_slice(&5u128.to_be_bytes());
        out.extend_from_slice(&6u128.to_be_bytes());
        envelope::write_varint(2, &mut out);
        out.extend_from_slice(&[0xAA, 0xBB]);
        out.extend_from_slice(&(9i64).to_be_bytes());
        if let Some(value) = distance {
            out.extend_from_slice(&value.to_be_bytes());
        }
        out.push(0);
        out
    }

    fn send_from_server(socket: &UdpSocket, client: SocketAddr, secret: &Secret, payload: &[u8]) {
        let bytes = envelope::sealed_clientbound(secret, payload);
        socket.send_to(&bytes, client).expect("send");
    }

    #[test]
    fn clientbound_voice_decodes_while_microphone_sender_is_active() {
        let (server, address) = server();
        let secret = Secret::from_bytes(&[0x63; 16]).unwrap();
        let mut link = Link::connect(address, secret.clone(), 7).unwrap();
        let mut sender = link.mic_sender().unwrap();
        sender.send_mic(&[1, 2, 3], false).unwrap();
        let mut buffer = [0u8; 2048];
        let (_, client) = server.recv_from(&mut buffer).unwrap();
        let mut encoder = crate::codec::Encoder::new().unwrap();
        let pcm: Vec<_> = (0..crate::codec::FRAME).map(|i|
            0.2 * (std::f32::consts::TAU * 440.0 * i as f32 / 48000.0).sin()).collect();
        let opus = encoder.encode(&pcm).unwrap();
        let mut payload = vec![PacketKind::PlayerSound.to_byte()];
        payload.extend_from_slice(&5u128.to_be_bytes());
        payload.extend_from_slice(&6u128.to_be_bytes());
        envelope::write_varint(opus.len() as u32, &mut payload);
        payload.extend_from_slice(&opus);
        payload.extend_from_slice(&9i64.to_be_bytes());
        payload.extend_from_slice(&48.0f32.to_be_bytes());
        payload.push(0);
        send_from_server(&server, client, &secret, &payload);
        let deadline = std::time::Instant::now() + Duration::from_secs(1);
        let sound = loop {
            if let Some(Event::Sound(sound)) = link.recv() { break sound; }
            assert!(std::time::Instant::now() < deadline, "server voice was discarded");
            std::thread::yield_now();
        };
        let mut decoder = crate::codec::Decoder::new().unwrap();
        let decoded = decoder.decode(&sound.data).unwrap();
        assert_eq!(decoded.len(), crate::codec::FRAME);
        assert!(decoded.iter().map(|v| v*v).sum::<f32>() > 0.1);
    }

    #[test]
    fn idle_poll_never_waits_for_network() {
        let (_server, address) = server();
        let secret = Secret::from_bytes(&[0x42; 16]).unwrap();
        let mut link = Link::connect(address, secret, 1).unwrap();
        let start = std::time::Instant::now();
        for _ in 0..100 { assert_eq!(link.recv(), None); }
        assert!(start.elapsed() < Duration::from_millis(100), "idle polling blocked the game tick");
    }

    #[test]
    fn authenticate_and_receive_a_player_sound() {
        let (server, server_addr) = server();
        let secret = Secret::from_bytes(&[0x42; 16]).unwrap();
        let mut link = Link::connect(server_addr, secret.clone(), 0x1234).expect("link");

        link.authenticate().expect("authenticate");
        let mut buffer = [0u8; 2048];
        let (read, from) = server.recv_from(&mut buffer).expect("server receives auth");
        let plaintext = secret.decrypt(&envelope::parse(&buffer[..read]).expect("parse").body).expect("decrypt");
        assert_eq!(plaintext[0], 5, "authenticate is type 5");
        assert_eq!(&plaintext[1..17], &0x1234u128.to_be_bytes());
        assert_eq!(&plaintext[17..33], &[0x42; 16]);

        send_from_server(&server, from, &secret, &[6]);
        assert_eq!(receive_event(&mut link), Some(Event::Authenticated));

        send_from_server(&server, from, &secret, &sound_payload(PacketKind::PlayerSound, Some(7.5)));
        match receive_event(&mut link) {
            Some(Event::Sound(sound)) => {
                assert_eq!(sound.sequence, 9);
                assert_eq!(sound.distance, Some(7.5));
                assert_eq!(sound.data, vec![0xAA, 0xBB]);
            }
            other => panic!("expected a sound event, got {other:?}"),
        }
    }

    #[test]
    fn group_audio_arrives_without_distance() {
        let (server, server_addr) = server();
        let secret = Secret::from_bytes(&[0x11; 16]).unwrap();
        let mut link = Link::connect(server_addr, secret.clone(), 7).expect("link");
        link.authenticate().expect("auth");
        let mut buffer = [0u8; 2048];
        let (_, from) = server.recv_from(&mut buffer).expect("auth arrives");

        send_from_server(&server, from, &secret, &sound_payload(PacketKind::GroupSound, None));
        match receive_event(&mut link) {
            Some(Event::Sound(sound)) => {
                assert!(sound.is_group());
                assert_eq!(sound.distance, None);
            }
            other => panic!("expected group sound, got {other:?}"),
        }
    }

    #[test]
    fn keep_alive_and_connection_check_round_trip() {
        let (server, server_addr) = server();
        let secret = Secret::from_bytes(&[0x22; 16]).unwrap();
        let mut link = Link::connect(server_addr, secret.clone(), 1).expect("link");
        link.keep_alive().expect("keep alive");
        let mut buffer = [0u8; 2048];
        let (read, from) = server.recv_from(&mut buffer).expect("keep alive arrives");
        let plaintext = secret.decrypt(&envelope::parse(&buffer[..read]).expect("parse").body).expect("decrypt");
        assert_eq!(plaintext, vec![8]);

        send_from_server(&server, from, &secret, &[9]);
        assert_eq!(receive_event(&mut link), Some(Event::ConnectionCheck));
        link.connection_check_ack().expect("ack");
        let (read, _) = server.recv_from(&mut buffer).expect("ack arrives");
        let plaintext = secret.decrypt(&envelope::parse(&buffer[..read]).expect("parse").body).expect("decrypt");
        assert_eq!(plaintext, vec![10]);
    }

    #[test]
    fn mic_frames_increment_the_sequence() {
        let (server, server_addr) = server();
        let secret = Secret::from_bytes(&[0x33; 16]).unwrap();
        let mut link = Link::connect(server_addr, secret.clone(), 1).expect("link");
        link.send_mic(&[1, 2, 3], false).expect("first");
        link.send_mic(&[4, 5], true).expect("second");

        let mut buffer = [0u8; 2048];
        for expected in [0i64, 1] {
            let (read, _) = server.recv_from(&mut buffer).expect("mic arrives");
            let plaintext = secret.decrypt(&envelope::parse(&buffer[..read]).expect("parse").body).expect("decrypt");
            let mic = packet::Mic::decode(&plaintext).expect("mic payload");
            assert_eq!(mic.sequence, expected);
        }
    }

    #[test]
    fn an_oversized_frame_is_refused_locally() {
        let (_server, server_addr) = server();
        let secret = Secret::from_bytes(&[0x44; 16]).unwrap();
        let mut link = Link::connect(server_addr, secret, 1).expect("link");
        let too_big = vec![0u8; MAX_FRAME + 1];
        assert!(link.send_mic(&too_big, false).is_err());
    }

    #[test]
    fn a_foreign_packet_is_ignored_without_a_timeout() {
        let (server, server_addr) = server();
        let secret = Secret::from_bytes(&[0x55; 16]).unwrap();
        let mut link = Link::connect(server_addr, secret.clone(), 1).expect("link");
        link.authenticate().expect("auth");
        let mut buffer = [0u8; 2048];
        let (_, from) = server.recv_from(&mut buffer).expect("auth");
        // 用错的密钥加密：客户端必须安静丢掉
        let wrong = Secret::from_bytes(&[0x99; 16]).unwrap();
        let bytes = envelope::sealed_clientbound(&wrong, &[6]);
        server.send_to(&bytes, from).expect("send");
        assert_eq!(link.recv(), None);
    }
}
