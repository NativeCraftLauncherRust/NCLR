//! Opus 编解码：SVC 的音频就是 Opus，48 kHz、20 ms（960 采样）一帧。
//!
//! iOS uses upstream libopus; other targets retain the portable Rust backend.
//! SVC 的音频是单声道。

#[cfg(not(any(target_os = "ios", feature = "native-opus")))]
use opus_pure::{Application, OpusDecoder, OpusEncoder};
#[cfg(any(target_os = "ios", feature = "native-opus"))]
use crate::native_opus::{NativeEncoder as OpusEncoder, NativeDecoder as OpusDecoder};
const MAX_PACKET_BYTES: usize = 1275;

/// 采样率。
pub const RATE: i32 = 48_000;
/// 每帧采样数（20 ms）。
pub const FRAME: usize = 960;
/// 60 ms, the frame the microphone path sends: one encode per game tick.
pub const FRAME_60MS: usize = 2880;
/// Frames Opus accepts (2.5/5/10/20/40/60 ms at 48 kHz).
pub const FRAME_SIZES: [usize; 3] = [960, 1920, 2880];
/// 一帧编码后的字节上限（`AudioUtils.MAX_OPUS_PAYLOAD_SIZE`）。
pub const MAX_PACKET: usize = 1275;

/// 编码器。
pub struct Encoder {
    inner: OpusEncoder,
    packet: Vec<u8>,
}

impl Encoder {
    pub fn new() -> Result<Self, String> {
        #[cfg(not(any(target_os = "ios", feature = "native-opus")))]
        let mut inner = OpusEncoder::new(RATE, 1, Application::Voip).map_err(|error| error.to_string())?;
        #[cfg(not(any(target_os = "ios", feature = "native-opus")))]
        { inner.complexity = 2; inner.bitrate_bps = 64_000; }
        #[cfg(any(target_os = "ios", feature = "native-opus"))]
        let inner = OpusEncoder::new()?;
        Ok(Self { inner, packet: vec![0u8; MAX_PACKET_BYTES] })
    }

    /// 把 960 个单声道 f32 编成一帧 Opus。
    pub fn encode(&mut self, pcm: &[f32]) -> Result<Vec<u8>, String> {
        // 20, 40 or 60 ms frames are all legal Opus and decode the same on the other side.
        // Longer frames mean fewer encoder calls per second, which is what keeps the tick
        // thread from being eaten on a phone.
        let frame = pcm.len();
        if !crate::codec::FRAME_SIZES.contains(&frame) {
            return Err(format!("unsupported frame of {frame} samples"));
        }
        #[cfg(not(any(target_os = "ios", feature = "native-opus")))]
        let written = self
            .inner
            .encode(pcm, frame, &mut self.packet)
            .map_err(|error| error.to_string())?;
        #[cfg(any(target_os = "ios", feature = "native-opus"))]
        let written = self.inner.encode(pcm, &mut self.packet)?;
        if written > MAX_PACKET {
            return Err(format!("opus frame {written} bytes exceeds {MAX_PACKET}"));
        }
        Ok(self.packet[..written].to_vec())
    }
}

