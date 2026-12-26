mod parts {
    pub struct Installed(pub u32);
}
pub struct Installed(u32);
include!("session_tables.rs");

fn pair() -> (u32, u32) {
    let tables = session_tables::active();
    (tables.hooks.get().unwrap().0, tables.parts.get().unwrap().0)
}

fn install(version: u32) {
    let tables = session_tables::active();
    assert!(tables.hooks.set(Installed(version)).is_ok());
    assert!(tables.parts.set(parts::Installed(version)).is_ok());
}

#[test]
fn staged_tables_are_private_until_commit() {
    install(777);
    let original = session_tables::active();
    for _ in 0..20 {
        drop(ParkedModSwitch::begin().unwrap());
    }
    let partial = ParkedModSwitch::begin().unwrap();
    assert!(session_tables::active().hooks.set(Installed(779)).is_ok());
    assert!(!partial.commit());
    assert_eq!(pair(), (777, 777));
    let cancelled = ParkedModSwitch::begin().unwrap();
    install(779);
    drop(cancelled);
    assert_eq!(pair(), (777, 777));
    let mut old = 777;
    for version in [779, 777, 779, 777, 779] {
        let pending = ParkedModSwitch::begin().unwrap();
        assert!(ParkedModSwitch::begin().is_none());
        install(version);
        assert_eq!(pair(), (version, version));
        assert_eq!(std::thread::spawn(pair).join().unwrap(), (old, old));
        assert!(pending.commit());
        assert_eq!(std::thread::spawn(pair).join().unwrap(), (version, version));
        assert_eq!(original.hooks.get().unwrap().0, 777);
        old = version;
    }
    assert!(ParkedModSwitch::begin().is_none());
    assert_eq!(pair(), (779, 779));
}
