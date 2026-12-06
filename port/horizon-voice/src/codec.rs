//! Opus 编解码：SVC 的音频就是 Opus，48 kHz、20 ms（960 采样）一帧。
//!
//! 用纯 Rust 的 `opus-pure`，所以 iOS 目标不需要 C 工具链，也不需要链 libopus。
//! SVC 的音频是单声道。

use opus_pure::{Application, OpusDecoder, OpusEncoder, MAX_PACKET_BYTES};

/// 采样率。
pub const RATE: i32 = 48_000;
/// 每帧采样数（20 ms）。
pub const FRAME: usize = 960;
/// 60 ms, the frame the microphone path sends: one encode per game tick.
pub const FRAME_60MS: usize = 2880;
/// Frames Opus accepts (2.5/5/10/20/40/60 ms at 48 kHz).
pub const FRAME_SIZES: [usize; 4] = [960, 1920, 2880, 5760];
/// 一帧编码后的字节上限（`AudioUtils.MAX_OPUS_PAYLOAD_SIZE`）。
pub const MAX_PACKET: usize = 1275;

/// 编码器。
pub struct Encoder {
    inner: OpusEncoder,
    packet: Vec<u8>,
}

impl Encoder {
    pub fn new() -> Result<Self, String> {
        let mut inner = OpusEncoder::new(RATE, 1, Application::Voip).map_err(|error| error.to_string())?;
        inner.complexity = 2;
        inner.bitrate_bps = 64_000;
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
        let written = self
            .inner
            .encode(pcm, frame, &mut self.packet)
            .map_err(|error| error.to_string())?;
        if written > MAX_PACKET {
            return Err(format!("opus frame {written} bytes exceeds {MAX_PACKET}"));
        }
        Ok(self.packet[..written].to_vec())
    }
}

/// A bounded encoding worker: game ticks only copy PCM and poll completed packets.
/// Four frames cap queued input at 80 ms; overload drops new input instead of
/// allowing unbounded memory, latency, or blocking the render/tick thread.
pub struct AsyncEncoder {
    input: std::sync::mpsc::SyncSender<Vec<f32>>,
    output: std::sync::mpsc::Receiver<Vec<u8>>,
}

impl AsyncEncoder {
    pub fn new() -> Result<Self, String> {
        let mut encoder = Encoder::new()?;
        let (input, frames) = std::sync::mpsc::sync_channel::<Vec<f32>>(4);
        let (packets, output) = std::sync::mpsc::sync_channel(4);
        std::thread::Builder::new().name("nclr-opus-encode".into()).spawn(move || {
            while let Ok(frame) = frames.recv() {
                if let Ok(packet) = encoder.encode(&frame) {
                    // Never stall the worker when the game stops polling.
                    let _ = packets.try_send(packet);
                }
            }
        }).map_err(|error| error.to_string())?;
        Ok(Self { input, output })
    }

    pub fn submit(&self, pcm: &[f32]) -> bool {
        self.input.try_send(pcm.to_vec()).is_ok()
    }

    pub fn poll(&self) -> Option<Vec<u8>> {
        self.output.try_recv().ok()
    }
}

/// 解码器。
pub struct Decoder {
    inner: OpusDecoder,
    pcm: Vec<f32>,
}

impl Decoder {
    pub fn new() -> Result<Self, String> {
        let inner = OpusDecoder::new(RATE, 1).map_err(|error| error.to_string())?;
        Ok(Self { inner, pcm: vec![0.0; FRAME] })
    }

    /// 解一帧 Opus，返回 960 个单声道 f32。
    pub fn decode(&mut self, packet: &[u8]) -> Result<&[f32], String> {
        let samples = self.inner.decode(packet, FRAME, &mut self.pcm).map_err(|error| error.to_string())?;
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
