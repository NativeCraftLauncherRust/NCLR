use hzr_java_runtime::{Classes, Limits, Method, Value::*, Vm};
use std::{fs, path::PathBuf, process::Command};

#[test]
fn handles_are_not_reused_and_cycles_are_collected() {
    let mut vm = Vm::new(Classes::default(), Limits::default());
    let a = vm.alloc("A").unwrap();
    let b = vm.alloc("B").unwrap();
    vm.set(a, "b", b).unwrap();
    vm.set(b, "a", a).unwrap();
    assert_eq!(vm.collect(&[a]).unwrap(), 0);
    assert_eq!(vm.collect(&[]).unwrap(), 2);
    assert_ne!(vm.alloc("A").unwrap(), a);
    assert!(vm.obj(b).is_err());
}

#[test]
#[ignore = "requires JDK 25 or newer"]
fn compare_with_jdk() {
    let root = std::env::temp_dir().join(format!("hzr-compare-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _temp = Temp(root.clone());
    let input = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/Probe.java");
    assert!(
        Command::new("javac")
            .args(["--release", "25", "-encoding", "UTF-8", "-proc:none", "-d"])
            .arg(&root)
            .arg(input)
            .status()
            .unwrap()
            .success()
    );
    let values = [0, 1, -9, 4, 7, i32::MIN, i32::MAX];
    let out = Command::new("java")
        .arg("-Dstdout.encoding=UTF-8")
        .arg("-cp")
        .arg(&root)
        .arg("Probe")
        .args(values.map(|i| i.to_string()))
        .output()
        .unwrap();
    assert!(out.status.success());
    let mut classes = Classes::default();
    for path in fs::read_dir(&root).unwrap() {
        classes
            .insert(&fs::read(path.unwrap().path()).unwrap())
            .unwrap();
    }
    let mut vm = Vm::new(classes, Limits::default());
    let mut actual = String::new();
    for x in values {
        let v = vm
            .call_static(
                &mut (),
                &Method::new("Probe", "compute", "(I)Ljava/lang/String;"),
                &[I(x)],
            )
            .unwrap();
        actual.push_str(vm.text(v).unwrap());
        actual.push('\n');
        vm.collect(&[]).unwrap();
    }
    assert_eq!(actual, String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"));
    let lambda_values = [-3, 0, 4];
    let expected = Command::new("java")
        .arg("-Dstdout.encoding=UTF-8")
        .arg("-cp")
        .arg(&root)
        .arg("Probe")
        .arg("lambda")
        .args(lambda_values.map(|i| i.to_string()))
        .output()
        .unwrap();
    assert!(expected.status.success());
    let mut actual = String::new();
    for x in lambda_values {
        let v = vm
            .call_static(
                &mut (),
                &Method::new("Probe", "lambdaTypes", "(I)Ljava/lang/String;"),
                &[I(x)],
            )
            .unwrap();
        actual.push_str(vm.text(v).unwrap());
        actual.push('\n');
        vm.collect(&[]).unwrap();
    }
    assert_eq!(actual, String::from_utf8(expected.stdout).unwrap().replace("\r\n", "\n"));
    // System.nanoTime has an arbitrary origin. Even the first read can
    // advance between initializing the host clock and sampling it.
    let clock = Method::new("Probe", "clock", "()J");
    let J(first) = vm.call_static(&mut (), &clock, &[]).unwrap() else {
        panic!("nanoTime must return a long");
    };
    let J(next) = vm.call_static(&mut (), &clock, &[]).unwrap() else {
        panic!("nanoTime must return a long");
    };
    assert!(next.wrapping_sub(first) >= 0);
    for (name, desc, args, why) in [
        ("unsupported", "()J", vec![], "unbound"),
        ("huge", "()[I", vec![], "array limit"),
        ("recurse", "(I)I", vec![I(1)], "depth"),
        ("spin", "()V", vec![], "budget"),
    ] {
        vm.begin_callback().unwrap();
        let e = vm
            .call_static(&mut (), &Method::new("Probe", name, desc), &args)
            .unwrap_err();
        assert!(e.to_string().contains(why), "{e}");
    }
}
