// Custom audio source for the caller-scoped voicechat bridge.
// Frames are consumed by the ordinary 20 ms authenticated voice uplink.
const PCM_SAMPLES: usize = 960;
const PCM_BYTES: usize = PCM_SAMPLES * 2;
const PCM_CAPACITY: usize = 6;
const PCM_MAX_AGE: Duration = Duration::from_millis(160);

#[derive(Default)]
struct PcmSource {
    generation: u64,
    state: u8, // 0 microphone, 1 awaiting consent, 2 custom, 3 declined
    frames: std::collections::VecDeque<(Instant, [i16; PCM_SAMPLES])>,
}
impl PcmSource {
    fn reset(&mut self) {
        self.state = 0;
        self.frames.clear();
        self.generation = self.generation.wrapping_add(1);
    }
    fn request(&mut self) -> Option<u64> {
        if matches!(self.state, 1 | 2) {
            return None;
        }
        self.reset();
        self.state = 1;
        Some(self.generation)
    }
    fn confirm(&mut self, generation: u64, allow: bool) {
        if self.state == 1 && self.generation == generation {
            self.state = if allow { 2 } else { 3 };
        }
    }
    fn expire(&mut self, now: Instant) {
        while self
            .frames
            .front()
            .is_some_and(|(t, _)| now.saturating_duration_since(*t) > PCM_MAX_AGE)
        {
            self.frames.pop_front();
        }
    }
    fn push(&mut self, generation: u64, bytes: &[u8], now: Instant) {
        self.expire(now);
        if self.state != 2
            || self.generation != generation
            || bytes.is_empty()
            || bytes.len() % PCM_BYTES != 0
            || bytes.len() / PCM_BYTES > PCM_CAPACITY - self.frames.len()
        {
            return;
        }
        for frame in bytes.chunks_exact(PCM_BYTES) {
            let mut pcm = [0; PCM_SAMPLES];
            for (sample, data) in pcm.iter_mut().zip(frame.chunks_exact(2)) {
                *sample = i16::from_le_bytes([data[0], data[1]]);
            }
            self.frames.push_back((now, pcm));
        }
    }
}
impl Link {
    fn pcm_ready(&self) -> bool {
        self.owner != 0
            && self.started
            && self.state == 2
            && self.cmd[1] != 3
            && self
                .beat
                .is_some_and(|t| t.elapsed() < Duration::from_millis(400))
            && options::opts().mode == 0
    }
}
pub fn pcm_read() -> Vec<u8> {
    // Desktop builds do not advertise a custom input source.
    if !cfg!(any(target_os = "ios", test)) {
        return Vec::new();
    }
    let mut l = LINK.lock().unwrap();
    l.timeout();
    let ready = l.pcm_ready();
    l.pcm.expire(Instant::now());
    if !ready {
        l.pcm.frames.clear();
    }
    let credits = if ready && l.pcm.state == 2 {
        PCM_CAPACITY - l.pcm.frames.len()
    } else {
        0
    };
    let mut out = vec![1, l.pcm.state, credits as u8];
    out.extend(l.pcm.generation.to_le_bytes());
    out
}
pub fn pcm_write(bytes: &[u8]) {
    if !cfg!(any(target_os = "ios", test)) {
        return;
    }
    let mut l = LINK.lock().unwrap();
    l.timeout();
    match bytes {
        [1, 2] => l.pcm.reset(),
        [1, 1] if l.pcm_ready() => {
            if let Some(generation) = l.pcm.request() {
                let token = l.token;
                drop(l);
                #[cfg(target_os = "ios")]
                unsafe {
                    extern "C" {
                        fn svc_allow_pcm(token: u64, generation: u64);
                    }
                    svc_allow_pcm(token, generation);
                }
                #[cfg(not(target_os = "ios"))]
                let _ = (token, generation);
            }
        }
        [1, 3, rest @ ..] if l.pcm_ready() => {
            if let Some((id, frames)) = rest.split_at_checked(8) {
                l.pcm.push(
                    u64::from_le_bytes(id.try_into().unwrap()),
                    frames,
                    Instant::now(),
                );
            }
        }
        _ => {}
    }
}
#[no_mangle]
pub extern "C" fn svc_pcm_confirmed(token: u64, generation: u64, allow: bool) {
    let mut l = LINK.lock().unwrap();
    if l.token == token && l.state == 2 && options::opts().mode == 0 {
        l.pcm.confirm(generation, allow);
    }
}
// Changing microphone mode revokes the custom input instead of silently resuming it.
pub(crate) fn pcm_stop() {
    LINK.lock().unwrap().pcm.reset();
}
pub(crate) enum PcmInput {
    Microphone,
    Custom(Option<(u64, [i16; PCM_SAMPLES])>),
}
pub(crate) fn pcm_input(token: u64) -> PcmInput {
    let mut l = LINK.lock().unwrap();
    if l.token != token {
        return PcmInput::Custom(None);
    }
    if !matches!(l.pcm.state, 1 | 2) {
        return PcmInput::Microphone;
    }
    if !l.pcm_ready() {
        l.pcm.frames.clear();
        return PcmInput::Custom(None);
    }
    l.pcm.expire(Instant::now());
    let generation = l.pcm.generation;
    PcmInput::Custom(
        l.pcm
            .frames
            .pop_front()
            .map(|(_, frame)| (generation, frame)),
    )
}
pub(crate) fn pcm_mic_allowed(token: u64) -> bool {
    let l = LINK.lock().unwrap();
    l.token == token && !matches!(l.pcm.state, 1 | 2)
}
pub(crate) fn pcm_can_send(token: u64, generation: u64) -> bool {
    let l = LINK.lock().unwrap();
    l.token == token && l.pcm.state == 2 && l.pcm.generation == generation && l.pcm_ready()
}

#[cfg(test)]
mod pcm_tests {
    use super::*;
    #[test]
    fn consent_queue_and_generation() {
        let mut source = PcmSource::default();
        let now = Instant::now();
        let id = source.request().unwrap();
        let mut frame = vec![0; PCM_BYTES];
        frame[0..2].copy_from_slice(&(-1234i16).to_le_bytes());
        source.push(id, &frame, now);
        assert!(source.frames.is_empty());
        source.confirm(id.wrapping_add(1), true);
        assert_eq!(source.state, 1);
        source.confirm(id, true);
        source.push(id, &frame[..PCM_BYTES - 1], now);
        assert!(source.frames.is_empty());
        source.push(id, &frame.repeat(PCM_CAPACITY), now);
        assert_eq!(source.frames.len(), PCM_CAPACITY);
        assert_eq!(source.frames[0].1[0], -1234);
        source.push(id, &frame, now);
        assert_eq!(source.frames.len(), PCM_CAPACITY);
        source.expire(now + PCM_MAX_AGE + Duration::from_millis(1));
        assert!(source.frames.is_empty());
        source.reset();
        source.confirm(id, true);
        assert_eq!(source.state, 0);
        let id2 = source.request().unwrap();
        source.confirm(id2, false);
        source.push(id2, &frame, now);
        assert!(source.frames.is_empty());
        assert_eq!(source.state, 3);
    }
}
