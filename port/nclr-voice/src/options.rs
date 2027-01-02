use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        LazyLock, Mutex,
    },
    time::Instant,
};
pub(super) static ACTIVE: AtomicBool = AtomicBool::new(false);
#[derive(Clone, Copy)]
pub(crate) struct Options {
    pub mode: u8,
    pub input: u8,
    pub output: u8,
    pub threshold: u8,
    pub spatial: bool,
    pub gate: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            mode: 0,
            input: 100,
            output: 100,
            threshold: 40,
            spatial: true,
            gate: true,
        }
    }
}
struct Talker {
    name: String,
    volume: u8,
    last: Instant,
    whisper: bool,
}
#[derive(Default)]
struct Panel {
    options: Options,
    people: BTreeMap<u128, Talker>,
    tx: bool,
    level: u8,
}
static SPEECH_REVISION: AtomicU64 = AtomicU64::new(1);
static PANEL: LazyLock<Mutex<Panel>> = LazyLock::new(Default::default);
pub(crate) fn reset_audio() {
    ACTIVE.store(false, Ordering::Release);
    *PANEL.lock().unwrap() = Panel::default();
    SPEECH_REVISION.fetch_add(1, Ordering::Release);
}
pub(super) fn forget_talker(id: u128) {
    if PANEL.lock().unwrap().people.remove(&id).is_some() {
        SPEECH_REVISION.fetch_add(1, Ordering::Release);
    }
}

pub(super) fn refresh_speech(revision: &mut u64, snapshot: &mut Vec<(u128, Instant, bool)>) {
    let current = SPEECH_REVISION.load(Ordering::Acquire);
    if *revision == current {
        return;
    }
    if let Ok(panel) = PANEL.try_lock() {
        // BTreeMap order allows binary search without sorting or cloning names.
        snapshot.clear();
        snapshot.extend(panel.people.iter().map(|(&id, t)| (id, t.last, t.whisper)));
        *revision = current;
    }
}

pub(crate) fn volume(id: u128, whisper: bool) -> f32 {
    let mut p = PANEL.lock().unwrap();
    if p.people.len() >= 64 && !p.people.contains_key(&id) {
        if let Some(k) = p.people.iter().min_by_key(|(_, v)| v.last).map(|(k, _)| *k) {
            p.people.remove(&k);
        }
    }
    let now = Instant::now();
    let t = p.people.entry(id).or_insert_with(|| Talker {
        name: String::new(),
        volume: 100,
        last: now,
        whisper,
    });
    t.last = now;
    t.whisper = whisper;
    SPEECH_REVISION.fetch_add(1, Ordering::Release);
    t.volume as f32 / 100.
}
pub fn settings_read() -> Vec<u8> {
    let mut p = PANEL.lock().unwrap();
    let o = p.options;
    let mut v = vec![
        o.mode,
        o.input,
        o.output,
        o.threshold,
        o.spatial as u8,
        o.gate as u8,
        p.tx as u8,
        p.level,
    ];
    for (id, t) in &mut p.people {
        if t.name.is_empty() {
            super::nametags::copy_name(*id, &mut t.name);
        }
        v.extend(id.to_be_bytes());
        v.push(t.volume);
        let name = t.name.as_bytes();
        v.push(name.len() as u8);
        v.extend(name)
    }
    v
}
pub fn settings_write(b: &[u8]) {
    if !ACTIVE.load(Ordering::Acquire) {
        return;
    }
    if matches!(b, [0, 0..=3]) {
        super::control::pcm_stop();
    }
    if b == [0, 1] {
        #[cfg(target_os = "ios")]
        {
            extern "C" {
                fn svc_allow_auto(token: u64);
            }
            let token = super::control::current_token();
            unsafe { svc_allow_auto(token) }
        }
        return;
    }
    let mut p = PANEL.lock().unwrap();
    match b {
        [0, x] if matches!(*x, 0 | 2 | 3) => p.options.mode = *x,
        [1, x] => p.options.input = (*x).min(200),
        [2, x] => p.options.output = (*x).min(200),
        [3, x] => p.options.threshold = (*x).clamp(20, 65),
        [4, x] => p.options.spatial = *x != 0,
        [5, x] => p.options.gate = *x != 0,
        [6, x, id @ ..] if id.len() == 16 => {
            if let Some(t) = p
                .people
                .get_mut(&u128::from_be_bytes(id.try_into().unwrap()))
            {
                t.volume = (*x).min(200)
            }
        }
        _ => {}
    }
}
#[no_mangle]
pub extern "C" fn svc_auto_confirmed(token: u64) {
    if super::control::alive(token).is_some() {
        super::control::pcm_stop();
        PANEL.lock().unwrap().options.mode = 1
    }
}
pub(crate) fn opts() -> Options {
    PANEL.lock().unwrap().options
}
#[derive(Default)]
pub(crate) struct Gate {
    hold: u8,
    prev: f32,
    filtered: f32,
}
impl Gate {
    pub fn capture(
        &mut self,
        samples: &mut [i16; 960],
        o: Options,
        got: bool,
        pressed: bool,
    ) -> bool {
        let mut energy = 0.;
        if got {
            for s in samples {
                let x = *s as f32 * o.input as f32 / 100.;
                self.filtered = x - self.prev + 0.989 * self.filtered;
                self.prev = x;
                let v = if o.gate { self.filtered } else { x };
                *s = v as i16;
                energy += v * v;
            }
        }
        let rms = (energy / 960.).sqrt() / 32768.;
        let db = (-20. * rms.max(0.0001).log10()).clamp(0., 80.) as u8;
        if db < o.threshold {
            self.hold = 12
        } else {
            self.hold = self.hold.saturating_sub(1)
        }
        let tx = got
            && match o.mode {
                1 => self.hold > 0,
                0 | 2 => pressed,
                _ => false,
            };
        let mut p = PANEL.lock().unwrap();
        p.tx = tx;
        p.level = 80 - db;
        tx
    }
}
#[test]
fn gate_modes() {
    let mut g = Gate::default();
    let mut o = Options::default();
    let mut s = [0; 960];
    assert!(!g.capture(&mut s, o, true, false));
    o.mode = 1;
    assert!(!g.capture(&mut s, o, true, false));
    o.gate = false;
    assert!(g.capture(&mut [3000; 960], o, true, false));
    for _ in 0..12 {
        g.capture(&mut s, o, true, false);
    }
    assert!(!g.capture(&mut s, o, true, false));
    o.mode = 3;
    assert!(!g.capture(&mut s, o, true, true));
}
