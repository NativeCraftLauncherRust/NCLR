"""Regenerate each resource tree from local client jars and reject mixed damage tables."""
import json, subprocess, sys, tempfile
from pathlib import Path

if len(sys.argv) != 5:
    raise SystemExit("usage: test-resource-export.py prepared-horizon 263-input 2641-input new-output")
horizon, legacy, modern, output = map(lambda x: Path(x).resolve(), sys.argv[1:])
output.mkdir()
with tempfile.TemporaryDirectory(dir=output.parent) as td:
    root = Path(td)
    (root/"src").mkdir()
    device = json.dumps((horizon/"crates/hzr-device").as_posix())
    (root/"Cargo.toml").write_text(f"""[package]
name="nclr-resource-test"
version="0.1.0"
edition="2021"
[workspace]
[profile.dev]
debug=0
[dependencies]
serde_json="1"
hzr-device={{path={device}}}
""")
    (root/"src/main.rs").write_text("""
use std::{fs, path::PathBuf};
fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    for (input, name, version) in [(&args[0],"26.3",5023), (&args[1],"26.4.1",5141)] {
        let out = args[2].join(name);
        hzr_device::assemble_from_jar_clean(&input.join("client.jar"), &input.join("index.json"),
            &input.join("objects"), &out)?;
        let file = out.join("damage-catalog.json");
        let original = fs::read(&file).unwrap();
        let mut doc: serde_json::Value = serde_json::from_slice(&original).unwrap();
        assert_eq!(doc["data_version"], version);
        assert!(!doc["types"].as_array().unwrap().is_empty());
        doc["data_version"] = (10164-version).into();
        fs::write(&file, doc.to_string()).unwrap();
        let err = hzr_device::verify(&out).err();
        fs::write(&file, original).unwrap();
        assert_eq!(err.as_deref(), Some("damage catalog resource identity mismatch"));
        let checked = hzr_device::verify(&out)?;
        println!("PASS {name} resource export {version} and mixed catalog refusal, {} states", checked.states);
    }
    Ok(())
}
""")
    subprocess.run(["cargo","run","--offline","--",legacy,modern,output],cwd=root,check=True)
