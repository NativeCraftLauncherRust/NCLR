#[path = "../food_host.rs"]
mod food_host;
mod runtime {
    pub fn engine_config() -> wasmtime::Config {
        let mut cfg = wasmtime::Config::new();
        cfg.target("pulley64").unwrap().memory_reservation(0);
        cfg
    }
}

extern crate self as horizon_protocol;
pub const PROTOCOL_VERSION: i32 = if cfg!(feature = "legacy") { 777 } else { 779 };
#[path = "../baseline_rules.rs"]
mod baseline_rules;
#[path = "../pack_logic.rs"]
mod pack_logic;

fn install(path: &std::path::Path) -> Result<(), String> {
    baseline_rules::install(
        path,
        |bytes| {
            let logic = pack_logic::Logic::load(bytes, &["regeneration".into()])?;
            Ok(move |args| logic.call("regeneration", args, 3.))
        },
        |_, _| Err("unexpected extension".into()),
        |_, args| args[0],
        |bytes| {
            let guest = food_host::FoodModule::load(bytes)?;
            Ok(Box::new(move |input, queries| guest.step(input, queries)))
        },
    )
}

fn main() {
    if let Some(dir) = std::env::args_os().nth(2) {
        let dir = std::path::PathBuf::from(dir);
        let step = || baseline_rules::food_step((20, 5., 6., 0, 20, 18), 2);
        assert!(install(&dir.join("wrong.nclr")).is_err());
        for name in ["new.nclr", "old.nclr", "new.nclr"] {
            install(&dir.join(name)).unwrap();
            assert!(install(&dir.join("old.nclr")).is_err());
            assert_eq!(step(), (name == "new.nclr").then_some((20, 4., 2., 0, 0.)));
            baseline_rules::clear();
            assert_eq!(step(), None);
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
