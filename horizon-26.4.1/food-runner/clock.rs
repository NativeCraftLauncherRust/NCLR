use crate::baseline_rules;

pub fn compare(enabled: bool) {
    assert_eq!(baseline_rules::remote_time_delta(false), 0);
    assert_eq!(baseline_rules::remote_time_delta(true), 1);
    for running in [true, false] {
        for still in [true, false] {
            assert_eq!(baseline_rules::level_flags(running, still),
                       enabled.then_some((!running && still, true)));
        }
    }
    for partial in [0.0f32, 0.33333334, 0.99999994] {
        for delta in [i64::MIN, -31, -1, 0, 1, 24000, i64::MAX] {
            for rate in [-2.0f32, 0., 0.001, 1., 2.5] {
                let actual = baseline_rules::clock_step(partial, delta, rate);
                let native = f64::from(partial) + delta as f64 * f64::from(rate);
                assert_eq!(actual.map(f64::to_bits), enabled.then_some(native.to_bits()));
            }
        }
    }
    assert_eq!(baseline_rules::clock_step(0., 1, f32::NAN), None);
    assert_eq!(baseline_rules::clock_step(0., 1, f32::INFINITY), None);
}
