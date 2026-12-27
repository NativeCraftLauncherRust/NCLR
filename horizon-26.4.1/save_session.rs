// The client owns ACTIVE. Resolve through its existing lock on every operation
// so clearing a pack cannot leave a second, stale version selector behind.
use std::sync::OnceLock;

static TARGET: OnceLock<fn(i32) -> i32> = OnceLock::new();

pub fn bind(resolve: fn(i32) -> i32) {
    TARGET.get_or_init(|| resolve);
}

static FLUID_TICKS: OnceLock<fn() -> [u16; 3]> = OnceLock::new();

pub fn bind_fluid_ticks(resolve: fn() -> [u16; 3]) {
    FLUID_TICKS.get_or_init(|| resolve);
}

pub fn fluid_delay(lava: bool, fast: bool) -> i32 {
    let delays = FLUID_TICKS.get().map_or([5, 30, 10], |resolve| resolve());
    i32::from(
        delays[if !lava {
            0
        } else if fast {
            2
        } else {
            1
        }],
    )
}

pub fn version() -> i32 {
    let native = crate::WORLD_DATA_VERSION;
    TARGET.get().map_or(native, |resolve| resolve(native))
}

pub fn name() -> &'static str {
    match version() {
        5023 => "26.3",
        _ => crate::WORLD_VERSION_NAME,
    }
}

pub fn last_stack_fixer() -> i32 {
    match version() {
        5023 => 5016,
        _ => 5125,
    }
}
