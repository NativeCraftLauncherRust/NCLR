#[path = "../food_host.rs"]
mod food_host;
mod runtime {
    pub fn engine_config() -> wasmtime::Config {
        let mut cfg = wasmtime::Config::new();
        cfg.target("pulley64").unwrap().memory_reservation(0);
        cfg
    }
}

fn main() {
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
