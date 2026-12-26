use hzr_fabric_runtime::Host;
use hzr_java_runtime::{Classes, Limits, Method, Vm};
use std::{fs, path::{Path, PathBuf}, process::Command};

fn find_gson_jar() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("GSON_JAR") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    let home = std::env::var("HOME").ok()?;
    for base in [
        format!("{home}/.gradle/caches/modules-2/files-2.1/com.google.code.gson/gson"),
        format!("{home}/.m2/repository/com/google/code/gson/gson"),
    ] {
        if let Some(jar) = find_jar(Path::new(&base), 0) {
            return Some(jar);
        }
    }
    None
}

fn find_jar(dir: &Path, depth: usize) -> Option<PathBuf> {
    if depth > 4 {
        return None;
    }
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(jar) = find_jar(&path, depth + 1) {
                return Some(jar);
            }
        } else if path.extension().is_some_and(|ext| ext == "jar") {
            return Some(path);
        }
    }
    None
}

fn compile_guest() -> Option<PathBuf> {
    let jar = find_gson_jar()?;
    let root = std::env::temp_dir().join(format!("hzr-gson-guest-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).ok()?;
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/GsonGuest.java");
    let status = Command::new("javac")
        .arg("-encoding")
        .arg("UTF-8")
        .arg("-cp")
        .arg(&jar)
        .arg("-d")
        .arg(&root)
        .arg(&source)
        .status()
        .ok()?;
    if !status.success() {
        return None;
    }
    Some(root)
}

fn load_guest(root: &Path) -> (Host, Vm) {
    let mut classes = Classes::default();
    for entry in fs::read_dir(root).unwrap().flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "class") {
            classes.insert(&fs::read(&path).unwrap()).unwrap();
        }
    }
    let limits = Limits {
        instructions: 40_000_000,
        objects: 200_000,
        bytes: 64 * 1024 * 1024,
        depth: 128,
    };
    (Host::default(), Vm::new(classes, limits))
}

#[test]
fn gson_guest_matches_reference_behavior() {
    let Some(root) = compile_guest() else {
        eprintln!("skipping Gson guest test: javac or Gson jar unavailable");
        return;
    };
    let (mut host, mut vm) = load_guest(&root);
    let value = vm
        .call_static(
            &mut host,
            &Method::new("GsonGuest", "main", "()Ljava/lang/String;"),
            &[],
        )
        .unwrap();
    let actual = vm.text(value).unwrap().to_owned();
    let expected = include_str!("gson_expected.txt").trim_end_matches('\n');
    assert_eq!(actual, expected);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn gson_guest_enforces_bounded_limits() {
    let Some(root) = compile_guest() else {
        eprintln!("skipping Gson guest test: javac or Gson jar unavailable");
        return;
    };
    let (mut host, mut vm) = load_guest(&root);
    let value = vm
        .call_static(
            &mut host,
            &Method::new("GsonGuest", "limits", "()Ljava/lang/String;"),
            &[],
        )
        .unwrap();
    let actual = vm.text(value).unwrap().to_owned();
    assert_eq!(actual, "JsonSyntaxException|JsonSyntaxException|JsonIOException|JsonSyntaxException|JsonIOException|JsonIOException|JsonSyntaxException|MalformedJsonException");
    let _ = fs::remove_dir_all(&root);
}


