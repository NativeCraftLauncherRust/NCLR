use hzr_java_runtime::{Classes, Limits, Method, Vm};
use std::{fs, path::PathBuf, process::Command};

#[test]
fn p1_guest_matches_local_java() {
    let root = std::env::temp_dir().join(format!("hzr-p1-guest-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/P1Guest.java");
    let status = Command::new("javac")
        .args(["-encoding", "UTF-8", "-d"])
        .arg(&root)
        .arg(&source)
        .status()
        .expect("javac must be available for the P1 guest");
    assert!(status.success(), "javac failed for the P1 guest");
    let output = Command::new("java").arg("-Dstdout.encoding=UTF-8")
        .arg("-Duser.language=zh")
        .arg("-Duser.country=CN")
        .arg("-cp")
        .arg(&root)
        .arg("P1Guest")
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
            &Method::new("P1Guest", "main", "()Ljava/lang/String;"),
            &[],
        )
        .unwrap();
    let actual = vm.text(value).unwrap().to_owned();
    assert_eq!(actual, expected);
    let _ = fs::remove_dir_all(&root);
}
