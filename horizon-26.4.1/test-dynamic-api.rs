// Standalone registry tests. Use a deterministic substitute for the WASM executor.
#[path = "dynamic_api.rs"]
mod dynamic_api;
mod pack_logic {
    pub struct Logic;
    impl Logic {
        pub fn load(_: &[u8], _: &[String]) -> Result<Self, String> {
            Ok(Self)
        }
        pub fn call(&self, name: &str, args: [f64; 5], _: f64) -> f64 {
            if name == "ext_plus" {
                args[0] + 1.
            } else {
                args[0] * 2.
            }
        }
    }
}
#[test]
fn compatibility_and_isolation() {
    use dynamic_api::*;
    let rows = vec![
        ("ext_plus".into(), 1, 3, "heal".into()),
        ("ext_double".into(), 2, 0, "heal".into()),
    ];
    assert!(install(vec![rows[0].clone(), rows[0].clone()], &[]).is_err());
    assert!(install(vec![("host".into(), 1, 0, "".into())], &[]).is_err());
    assert!(install(rows.clone(), &[]).is_ok());
    assert!(install(rows.clone(), &[]).is_err());
    let f = bind("ext_plus@1.2").unwrap();
    assert_eq!(f(3., 0., 0., 0., 0.), 4.);
    assert!(bind("ext_plus@1.4").is_none());
    assert!(bind("ext_plus@2.0").is_none());
    assert_eq!(bind("?ext_missing@1.0").unwrap()(5., 0., 0., 0., 0.), 5.);
    assert_eq!(dispatch("heal", [3.; 5]), 8.);
    assert_eq!(dispatch("exhaustion", [3.; 5]), 3.);
    clear();
    assert!(bind("ext_plus@1.0").is_none());
    install(rows, &[]).unwrap();
    assert_eq!(f(3., 0., 0., 0., 0.), 3.);
    clear();
}
