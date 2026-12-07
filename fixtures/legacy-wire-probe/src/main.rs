use std::path::Path;
struct Logger;
impl log::Log for Logger {
    fn enabled(&self,_:&log::Metadata)->bool { true }
    fn log(&self,r:&log::Record) { eprintln!("{}",r.args()); }
    fn flush(&self) {}
}
static LOGGER:Logger=Logger;
fn main() {
    log::set_logger(&LOGGER).unwrap(); log::set_max_level(log::LevelFilter::Warn);
    let args: Vec<_> = std::env::args().collect();
    horizon_guest_stack::builder().spawn(move || {
        let path=Path::new(&args[2]);
        let package=horizon_mod_package::manifest::Package::read(path).unwrap();
        let module=package.wasm(path).unwrap();
        let mut inventory=horizon_mod_wasm::standard_library::Inventory::read(Path::new(&args[1]),Path::new("no-legacy.wasm"));
        let info=mod_api::PackageInfo::new(package.manifest.id.clone(),package.manifest.version.clone(),mod_api::PackageKind::Code,mod_api::Side::Both,vec![package.manifest.id.clone()],vec![]);
        let loaded=inventory.load_packages(vec![horizon_mod_wasm::WasmPackage { manifest:package.manifest,module }]);
        for line in &inventory.diagnostics { println!("{line}"); }
        assert!(loaded.refused.is_empty(),"{:?}",loaded.refused);
        loaded.initialize(&[info]).unwrap();
        // Exercise the failing Load/register call through the real native registrar.
        let registered=mod_api::__private::part_tests::install_parts_fixture(&loaded.mods);
        assert!(registered.is_ok(),"registration refused: {registered:?}");
        assert!(loaded.stopped_modules().is_empty(),"registration stopped: {:?}",loaded.stopped_modules());
        println!("PASS: unchanged real Keystrokes linked, initialized and registered through production Pulley loader");
        // The real runtime can retain worker threads after registration. This is a probe,
        // so report success and terminate instead of depending on process teardown.
        std::process::exit(0);
    }).unwrap().join().unwrap();
}
