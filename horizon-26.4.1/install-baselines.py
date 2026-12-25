"""Add only the baseline extension to both prepared engine worktrees."""
from pathlib import Path
import shutil
import sys

HERE = Path(__file__).resolve().parent


def install(root, core):
    assert core in ("26.3", "26.4.1")
    modern = core == "26.4.1"
    client = root/"crates/horizon-client/src"
    wasm = root/"crates/horizon-mod-wasm/src"
    ios = root/"crates/horizon-ios/src/lib.rs"
    if not modern:
        lib = wasm/"lib.rs"
        if "pub mod pack_logic;" not in lib.read_text(encoding="utf8"):
            with lib.open("ab") as f:
                f.write(b"\npub mod pack_logic;\n")
        shutil.copyfile(HERE/"pack_logic.rs",wasm/"pack_logic.rs")
    shutil.copyfile(HERE/"baseline_rules.rs",client/"baseline_rules.rs")
    path = client/"hunger.rs"
    src = path.read_text(encoding="utf8")
    if "pub mod baseline_rules;" not in src:
        heal, food = ("pack.heal_ticks.unwrap_or(20)", "pack.food_ticks.unwrap_or(10)") if modern else ("20","10")
        first = f"if self.health.tick_count % {heal} == 0 {{"
        second = f"if self.health.tick_count % {food} == 0 && self.health.food.needs_food() {{"
        if src.count(first) != 1 or src.count(second) != 1:
            raise ValueError("unexpected hunger API")
        src = src.replace(first, f"let due = baseline_rules::due(self.health.tick_count, {heal}, {food});\n        if due & 1 != 0 {{")
        src = src.replace(second,"if due & 2 != 0 && self.health.food.needs_food() {")
        path.write_bytes((src+'\n#[path = "baseline_rules.rs"]\npub mod baseline_rules;\n').encode())
    symbol = "nclr_run_baseline_264" if modern else "nclr_run_baseline_263"
    if symbol not in ios.read_text(encoding="utf8"):
        with ios.open("ab") as f:
            f.write(("\n"+BRIDGE.replace("RUN_BASELINE",symbol)).encode())


BRIDGE = """
#[unsafe(no_mangle)]
pub extern "C" fn RUN_BASELINE(resources: *const c_char, home: *const c_char, pack: *const c_char) -> i32 {
    use horizon_client::hunger::baseline_rules;
    if pack.is_null() { return 4; }
    let Ok(text) = unsafe { CStr::from_ptr(pack) }.to_str() else { return 4; };
    let path = std::path::Path::new(text);
    if !path.is_absolute() || !path.ends_with("runtime-v12.hmod") { return 4; }
    let result = baseline_rules::install(path, |bytes| {
        let module = horizon_mod_wasm::pack_logic::Logic::load(bytes, &["regeneration".into()])?;
        Ok(move |args| module.call("regeneration", args, 3.0))
    });
    if let Err(e) = result {
        eprintln!("NCLR engine pack refused: {e}");
        return 4;
    }
    let status = horizon_ios_run(resources, home);
    baseline_rules::clear();
    status
}
"""

if __name__ == "__main__":
    install(Path(sys.argv[1]),sys.argv[2])
