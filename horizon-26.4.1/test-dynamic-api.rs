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
    let mut rows = rows;
    for kind in [
        "uppercase",
        "json.pointer",
        "item.use",
        "block.break",
        "entity.attack",
    ] {
        rows.push((format!("ext_{}", kind.replace('.', "_")), 1, 0, kind.into()));
    }
    install(rows.clone(), &[]).unwrap();
    assert!(bind("ext_uppercase@1.0").is_none());
    assert!(bind_text("ext_plus@1.0").is_none());
    let upper = bind_text("ext_uppercase@1.0").unwrap();
    let mut mem = *b"abc.....";
    assert_eq!(transfer(&mut mem, 0, 3, 0, 2, &upper), 3);
    assert_eq!(&mem, b"abc.....");
    assert_eq!(transfer(&mut mem, 0, 3, 1, 3, &upper), 3);
    assert_eq!(&mem, b"aABC....");
    assert_eq!(transfer(&mut mem, -1, 1, 0, 3, &upper), -4);
    assert_eq!(transfer(&mut mem, 0, 3, 7, 3, &upper), -4);
    mem[0] = 255;
    assert_eq!(transfer(&mut mem, 0, 1, 0, 3, &upper), -2);
    assert_eq!(upper("ß你好").unwrap(), "SS你好");
    let json = bind_text("ext_json_pointer@1.0").unwrap();
    assert_eq!(json(r#"[{"a":[42]},"/a/0"]"#).unwrap(), "42");
    assert_eq!(json("bad"), Err(-2));
    for kind in ["item.use", "entity.attack", "block.break"] {
        let read = bind_text(&format!("ext_{}@1.0", kind.replace('.', "_"))).unwrap();
        assert_eq!(read(""), Err(-3));
        dispatch(kind, [1., -2., 3., 0., 777.]);
        let v: serde_json::Value = serde_json::from_str(&read("").unwrap()).unwrap();
        assert_eq!(v["protocol"], 777);
        assert_eq!(v["event"], kind);
        assert_eq!(v["data"][1], -2);
    }
    clear();
    install(rows, &[]).unwrap();
    assert_eq!(upper("x"), Err(-1));
    assert_eq!(bind_text("ext_item_use@1.0").unwrap()(""), Err(-3));
    assert_eq!(f(3., 0., 0., 0., 0.), 3.);
    clear();
}
