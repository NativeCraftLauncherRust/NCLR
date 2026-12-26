// Clients expose static references to mods. Keep those snapshots alive across
// relaunches, with one slot per release, physical side and test flag.
use std::sync::{OnceLock, atomic::{AtomicUsize, Ordering}};

pub struct Environments<T> {
    slots: [OnceLock<T>; 8],
    current: AtomicUsize,
}

impl<T: Eq> Environments<T> {
    pub const fn new() -> Self {
        Self {
            slots: [const { OnceLock::new() }; 8],
            current: AtomicUsize::new(usize::MAX),
        }
    }

    pub fn capture(&self, protocol: i32, dedicated: bool, tests: bool, value: T) {
        let release = match protocol {
            777 => 0,
            779 => 1,
            _ => panic!("unsupported environment protocol"),
        };
        let index = release * 4 + usize::from(dedicated) * 2 + usize::from(tests);
        if let Err(repeated) = self.slots[index].set(value) {
            assert!(self.slots[index].get() == Some(&repeated), "inconsistent runtime metadata");
        }
        self.current.store(index, Ordering::Release);
    }

    pub fn get(&self) -> &T {
        self.slots.get(self.current.load(Ordering::Acquire))
            .and_then(OnceLock::get)
            .expect("runtime environment captured before registration")
    }
}
