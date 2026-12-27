#[path = "../food_host.rs"]
mod food_host;
mod runtime {
    pub fn engine_config() -> wasmtime::Config {
        let mut cfg = wasmtime::Config::new();
        cfg.target("pulley64").unwrap().memory_reservation(0);
        cfg
    }
}

#[cfg(feature = "wire")]
pub use horizon_core::nbt;
#[cfg(feature = "wire")]
mod region_probe;
#[cfg(feature = "wire")]
mod codec_probe;
#[cfg(feature = "wire")]
include!(concat!(env!("OUT_DIR"), "/store.rs"));
#[cfg(not(feature = "wire"))]
extern crate self as horizon_core;
#[cfg(not(feature = "wire"))]
#[allow(dead_code)]
pub mod nbt { include!(concat!(env!("OUT_DIR"), "/binary_nbt.rs")); }
mod save_probe;
extern crate self as horizon_client_render;
#[path = "../pack_pacing.rs"]
pub mod pack_pacing;
#[cfg(not(feature = "wire"))]
extern crate self as horizon_world;
#[cfg(feature = "wire")]
pub use horizon_world::food;
#[cfg(not(feature = "wire"))]
#[allow(dead_code)]
#[path = "../shared-core/world_simulation.rs"]
pub mod food;
#[cfg(not(feature = "wire"))]
extern crate self as horizon_protocol;
#[cfg(not(feature = "wire"))]
pub const PROTOCOL_VERSION: i32 = 779;
#[path = "../baseline_rules.rs"]
mod baseline_rules;
#[path = "../pack_logic.rs"]
mod pack_logic;

fn install(protocol: i32, path: &std::path::Path) -> Result<(), String> {
    baseline_rules::install_selected(
        protocol,
        path,
        |bytes| {
            let logic = pack_logic::Logic::load(bytes, &["regeneration".into()])?;
            Ok(move |args| logic.call("regeneration", args, 3.))
        },
        dynamic_api::install,
        dynamic_api::dispatch,
        |bytes| {
            let guest = food_host::FoodModule::load(bytes)?;
            Ok(Box::new(move |input, queries| guest.step(input, queries)))
        },
        pack_logic::Logic::clock,
        pack_logic::Logic::pacing,
        pack_logic::Logic::ingress,
    )
}

#[path = "../dynamic_api.rs"]
mod dynamic_api;
mod bridge;
mod parity;
mod clock;
mod pacing;
mod hunger { pub(crate) use crate::baseline_rules; }
mod network;
#[cfg(feature = "wire")]
mod wire;
mod registry;
#[cfg(feature = "wire")]
mod liquid;
mod probe;

#[path = "../shared-core/launch_environment.rs"]
mod launch_environment;

#[cfg(feature = "wire")]
thread_local! {
    static FIX_READS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static FIX_TARGET: std::cell::Cell<Option<i32>> = const { std::cell::Cell::new(None) };
}

#[cfg(feature = "wire")]
fn resolve_save_target(native: i32) -> i32 {
    // Simulate a pack switch immediately after a single-value upgrade starts.
    FIX_TARGET.with(|value| match value.get() {
        None => baseline_rules::save_target(native),
        Some(first) => {
            let count = FIX_READS.with(|r| r.replace(r.get() + 1));
            if count == 0 { first } else if first == 5023 { 5141 } else { 5023 }
        }
    })
}

