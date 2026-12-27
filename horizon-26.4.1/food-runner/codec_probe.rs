use horizon_world::fluid::{
    FluidKind, FluidState, ModFluidRules, ModFluidType, register_mod_fluid,
};

pub fn check(protocol: i32) {
    let split = protocol == 777;
    let oil = register_mod_fluid(ModFluidType {
        id: "probe:oil".into(),
        flowing_id: "probe:flowing_oil".into(),
        bucket: None,
        rules: ModFluidRules {
            tick_delay: 6,
            drop_off: 2,
            slope_find_distance: 4,
            converts_to_source: false,
        },
    }).unwrap();
    for (source, flow) in [
        (FluidKind::Water, FluidKind::FlowingWater),
        (FluidKind::Lava, FluidKind::FlowingLava),
        (FluidKind::Mod(oil), FluidKind::ModFlowing(oil)),
    ] {
        for raw in [serde_json::json!({"id":source.name()}),
                    serde_json::json!({"id":source.name(),"properties":{"falling":"unknown"}})] {
            assert_eq!(FluidState::from_json(&raw.to_string()).unwrap().falling(), split);
        }
        for amount in 1..=8 {
            for falling in [false, true] {
                if !split && falling != (amount == 8) { continue; }
                let state = FluidState::new(flow, amount, falling);
                let text = state.to_json().unwrap();
                let doc: serde_json::Value = serde_json::from_str(&text).unwrap();
                assert_eq!(doc["id"], if split {flow.name()} else {source.name()});
                assert_eq!(doc["properties"].get("falling").is_some(), split);
                assert_eq!(doc["properties"].get("source").is_some(), !split);
                assert_eq!(FluidState::from_json(&text).unwrap(), state);
            }
        }
        let state = FluidState::new(source, 8, false);
        let text = state.to_json().unwrap();
        assert_eq!(FluidState::from_json(&text).unwrap(), state);
    }
    println!("PASS {protocol} vanilla and mod fluid JSON roundtrip and falling defaults");
}
