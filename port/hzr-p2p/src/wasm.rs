//! WASM network boundary. Socket creation and TLS remain in the iOS/native host.
//! The guest only exchanges bounded frames through callbacks owned by the host.
use serde::{Deserialize, Serialize};

pub const MAX_FRAME: usize = 1 << 20;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct HostFrame {
    pub channel: u8,
    pub payload: Vec<u8>,
}

pub trait HostNetwork {
    fn send(&mut self, frame: HostFrame) -> Result<(), &'static str>;
    fn receive(&mut self) -> Option<HostFrame>;
}

pub fn validate_frame(frame: &HostFrame) -> Result<(), &'static str> {
    if frame.payload.len() > MAX_FRAME {
        return Err("network frame exceeds WASM limit");
    }
    Ok(())
}

pub fn pump<H: HostNetwork>(host: &mut H, outbound: impl IntoIterator<Item = HostFrame>) -> usize {
    let mut sent = 0;
    for frame in outbound {
        if validate_frame(&frame).is_ok() && host.send(frame).is_ok() {
            sent += 1;
        }
    }
    sent
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Mock(Vec<HostFrame>);
    impl HostNetwork for Mock {
        fn send(&mut self, frame: HostFrame) -> Result<(), &'static str> { self.0.push(frame); Ok(()) }
        fn receive(&mut self) -> Option<HostFrame> { self.0.pop() }
    }
    #[test]
    fn rejects_oversized_guest_frame() {
        assert!(validate_frame(&HostFrame { channel: 1, payload: vec![0; MAX_FRAME + 1] }).is_err());
    }
    #[test]
    fn pumps_only_valid_frames() {
        let mut host = Mock(Vec::new());
        assert_eq!(pump(&mut host, [HostFrame { channel: 1, payload: vec![1, 2] }]), 1);
    }
}
