use hzr_fabric_runtime::Host;
use hzr_java_runtime::{Classes, Limits, Method, Vm, timezone};
use std::{fs, path::{Path, PathBuf}, process::Command, sync::atomic::{AtomicU64, Ordering}};

fn find_dfu_jar() -> Option<PathBuf> {
    let path = PathBuf::from(std::env::var("DFU_JAR").ok()?);
    path.is_file().then_some(path)
}

fn compile_guest() -> Option<PathBuf> {
    static NEXT_GUEST: AtomicU64 = AtomicU64::new(0);
    let jar = find_dfu_jar()?;
    let root = std::env::temp_dir().join(format!(
        "hzr-codec-guest-{}-{}",
        std::process::id(),
        NEXT_GUEST.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).ok()?;
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/CodecGuest.java");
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
    let mut vm = Vm::new(classes, limits);
    vm.set_timezone(timezone::for_id("Asia/Shanghai"));
    (Host::default(), vm)
}

#[test]
fn codec_guest_matches_expected_behavior() {
    let Some(root) = compile_guest() else {
        eprintln!("skipping Codec guest test: javac or DFU jar unavailable");
        return;
    };
    let (mut host, mut vm) = load_guest(&root);
    let value = vm
        .call_static(
            &mut host,
            &Method::new("CodecGuest", "main", "()Ljava/lang/String;"),
            &[],
        )
        .unwrap();
    let actual = vm.text(value).unwrap().to_owned();
    let _ = fs::remove_dir_all(&root);
    assert_eq!(
        actual,
        "int=42;bad=true;intEnc=7;str=hello;rec=Alex,1,hi;enc={name=Alex, note=hi};defaults=Steve,1,none;missing=true;xmap=42;xmapEnc=21;list=[1, 2];listEnc=[1, 2];data=6,true,boom,boom!,7,-1,true,7,14,7,-1,p:e:,8,15,a; b,5,5,true;comb=10,true,5,5,4,true,30,3,50,true,10,99,199,8,9,10;types=true,true,Left[5],Right[x],true,true,Left[5],Right[x],5,y,[1, 2],true,[3, 4],ab,true,xy,true,5,true,0.5,0.25,6,12,13,3,4;mapcodecs=(1, x),{b=x, a=1},Left[1],7,8,1,5,6,{},2,1,2,4;maps={k1=1, k2=2},{k1=1, k2=2},{k1=5, k2=v},{k1=5, k2=v},z,{v=z, kind=z},z;dynamic=Alex,42,false,hi,true,hi,3,d,99,none,Alex,0,[1, 2],2,true,true,2,{a=1, b=0},2,str,str,3,7,true,Alex;more={a=1, b=2},{a=6},{a=1},5,(7, null),8,(9, null),9,[1, 2],[(a, 1)],1,2,Java[{a=1}],true,(a, 1),(1, a),(a!, 1),(a, 2),true,Left[1],Right[x],2,Left[3],Left[x],true,1,1,null,{a=1, b=2},[1, 2, 3],true,{a=1},{a=1},2,7,{a=2, c=3},z,{v=z, kind=z};"
    );
}
