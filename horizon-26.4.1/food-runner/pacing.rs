use crate::pack_pacing;

pub fn compare(enabled: bool) {
    for hz in [30, 60, 90, 120, 144] {
        let budget = 1000.0 / hz as f32;
        for active in [false, true] {
            for gpu in [false, true] {
                for level in 0..=2 {
                    for w in [0.50, 0.80, 1.12, 1.35, 1.75, 2.00] {
                        for f in [1.00, 1.25, 2.10, 2.15, 2.25, 3.0] {
                            let work = w * budget;
                            let frame = f * budget;
                            let expected = if !active {
                                u8::from(work > budget * 1.12 || (!gpu && frame > budget * 1.25))
                            } else if work > budget * 1.75 || frame > budget * 2.25 {
                                1
                            } else if gpu && work < budget * 0.80 && frame < budget * 2.15 {
                                3
                            } else if level > 0 && work < budget * 1.35 && frame < budget * 2.10 {
                                2
                            } else { 0 };
                            assert_eq!(pack_pacing::decision(active, level, budget, gpu, work, frame).map(|d| d.0),
                                enabled.then_some(expected));
                        }
                    }
                }
            }
        }
    }
    assert!(pack_pacing::decision(true, 1, 10., true, f32::NAN, 10.).is_none());
}

#[cfg(feature = "wire")]
pub fn switch(t: &mut crate::renderer_pacing::Tuning, version: &str) {
    use crate::graphics::FrameGeneration;
    t.set(FrameGeneration::Auto);
    let extent = [800, 400];
    let [reduce, improve, native] = if std::env::var_os("NCLR_TEST_STREAKS").is_some() {
        if version == "26.3" { [7, 11, 13] } else { [9, 17, 19] }
    } else { [30, 180, 120] };
    for _ in 1..reduce {
        assert!(!t.observe(false, 60, None, 40., 40.));
        assert_eq!(t.extent(extent), [600, 300]);
    }
    assert!(t.observe(false, 60, None, 40., 40.));
    for _ in 1..improve {
        assert!(t.observe(true, 60, None, 10., 18.));
        assert_eq!(t.extent(extent), [600, 300]);
    }
    assert!(t.observe(true, 60, None, 10., 18.));
    assert_eq!(t.extent(extent), extent);
    for _ in 1..native { assert!(t.observe(true, 60, Some(5.), 5., 16.)); }
    assert!(!t.observe(true, 60, Some(5.), 5., 16.));
    // Leave both a non-default quality and a partial reduction for the next pack.
    for _ in 0..5 { assert!(!t.observe(false, 60, None, 40., 40.)); }
    println!("PASS {version} retained presenter thresholds {reduce}/{improve}/{native}");
}