/// Capture, encode and send on a dedicated thread, independent of game FPS.
/// Queues are bounded; dropping the owner stops the worker without joining a tick.
pub struct AsyncEncoder {
    input: std::sync::mpsc::SyncSender<Vec<f32>>,
    output: std::sync::mpsc::Receiver<Vec<u8>>,
    capture: std::sync::Arc<std::sync::atomic::AtomicU8>,
}
impl AsyncEncoder {
    pub fn new() -> Result<Self, String> { Self::spawn(None) }
    pub fn new_for_link(link: &crate::link::Link) -> Result<Self, String> {
        Self::spawn(Some(link.mic_sender().map_err(|error| error.to_string())?))
    }
    fn spawn(mut sender: Option<crate::link::Link>) -> Result<Self, String> {
        let mut encoder = Encoder::new()?;
        let (input, frames) = std::sync::mpsc::sync_channel::<Vec<f32>>(4);
        let (packets, output) = std::sync::mpsc::sync_channel(8);
        let capture = std::sync::Arc::new(std::sync::atomic::AtomicU8::new(0));
        let state = capture.clone();
        std::thread::Builder::new().name("nclr-voice-capture".into()).spawn(move || {
            let mut pending = Vec::with_capacity(FRAME * 2);
            loop {
                use std::sync::mpsc::RecvTimeoutError;
                let submitted = match frames.recv_timeout(std::time::Duration::from_millis(5)) {
                    Ok(frame) => Some(frame),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => break,
                };
                let mode = state.load(std::sync::atomic::Ordering::Acquire);
                if let Some(frame) = submitted { pending.extend(frame); }
                if mode != 0 {
                    let mut scratch = [0.0; FRAME];
                    // Bound one iteration; 200 ms native ring cannot grow indefinitely.
                    for _ in 0..10 {
                        let Some(n) = crate::mic::read(&mut scratch) else { break };
                        if mode == 2 { pending.extend_from_slice(&scratch[..n]); }
                    }
                    if mode == 1 { pending.clear(); }
                }
                while pending.len() >= FRAME {
                    let frame: Vec<_> = pending.drain(..FRAME).collect();
                    if let Ok(packet) = encoder.encode(&frame) {
                        if let Some(link) = sender.as_mut() {
                            // Recheck mute after encoding, before touching the socket.
                            if state.load(std::sync::atomic::Ordering::Acquire) != 1
                                && link.send_mic(&packet, false).is_ok() {
                                let _ = packets.try_send(Vec::new()); // sent-frame notification
                            }
                        } else { let _ = packets.try_send(packet); }
                    }
                }
            }
        }).map_err(|error| error.to_string())?;
        Ok(Self { input, output, capture })
    }
    pub fn set_capture(&self, live: bool, transmit: bool) {
        self.capture.store(if !live { 0 } else if transmit { 2 } else { 1 }, std::sync::atomic::Ordering::Release);
    }
    pub fn submit(&self, pcm: &[f32]) -> bool { self.input.try_send(pcm.to_vec()).is_ok() }
    pub fn poll(&self) -> Option<Vec<u8>> { self.output.try_recv().ok() }
}

/// 解码器。
pub struct Decoder {
    inner: OpusDecoder,
    pcm: Vec<f32>,
}

impl Decoder {
    pub fn new() -> Result<Self, String> {
        #[cfg(not(any(target_os = "ios", feature = "native-opus")))]
        let inner = OpusDecoder::new(RATE, 1).map_err(|error| error.to_string())?;
        #[cfg(any(target_os = "ios", feature = "native-opus"))]
        let inner = OpusDecoder::new()?;
        Ok(Self { inner, pcm: vec![0.0; 5760] })
    }

