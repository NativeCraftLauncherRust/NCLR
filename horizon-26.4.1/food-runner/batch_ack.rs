// test-wire.py inserts the prepared hub handler. Only peer state and
// the congestion signal are simulated here.
mod conn { pub const MEMORY_ADDRESS: &str = "memory"; }
mod hub {
    // CONSTANTS
    struct Guest {
        address: &'static str,
        unacknowledged: u32,
        stale_batches: u32,
        batch_quota: f32,
        chunks_per_tick: f32,
        max_unacknowledged: u32,
    }
    impl Guest { fn is_horizon(&self) -> bool { true } }
    struct Packet { chunks_per_tick: f32 }
    pub fn run(address: &'static str, stale: u32, busy: bool, request: f32) -> (f32,u32) {
        let p = Packet { chunks_per_tick: request };
        let chunk_is_throttled = |_: &Guest| busy;
        let mut guest = Guest { address, stale_batches: stale, unacknowledged: 1,
            batch_quota: 0., chunks_per_tick: 16., max_unacknowledged: 5 };
        (|g: &mut Guest| {
            // ACK_BODY
        })(&mut guest);
        assert_eq!((guest.unacknowledged, guest.batch_quota), (0, 1.));
        (guest.chunks_per_tick, guest.max_unacknowledged)
    }
}

pub fn check(protocol: i32) {
    use hub::run;
    let old = protocol == 777;
    assert_eq!(run("memory", 0, true, 1.), (if old {64.} else {128.}, 10));
    assert_eq!(run("remote", 1, true, 1.), (16., 5));
    assert_eq!(run("remote", 0, true, 500.), if old {(64.,10)} else {(8.,4)});
    assert_eq!(run("remote", 0, false, f32::INFINITY), if old {(64.,10)} else {(32.,6)});
    assert_eq!(run("remote", 0, false, f32::NAN), (0.01, if old {10} else {6}));
}
