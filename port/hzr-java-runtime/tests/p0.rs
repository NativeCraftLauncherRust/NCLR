use hzr_java_runtime::{Classes, Limits, Method, Vm};
use std::{fs, path::PathBuf, process::Command};

#[test]
fn p0_guest_matches_local_java() {
    let root = std::env::temp_dir().join(format!("hzr-p0-guest-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/P0Guest.java");
    let compiled = Command::new("javac")
        .args(["-encoding", "UTF-8", "-d"])
        .arg(&root)
        .arg(&source)
        .status();
    let status = compiled.expect("javac must be available for the P0 guest");
    assert!(status.success(), "javac failed for the P0 guest");
    if !status.success() {
        let _ = fs::remove_dir_all(&root);
        return;
    }
    let output = Command::new("java").arg("-Dstdout.encoding=UTF-8")
        .arg("-cp")
        .arg(&root)
        .arg("P0Guest")
        .output()
        .unwrap();
    assert!(output.status.success(), "java failed: {}", String::from_utf8_lossy(&output.stderr));
    let expected = String::from_utf8(output.stdout).unwrap();
    let expected = expected.trim_end_matches(['\r', '\n']);
    let mut classes = Classes::default();
    for entry in fs::read_dir(&root).unwrap().flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "class") {
            classes.insert(&fs::read(&path).unwrap()).unwrap();
        }
    }
    let mut vm = Vm::new(classes, Limits::default());
    let value = vm
        .call_static(
            &mut (),
            &Method::new("P0Guest", "main", "()Ljava/lang/String;"),
            &[],
        )
        .unwrap();
    let actual = vm.text(value).unwrap().to_owned();
    assert_eq!(actual, expected);
    let _ = fs::remove_dir_all(&root);
}
