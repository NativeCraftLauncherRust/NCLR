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

// Snapshot once when preparing an asynchronous request. Both formats must
// belong to the game that initiated it, even if a different pack starts later.
#[derive(Clone, Copy, Debug)]
pub struct PackFormats {
    pub game: &'static str,
    pub protocol: i32,
    pub data_version: i32,
    pub build_time: &'static str,
    pub resources: (i64, i64),
    pub data: (i64, i64),
}

pub fn pack_formats() -> PackFormats {
    match version() {
        5023 => PackFormats {
            game: "26.3",
            protocol: 777,
            data_version: 5023,
            build_time: "Tue Sep 15 11:20:48 UTC 2026",
            resources: (97, 1),
            data: (121, 0),
        },
        _ => PackFormats {
            game: crate::WORLD_VERSION_NAME,
            protocol: horizon_core::version::PROTOCOL_VERSION,
            data_version: crate::WORLD_DATA_VERSION,
            build_time: horizon_core::version::BUILD_TIME,
            resources: horizon_core::version::RESOURCE_PACK_FORMAT,
            data: horizon_core::version::DATA_PACK_FORMAT,
        },
    }
}