fn main() {
    #[cfg(feature = "wire")]
    horizon_world::save_session::bind(resolve_save_target);
    #[cfg(feature = "wire")]
    horizon_world::save_session::bind_fluid_registry(baseline_rules::fluid_registry);
    #[cfg(feature = "wire")]
    horizon_world::save_session::bind_fluid_codec(baseline_rules::separate_fluid_holders);
    #[cfg(feature = "wire")]
    horizon_world::save_session::bind_fluid_ticks(baseline_rules::fluid_ticks);
    if let Some(plan) = std::env::var_os("NCLR_VERIFIED_CONTRACTS") {
        bridge::check_catalog_launches(std::path::Path::new(&plan));
    }
    if let Some(root) = std::env::var_os("NCLR_INGRESS_FAILURES") {
        use std::time::Duration;
        for (version, wire) in [("26.3", 777), ("26.4.1", 779)] {
            for case in ["trap", "oversize"] {
                let path = std::path::Path::new(&root).join(version).join(case).join("runtime-v12.nclr");
                install(wire, &path).unwrap();
                for (age, expected) in [(50, 4000), (0, 1000), (100, 4000)] {
                    let turn = baseline_rules::ingress_turn(Duration::from_millis(age), 2, true).unwrap();
                    assert_eq!(turn.1, Duration::from_micros(expected));
                }
                baseline_rules::clear();
                assert!(baseline_rules::ingress_turn(Duration::ZERO, 1, true).is_none());
            }
            for (case, expected) in [("time-hold", 0), ("time-fast", 1), ("time-trap", 1)] {
                let path = std::path::Path::new(&root).join(version).join(case).join("runtime-v12.nclr");
                install(wire, &path).unwrap();
                assert_eq!(baseline_rules::remote_time_delta(false), 0);
                assert_eq!(baseline_rules::remote_time_delta(true), expected);
                baseline_rules::clear();
                assert_eq!(baseline_rules::remote_time_delta(true), 1);
            }
            println!("PASS {version} remote time hold, invalid step, trap and teardown");
            for case in ["weather-trap", "weather-invalid"] {
                let path = std::path::Path::new(&root).join(version).join(case).join("runtime-v12.nclr");
                install(wire, &path).unwrap();
                assert_eq!(baseline_rules::weather_levels(0., false, 0.5, true), None);
                assert_eq!(baseline_rules::clock_step(0., 1, 1.), Some(1.));
                baseline_rules::clear();
            }
        }
        println!("PASS ingress trap, oversized decision, native fallback and isolation");
    }
    if let Some(dir) = std::env::var_os("NCLR_PRE_BATCH_CANDIDATES") {
        for (version, protocol) in [("26.3",777), ("26.4.1",779)] {
            let raw = std::fs::read(std::path::PathBuf::from(&dir).join(format!("{version}.nclr"))).unwrap();
            use sha2::{Digest, Sha256};
            let staged = std::path::PathBuf::from(&dir).join("installed").join(format!("{:x}", Sha256::digest(&raw)));
            std::fs::create_dir_all(&staged).unwrap();
            let path = staged.join("runtime-v14.nclr");
            if !path.exists() {
                std::fs::File::create_new(&path).and_then(|mut f| std::io::Write::write_all(&mut f, &raw)).unwrap();
            }
            assert_eq!(std::fs::read(&path).unwrap(), raw);
            install(protocol, &path).unwrap();
            assert_eq!(baseline_rules::batch_ack(64., 16., true, 5), None);
            #[cfg(feature = "wire")]
            {
                assert!(baseline_rules::fluid_registry().is_none());
                codec_probe::check(protocol);
            }
            #[cfg(feature = "wire")]
            {
                use std::time::Duration as D;
                let prev = D::from_millis(16);
                let stall = D::from_millis(200);
                assert_eq!(pack_pacing::raw_interval(prev, stall), None);
                assert_eq!(renderer_pacing::smooth_interval(prev, stall), prev);
            }
            let (_, normal, _) = baseline_rules::ingress_budget().unwrap();
            assert_eq!(baseline_rules::ingress_turn(std::time::Duration::ZERO, 1, true).unwrap().1, normal);
            baseline_rules::clear();
            dynamic_api::clear();
            println!("PASS {version} pre-batch native fallback");
        }
    }
    let environments = launch_environment::Environments::new();
    let mut first = None;
    if let Some(dir) = std::env::var_os("NCLR_CANDIDATES") {
        let root = std::path::PathBuf::from(dir);
        #[cfg(feature = "wire")]
        let mut worlds = std::collections::HashMap::new();
        #[cfg(feature = "wire")]
        let mut presenter = renderer_pacing::Tuning::default();
        #[cfg(feature = "wire")]
        let mut retained: Vec<Box<dyn Fn()>> = Vec::new();
        for (version, protocol) in [("26.3",777), ("26.4.1",779), ("26.3",777)] {
            use sha2::{Digest, Sha256};
            let raw = std::fs::read(root.join(format!("{version}.nclr"))).unwrap();
            let installed = root.join("installed").join(format!("{:x}", Sha256::digest(&raw)));
            std::fs::create_dir_all(&installed).unwrap();
            let file = installed.join("runtime-v14.nclr");
            if !file.exists() {
                std::fs::File::create_new(&file).and_then(|mut f| std::io::Write::write_all(&mut f, &raw)).unwrap();
            }
            assert_eq!(std::fs::read(&file).unwrap(), raw);
            assert!(install(if protocol == 777 {779} else {777}, &file).is_err());
            install(protocol, &file).unwrap();
            #[cfg(feature = "wire")]
            if std::env::var_os("NCLR_TEST_REGISTRY").is_some() {
                codec_probe::check(protocol);
            }
            #[cfg(feature = "wire")]
            if let Some(path) = std::env::var_os(format!("NCLR_RESOURCES_{}", version.replace('.', "_"))) {
                #[allow(dead_code, unused_imports)]
                mod probe { include!(env!("NCLR_WORLD_PROBE")); }
                for check in &retained { check(); }
                let (hash, check) = probe::generate(std::path::Path::new(&path), version);
                retained.push(check);
                println!("PASS {} retained world fluid predicates on {version}", retained.len());
                if let Some(previous) = worlds.insert(version, hash) {
                    assert_eq!(previous, hash, "world changed after switching back");
                }
            }
            #[cfg(feature = "wire")]
            if std::env::var_os("NCLR_TEST_BATCH").is_some() {
                mod feedback { include!(env!("NCLR_BATCH_ACK")); }
                feedback::check(protocol);
                use baseline_rules::batch_ack;
                for rate in [0.01_f32, 3.25, 64., 512.] {
                    for prev in [0.01_f32, 9., 57.5, 512.] {
                        for busy in [true, false] {
                            for window in 1..=10_u32 {
                                let expected = if version == "26.3" {
                                    (rate.min(64.), 10)
                                } else if busy {
                                    (rate.min((prev * 0.5).max(4.)), (window - 1).max(1))
                                } else {
                                    (rate.min((prev * 2.).max(9.)), (window + 1).min(10))
                                };
                                assert_eq!(batch_ack(rate, prev, busy, window), Some(expected));
                            }
                        }
                    }
                }
                assert_eq!(batch_ack(f32::NAN, 9., false, 1), None);
                assert_eq!(batch_ack(64., 9., false, 0), None);
                println!("PASS {version} chunk batch ACK");
            }
            #[cfg(feature = "wire")]
            if std::env::var_os("NCLR_TEST_REGISTRY").is_some() {
                let expected = if protocol == 777 {
                    vec![[0,0],[1,1],[2,2],[3,3],[4,4]]
                } else {
                    vec![[0,0],[1,2],[3,4]]
                };
                assert_eq!(baseline_rules::fluid_registry().as_ref(), Some(&expected));
                assert_eq!(horizon_world::save_session::fluid_registry(), expected);
                println!("PASS packaged fluid registry {protocol}");
            }
            #[cfg(feature = "wire")]
            if std::env::var_os("NCLR_TEST_TIMERS").is_some() {
                use baseline_rules::weather_timers as tick;
                for n in [1, 2, 3600, 180000, i32::MAX] {
                    for active in [false, true] {
                        assert_eq!(tick(0, n, active, 1, !active),
                            Some(((n - 1, active ^ (n == 1)), (0, active))));
                    }
                }
                assert_eq!(tick(1, 5, true, 4, false), None);
                assert_eq!(tick(0, 0, true, 4, false), None);
                assert_eq!(tick(0, 1, true, -1, false), None);
                println!("PASS weather timers {version}");
            }
            #[cfg(feature = "wire")]
            if std::env::var_os("NCLR_TEST_INTERVAL").is_some() {
                use std::time::Duration as D;
                pacing::switch(&mut presenter, version);
                let smooth = renderer_pacing::smooth_interval;
                let old = D::from_millis(16);
                let sample = D::from_millis(20);
                assert_eq!(pack_pacing::interval(old, sample), Some(D::from_micros(16800)));
                for ns in [8_333_333, 16_000_000, 16_666_667, 33_333_333, 99_999_999] {
                    let prev = D::from_nanos(ns);
                    for dt in [0, 1, 20_000_000, 99_000_000, 100_000_000, 100_000_001,
                               249_999_999, 250_000_000, 251_000_000, 10_000_000_000] {
                        let sample = D::from_nanos(dt);
                        let actual = smooth(prev, sample);
                        if version == "26.3" {
                            let expected = prev.mul_f32(0.9) + sample.min(D::from_millis(250)).mul_f32(0.1);
                            assert_eq!(pack_pacing::raw_interval(prev, sample), Some(expected));
                            assert_eq!(actual, expected);
                        } else {
                            assert_eq!(pack_pacing::raw_interval(prev, sample), None);
                            let expected = if sample > D::from_millis(100) { prev } else {
                                prev.mul_f32(0.8) + sample.clamp(prev / 2, prev * 2).mul_f32(0.2)
                            };
                            assert_eq!(actual, expected);
                        }
                    }
                }
                assert_eq!(renderer_pacing::real_limit(120, Some(0.5)), 80);
                println!("PASS {version} packaged interval and prepared renderer pacing");
            }
            if let Ok(mode) = std::env::var("NCLR_TEST_FRAME_LIMIT") {
                assert!(matches!(mode.as_str(), "legacy" | "wasm"));
                for hz in [24u32, 59, 60, 90, 120, 144, 240] {
                    for share in [0.0f32, 0.125, 0.5, 0.9, 1.0] {
                        let expected = (hz as f32 / (1.0 + share)).floor() as u32;
                        assert_eq!(pack_pacing::real_limit(hz, share),
                            (mode == "wasm").then_some(expected));
                    }
                }
                println!("PASS {version} {mode} frame limit");
            }
            assert_eq!(baseline_rules::protocol_name(protocol), Some(version));
            let (age, normal, overdue) = baseline_rules::ingress_budget().unwrap();
            assert_eq!((age.as_millis(), normal.as_micros(), overdue.as_micros()),
                (50, if protocol == 777 {1000} else {1250}, 4000));
            for (elapsed, expected) in [(age - std::time::Duration::from_nanos(1), normal), (age, overdue)] {
                assert_eq!(baseline_rules::ingress_turn(elapsed, 16, true), Some((age, expected, overdue)));
            }
            let wire_api = dynamic_api::bind("ext_protocol@1.0").unwrap();
            assert_eq!(wire_api(0.,0.,0.,0.,0.), f64::from(protocol));
            assert_eq!(dynamic_api::bind("ext_cap@1.1").unwrap()(8.,3.,0.,0.,0.), 3.);
            assert_eq!(dynamic_api::bind_text("ext_upper@1.0").unwrap()("hello").unwrap(), "HELLO");
            assert_eq!(dynamic_api::bind_text("ext_json@1.0").unwrap()(r#"[{"id":7},"/id"]"#).unwrap(), "7");
            for (id, event) in [("item","item.use"),("block","block.break"),("entity","entity.attack")] {
                let read = dynamic_api::bind_text(&format!("ext_{id}@1.0")).unwrap();
                assert_eq!(read(""), Err(-3));
                baseline_rules::observe(event, [1,2,3]);
                let value: serde_json::Value = serde_json::from_str(&read("").unwrap()).unwrap();
                assert_eq!(value["protocol"], protocol);
            }
            parity::compare(true);
            clock::compare(true);
            pacing::compare(true);
            registry::check(protocol, false);
            save_probe::check(protocol, false);
            #[cfg(feature = "wire")]
            {
                if std::env::var_os("NCLR_DISABLE_KNOWN_CORE").as_deref() == Some(std::ffi::OsStr::new("1")) {
                    assert_eq!(baseline_rules::negotiated_core(), None);
                }
                wire::roundtrip(network::fallback(), protocol, false);
            }
            network::check_and_end(protocol);
            dynamic_api::clear();
            assert_eq!(wire_api(0.,0.,0.,0.,0.), 0.);
            println!("PASS unsigned gameplay candidate {version}");
        }
        #[cfg(feature = "wire")]
        if !retained.is_empty() {
            use horizon_world::fluid::{register_mod_fluid, ModFluidRules, ModFluidType};
            register_mod_fluid(ModFluidType {
                id: "probe:late".into(), flowing_id: "probe:flowing_late".into(), bucket: None,
                rules: ModFluidRules { tick_delay: 5, drop_off: 1, slope_find_distance: 4, converts_to_source: false },
            }).unwrap();
            for check in retained { check(); }
            println!("PASS prior predicates isolated from later mod fluid registration");
        }
    }
    if let Some(dir) = std::env::args_os().nth(2) {
        let dir = std::path::PathBuf::from(dir);
        for (name, expected) in [("v1", None), ("override", Some(1.)), ("invalid", None)] {
            let bytes = std::fs::read(dir.join(format!("clock-{name}.wasm"))).unwrap();
            let (call, _) = pack_logic::Logic::clock(&bytes).unwrap();
            assert_eq!(call([0., 1., 0., 0., 1.]), expected);
            assert_eq!(call([0.5, 3., 2., 0., 0.]), Some(6.5));
        }
        bridge::check(&dir);
        let mut stale: Option<probe::Probe> = None;
        let probe_path = dir.join("probe.wasm");
        let step = || baseline_rules::food_step((20, 5., 6., 0, 20, 18), 2);
        #[cfg(feature = "wire")]
        let cache = region_probe::CacheProbe::new();
        for (version, protocol) in [("26.3", 777), ("26.4.1", 779), ("26.3", 777)] {
            let dir = dir.join(version);
            assert!(install(protocol, &dir.join("wrong.nclr")).is_err());
            assert!(install(0, &dir.join("new.nclr")).is_err());
            for name in ["new.nclr", "old.nclr", "new.nclr"] {
                install(protocol, &dir.join(name)).unwrap();
                #[cfg(feature = "wire")]
                cache.check(protocol);
                assert_eq!(baseline_rules::protocol_name(protocol), Some(version));
                let other = if protocol == 777 { 779 } else { 777 };
                assert_eq!(baseline_rules::protocol_name(other), None);
                for dedicated in [true, false] {
                    for tests in [true, false] {
                        environments.capture(protocol, dedicated, tests, (baseline_rules::game_identity().1, dedicated, tests));
                        assert_eq!(*environments.get(), (version, dedicated, tests));
                    }
                }
                let previous = first.get_or_insert(environments.get());
                assert_eq!(**previous, ("26.3", false, false));
                assert_eq!(std::ptr::eq(*previous, environments.get()), protocol == 777);
                assert!(baseline_rules::ingress_budget().is_none());
                assert!(install(other, &dir.join("wrong.nclr")).is_err());
                assert_eq!(step(), (name == "new.nclr").then_some((20, 4., 2., 0, 0.)));
                save_probe::check(protocol,false);
                pacing::compare(false);
                registry::check(protocol, false);
                clock::compare(false);
                parity::compare(name == "new.nclr");
                if name == "new.nclr" {
                    for (food, sat, limit) in [(20, 5., 10), (18, 0., 80), (0, 0., 80)] {
                        let mut data = food::FoodData { food, saturation: sat, exhaustion: 0.,
                            timer: 0, rules: Default::default() };
                        for i in 1..=limit {
                            let committed = baseline_rules::pack_food_tick(&mut data, (3, 1, 1, 10.));
                            assert_eq!(committed, i < limit);
                            assert_eq!((data.food, data.saturation, data.exhaustion, data.timer),
                                (food, sat, 0., i.min(limit - 1)));
                        }
                    }
                }
                #[cfg(feature = "wire")]
                wire::roundtrip(network::fallback(), protocol, false);
                network::check_and_end(protocol);
                assert_eq!(step(), None);
            }
            for abi in [13, 14] {
                let name = format!("runtime-v{abi}.nclr");
                assert!(install(protocol, &dir.join("invalid").join(&name)).is_err());
                assert!(dynamic_api::bind("ext_cap@1.0").is_none());
                assert!(baseline_rules::ingress_budget().is_none());
                install(protocol, &dir.join(name)).unwrap();
                let (age, normal, overdue) = baseline_rules::ingress_budget().unwrap();
                assert_eq!((age.as_millis(), normal.as_micros(), overdue.as_micros()),
                    (50, if protocol == 777 { 1000 } else { 1250 }, 4000));
                if let Some(previous) = &mut stale { previous.check(0); }
                if abi == 14 {
                    let mut current = probe::Probe::load(&probe_path);
                    current.check(1);
                    stale = Some(current);
                }
                let cap = dynamic_api::bind("ext_cap@1.0").unwrap();
                let other = if protocol == 777 { ("26.4.1", 779) } else { ("26.3", 777) };
                let switch = bridge::check_preflight(&dir.parent().unwrap().join(other.0), other.1, abi);
                assert_eq!(cap(8., 3., 0., 0., 0.), 3.);
                assert!(dynamic_api::bind("ext_cap@1.0").is_some());
                assert!(dynamic_api::bind("ext_cap@1.2").is_none());
                assert_eq!(baseline_rules::event("heal", 25., 1, 18, 0.), 20.);
                registry::check(protocol, true);
                #[cfg(feature = "wire")]
                wire::roundtrip(network::fallback(), protocol, true);
                save_probe::check(protocol,true);
                #[cfg(feature = "wire")]
                region_probe::check(protocol, &dir);
                pacing::compare(true);
                clock::compare(true);
                parity::compare(true);
                let upper = dynamic_api::bind_text("ext_upper@1.0");
                assert_eq!(upper.is_some(), abi == 14);
                if let Some(call) = &upper {
                    assert_eq!(call("abc").unwrap(), "ABC");
                    let json = dynamic_api::bind_text("ext_json@1.0").unwrap();
                    assert_eq!(json(r#"[{"x":7},"/x"]"#).unwrap(), "7");
                    for (name, event) in [("item","item.use"), ("block","block.break"), ("entity","entity.attack")] {
                        let read = dynamic_api::bind_text(&format!("ext_{name}@1.0")).unwrap();
                        assert_eq!(read(""), Err(-3));
                        baseline_rules::observe(event, [1,2,3]);
                        let v: serde_json::Value = serde_json::from_str(&read("").unwrap()).unwrap();
                        assert_eq!(v, serde_json::json!({"event":event,"sequence":1,"protocol":protocol,"data":[1,2,3]}));
                    }
                }
                switch();
                baseline_rules::clear();
                #[cfg(feature = "wire")]
                assert_eq!(horizon_world::save_session::version(), horizon_world::WORLD_DATA_VERSION);
                dynamic_api::clear();
                save_probe::check(protocol,false);
                pacing::compare(false);
                registry::check(protocol, false);
                assert!(baseline_rules::ingress_budget().is_none());
                if let Some(previous) = &mut stale { previous.check(0); }
                assert_eq!(cap(8., 3., 0., 0., 0.), 8.);
                if let Some(call) = upper { assert_eq!(call("abc"), Err(-1)); }
            }
            println!("PASS ABI 13/14 numeric, text and events");
            println!("PASS {version} protocol {protocol}");
        }
        println!("PASS baseline reload and isolation");
    }

    let bytes = std::fs::read(std::env::args_os().nth(1).expect("guest wasm path")).unwrap();
    let module = food_host::FoodModule::load(&bytes).unwrap();
    let mut snapshot = (20, 6., 0., 0, 20, 18);
    for i in 1..=10 {
        let (f, s, e, t, effect) = module.step(snapshot, (2, 1, 1, 10.)).unwrap();
        assert_eq!(t, i % 10);
        assert_eq!(effect, if i == 10 { 1. } else { 0. });
        snapshot = (f, s, e, t, 20, 18);
    }
    assert!(module.step(snapshot, (4, 1, 1, 10.)).is_none());
    assert_eq!(
        module
            .step((0, 0., 0., 79, 20, 18), (3, 0, 0, 1.))
            .unwrap()
            .4,
        -1.
    );
    assert_eq!(
        module.step(snapshot, (2, 1, 0, 20.)).unwrap(),
        (20, 5., 2., 0, 0.)
    );
    assert!(food_host::FoodModule::load(&bytes[..7]).is_err());
    println!("PASS Pulley food host");
}

#[test]
fn resource_binding() {
    use baseline_rules::resources_match;
    let root = std::env::temp_dir().join(format!("nclr-resource-check-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let file = root.join("horizon-resources.json");
    assert!(!resources_match(&root, 777));
    for (wire, name, data) in [(777, "26.3", 5023), (779, "26.4.1", 5141)] {
        std::fs::write(root.join("damage-catalog.json"), serde_json::json!({"data_version":data}).to_string()).unwrap();
        for version in [data, 10164 - data] {
            let doc = serde_json::json!({"minecraft":name,"data_version":version,"schema":7,"nclr_table_schema":2});
            std::fs::write(&file, doc.to_string()).unwrap();
            assert_eq!(resources_match(&root, wire), version == data);
            assert!(!resources_match(&root, 1556-wire));
        }
    }
    std::fs::write(&file, vec![32u8;65537]).unwrap();
    assert!(!resources_match(&root, 779));
    std::fs::remove_file(file).unwrap();
    std::fs::remove_file(root.join("damage-catalog.json")).unwrap();
    std::fs::remove_dir(root).unwrap();
}
