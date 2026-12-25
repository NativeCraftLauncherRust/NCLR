//! Shared regeneration scheduling policy. No native world or mod dependencies.
//! Keep the signed guest decision separate from native health mutation.
pub fn due(
    tick: i32,
    heal: i32,
    food: i32,
    guest: Option<(i32, i32, &dyn Fn([f64; 5]) -> f64)>,
) -> u8 {
    // Invalid host intervals must not panic, including MIN % -1.
    let scheduled = |interval| interval > 0 && tick % interval == 0;
    let fallback = u8::from(scheduled(heal)) | (u8::from(scheduled(food)) << 1);
    let Some((heal, food, schedule)) = guest else { return fallback };
    if !(1..=12000).contains(&heal) || !(1..=12000).contains(&food) {
        return fallback;
    }
    let value = schedule([fallback as f64, tick as f64, heal as f64, food as f64, 0.]);
    if (0.0..=3.0).contains(&value) && value.fract() == 0.0 {
        value as u8
    } else {
        fallback
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_schedule_and_signed_override() {
        for tick in -100000..=100000 {
            let expected = u8::from(tick % 20 == 0) | (u8::from(tick % 10 == 0) << 1);
            assert_eq!(due(tick, 20, 10, None), expected);
            let guest = |a: [f64; 5]| {
                assert_eq!(a, [expected as f64, tick as f64, 13., 7., 0.]);
                (u8::from(tick % 13 == 0) | (u8::from(tick % 7 == 0) << 1)) as f64
            };
            assert_eq!(due(tick, 20, 10, Some((13, 7, &guest))),
                u8::from(tick % 13 == 0) | (u8::from(tick % 7 == 0) << 1));
        }
    }
    #[test]
    fn invalid_guest_decisions_preserve_native_schedule() {
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1., 0.5, 3.5, 4.] {
            assert_eq!(due(10, 20, 10, Some((13, 7, &|_| value))), 2);
        }
        for value in 0..=3 {
            assert_eq!(due(10, 20, 10, Some((13, 7, &|_| value as f64))), value);
        }
    }
    #[test]
    fn invalid_intervals_and_session_isolation() {
        for interval in [i32::MIN, -1, 0] {
            assert_eq!(due(i32::MIN, interval, interval, None), 0);
            assert_eq!(due(10, 20, 10, Some((interval, 7, &|_| panic!("invalid schedule called")))), 2);
        }
        assert_eq!(due(10, 20, 10, Some((13, 7, &|_| 1.))), 1);
        assert_eq!(due(10, 20, 10, None), 2);
        assert_eq!(due(10, 20, 10, Some((17, 11, &|_| 0.))), 0);
    }
}
