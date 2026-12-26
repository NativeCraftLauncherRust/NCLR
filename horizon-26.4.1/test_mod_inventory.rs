use std::sync::Arc;
type PackageInfo = u32;
type RegistrationData = u32;
include!("mod_inventory.rs");

fn check(version: u32) {
    let state = INVENTORY.read().unwrap();
    assert_eq!(state.packages.as_deref().unwrap(), &[version]);
    assert_eq!(state.registration, Some(version));
}

#[test]
fn switch_and_rollback() {
    assert!(stage_inventory(Arc::from([777]), 777).is_none());
    assert!(set_packages(Arc::from([777])));
    assert!(set_registration(777));
    assert!(!set_registration(779));
    let candidate = stage_registration(779).unwrap();
    assert_eq!(INVENTORY.read().unwrap().registration, Some(779));
    assert!(stage_registration(777).is_none());
    drop(candidate);
    check(777);
    for (old, new) in [(777,779),(779,777)] {
        let pending = stage_inventory(Arc::from([new]), new).unwrap();
        check(new);
        assert!(stage_inventory(Arc::from([old]), old).is_none());
        drop(pending);
        check(old);
        stage_inventory(Arc::from([new]), new).unwrap().commit();
        check(new);
    }
}
