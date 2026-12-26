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