    /// 解一帧 Opus，返回 960 个单声道 f32。
    pub fn decode(&mut self, packet: &[u8]) -> Result<&[f32], String> {
        #[cfg(not(any(target_os = "ios", feature = "native-opus")))]
        let samples = self.inner.decode(packet, 5760, &mut self.pcm).map_err(|error| error.to_string())?;
        #[cfg(any(target_os = "ios", feature = "native-opus"))]
        let samples = self.inner.decode(packet, &mut self.pcm)?;
        Ok(&self.pcm[..samples])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(amplitude: f32) -> Vec<f32> {
        (0..FRAME)
            .map(|index| amplitude * (2.0 * std::f32::consts::PI * 440.0 * index as f32 / RATE as f32).sin())
            .collect()
    }

    #[test]
    fn worker_preserves_fifty_consecutive_frames() {
        let encoder = AsyncEncoder::new().unwrap();
        let mut decoder = Decoder::new().unwrap();
        for _ in 0..50 {
            assert!(encoder.submit(&sine(0.2)), "worker input overflow");
            let packet = encoder.output.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
            assert_eq!(decoder.decode(&packet).unwrap().len(), FRAME);
        }
    }

    #[test]
    fn sending_continues_without_game_polling() {
        let server = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        server.set_read_timeout(Some(std::time::Duration::from_secs(2))).unwrap();
        let secret = crate::crypto::Secret::from_bytes(&[0x71; 16]).unwrap();
        let link = crate::link::Link::connect(server.local_addr().unwrap(), secret.clone(), 7).unwrap();
        let encoder = AsyncEncoder::new_for_link(&link).unwrap();
        // Intentionally never poll the output channel (the game may have stalled).
        for _ in 0..50 {
            assert!(encoder.submit(&sine(0.2)));
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let mut buffer = [0u8; 2048];
        for sequence in 0..50 {
            let n = server.recv(&mut buffer).unwrap();
            let envelope = crate::envelope::parse(&buffer[..n]).unwrap();
            let plaintext = secret.decrypt(envelope.body).unwrap();
            let mic = crate::packet::Mic::decode(&plaintext).unwrap();
            assert_eq!(mic.sequence, sequence, "missing or reordered audio");
        }
    }

    #[cfg(feature = "native-opus")]
    #[test]
    fn native_codec_preserves_waveform_and_runs_faster_than_realtime() {
        let mut encoder = Encoder::new().unwrap();
        let mut decoder = Decoder::new().unwrap();
        let input: Vec<f32> = (0..FRAME * 100).map(|i| {
            let t = i as f32 / RATE as f32;
            0.2 * (std::f32::consts::TAU * 440.0 * t).sin()
                + 0.1 * (std::f32::consts::TAU * 1370.0 * t).sin()
        }).collect();
        let start = std::time::Instant::now();
        let mut output = Vec::new();
        for frame in input.chunks_exact(FRAME) {
            let packet = encoder.encode(frame).unwrap();
            output.extend_from_slice(decoder.decode(&packet).unwrap());
        }
        let elapsed = start.elapsed();
        assert_eq!(output.len(), input.len());
        // Account for the codec's lookahead, then measure normalized correlation.
        let mut best = 0.0f64;
        for delay in 0..960 {
            let mut xy = 0.0; let mut xx = 0.0; let mut yy = 0.0;
            for i in 4800..input.len()-960 {
                let x = input[i] as f64; let y = output[i+delay] as f64;
                xy += x*y; xx += x*x; yy += y*y;
            }
            best = best.max(xy / (xx*yy).sqrt());
        }
        eprintln!("official Opus: 2s audio encode+decode {:?}, correlation {:.4}", elapsed, best);
        assert!(best > 0.9, "waveform fidelity: {best}");
        assert!(elapsed < std::time::Duration::from_secs(1), "codec cannot keep up");
    }

    #[test]
    fn stalled_consumer_does_not_block_submissions() {
        let encoder = AsyncEncoder::new().unwrap();
        let frame = sine(0.2);
        let start = std::time::Instant::now();
        for _ in 0..1000 { encoder.submit(&frame); }
        assert!(start.elapsed() < std::time::Duration::from_millis(100));
    }

    #[test]
    fn a_sine_round_trips_through_opus() {
        let mut encoder = Encoder::new().expect("encoder");
        let mut decoder = Decoder::new().expect("decoder");
        let packet = encoder.encode(&sine(0.5)).expect("encode");
        assert!(!packet.is_empty(), "an encoded frame is not empty");
        assert!(packet.len() <= MAX_PACKET, "packet {} bytes", packet.len());
        let decoded = decoder.decode(&packet).expect("decode").to_vec();
        assert_eq!(decoded.len(), FRAME, "20 ms of 48 kHz mono");
        let energy: f32 = decoded.iter().map(|sample| sample * sample).sum();
        assert!(energy > 1.0, "decoded audio is not silence (energy {energy})");
    }

    #[test]
    fn silence_stays_small() {
        let mut encoder = Encoder::new().expect("encoder");
        let packet = encoder.encode(&vec![0.0; FRAME]).expect("encode");
        assert!(packet.len() < 100, "silence is a small packet, got {}", packet.len());
    }

    #[test]
    fn a_wrong_sample_count_is_refused() {
        let mut encoder = Encoder::new().expect("encoder");
        assert!(encoder.encode(&vec![0.0; FRAME - 1]).is_err());
    }

    #[test]
    fn a_corrupt_packet_does_not_panic() {
        let mut decoder = Decoder::new().expect("decoder");
        // 不是合法 Opus 的字节：要么报错，要么解出东西，但不能崩
        let _ = decoder.decode(&[0xFF; 8]);
    }
}
