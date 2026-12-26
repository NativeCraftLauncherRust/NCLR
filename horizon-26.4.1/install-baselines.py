"""Install the shared pack runtime and mod import adapter in both prepared trees."""
from pathlib import Path
import hashlib
import re
import shutil
import sys

INTERACTIONS = {'start': '833249c570d6cb42a508ceae7e267603590f771160937732cf88658077c44eaf', 'continue_destroy': 'd559a195f82d1c3e06a316c3885d37b74dcdcdedda62b031687e6bef168ff4b2', 'start_attack': 'be88190bce1f9731c0656fb4cd5d5b8541ab1d89ec6dbe9495574858de28f86b', 'start_use_item': '6573ae67b0333eddca28e51fb1fe72cd5092ac89d5578fdd3d8d684525cde52a'}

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
        shutil.copyfile(HERE/"food_host.rs",wasm/"food_host.rs")
    shutil.copyfile(HERE/"dynamic_api.rs",wasm/"dynamic_api.rs")
    lib = wasm/"lib.rs"
    if "pub mod dynamic_api;" not in lib.read_text(encoding="utf8"):
        with lib.open("ab") as f:
            f.write(b"\npub mod dynamic_api;\n")
    # Keep all original horizon.* and env.* linkage intact.
    link = wasm/"link.rs"
    text = link.read_text(encoding="utf8")
    marker = 'match (module, name, import.ty()) {'
    if '("nclr_api", symbol,' not in text:
        if text.count(marker)!=1:
            raise ValueError("unexpected WASM import resolver")
        text=text.replace(marker,marker+"""
                        ("nclr_text", symbol, ExternType::Func(_)) => {
                            let call = crate::dynamic_api::bind_text(symbol).ok_or_else(unresolved)?;
                            Extern::Func(wasmtime::Func::wrap(&mut store,
                                move |mut caller: wasmtime::Caller<'_, T>, p:i32,n:i32,q:i32,cap:i32| {
                                    crate::dynamic_api::transfer(memory.data_mut(&mut caller),p,n,q,cap,&call)
                                }))
                        }
                        ("nclr_api", symbol, ExternType::Func(_)) => {
                            let call = crate::dynamic_api::bind(symbol).ok_or_else(unresolved)?;
                            Extern::Func(wasmtime::Func::wrap(&mut store,call))
                        }""")
        link.write_bytes(text.encode())
    shutil.copyfile(HERE/"baseline_rules.rs",client/"baseline_rules.rs")
    shutil.copyfile(HERE/"regeneration.rs",client/"regeneration.rs")
    path = client/"hunger.rs"
    if not modern:
        src = path.read_text(encoding="utf8")
        anchor = "        self.food_tick_full(context, level, resources, rules)"
        if "baseline_rules::food_step(" not in src:
            if src.count(anchor) != 1:
                raise ValueError("unexpected 26.3 food tick")
            bridge = """        // No heal or starvation callbacks are possible on this branch.
        let data = &mut self.health.food;
        if !rules.natural_regeneration && (2..=20).contains(&data.food)
            && data.exhaustion > 4.0 && data.exhaustion <= 40.0
            && (0.0..=20.0).contains(&data.saturation)
        {
            let mode = match crate::gameplay_knobs::food_difficulty(rules.difficulty) {
                Difficulty::Peaceful => 0,
                Difficulty::Easy => 1,
                Difficulty::Normal => 2,
                Difficulty::Hard => 3,
            };
            let input = (data.food, data.saturation, data.exhaustion, data.timer, 20, 18);
            if let Some((food, sat, ex, 0, 0.0)) = baseline_rules::food_step(input, mode) {
                if (1..=data.food).contains(&food) && (0.0..=data.saturation).contains(&sat)
                    && (0.0..data.exhaustion).contains(&ex)
                {
                    data.food = food;
                    data.saturation = sat;
                    data.exhaustion = ex;
                    data.timer = 0;
                    return Ok(());
                }
            }
        }
"""
            path.write_bytes(src.replace(anchor, bridge + anchor).encode())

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
    src = path.read_text(encoding="utf8")
    if "baseline_rules::event(" not in src:
        for target,event,decl in [("self.health.food.add_exhaustion(amount);","exhaustion","let amount = "),
                                  ("let mut cancel = false;","heal","amount = ")]:
            if target not in src:
                raise ValueError("unexpected event hook")
            hook = (f'baseline_rules::event("{event}", amount, self.health.tick_count, '
                    'self.health.food.food as i32, self.health.food.saturation);')
            src = src.replace(target, decl+hook+"\n                "+target, 1)
        path.write_bytes(src.encode())
    actions = client/"first_person.rs"
    source = actions.read_text(encoding="utf8")
    if "mod nclr_interactions;" not in source:
        for method, digest in INTERACTIONS.items():
            match = re.search(r"(?ms)^    pub fn "+method+r"\(.*?^    }",source)
            if not match or hashlib.sha256(match[0].encode()).hexdigest()!=digest:
                raise ValueError("review changed interaction method: "+method)
            prefix = re.sub(r"(?:    ///[^\n]*\n)+\Z",lambda m:m[0].replace("    ///","    //"),source[:match.start()])
            source = prefix+"    nclr_interactions::shared_"+method+"!();"+source[match.end():]
        actions.write_bytes((source+'\n#[path = "interactions.rs"]\nmod nclr_interactions;\n').encode())
    shutil.copyfile(HERE/"interactions.rs",client/"interactions.rs")
    symbol = "nclr_run_baseline_264" if modern else "nclr_run_baseline_263"
    existing = ios.read_text(encoding="utf8")
    if symbol in existing and "dynamic_api::install" not in existing:
        raise ValueError("stale baseline bridge, prepare a clean engine checkout")
    if symbol not in existing:
        with ios.open("ab") as f:
            f.write(("\n"+BRIDGE.replace("RUN_BASELINE",symbol)).encode())
    # Both prepared clients consume the same reviewed simulation/network/render
    # implementations, preserving each containing module's visibility and imports.
    import runpy
    runpy.run_path(str(HERE / "install-shared-core.py"))["install"](root)


BRIDGE = """
#[unsafe(no_mangle)]
pub extern "C" fn RUN_BASELINE_abi() -> u32 { 14 }

#[unsafe(no_mangle)]
pub extern "C" fn RUN_BASELINE(resources: *const c_char, home: *const c_char, pack: *const c_char) -> i32 {
    use horizon_client::hunger::baseline_rules;
    if pack.is_null() { return 4; }
    let Ok(text) = unsafe { CStr::from_ptr(pack) }.to_str() else { return 4; };
    let path = std::path::Path::new(text);
    if !path.is_absolute() || !(path.ends_with("runtime-v12.nclr") || path.ends_with("runtime-v13.nclr") || path.ends_with("runtime-v14.nclr") || path.ends_with("runtime-v12.hmod") || path.ends_with("runtime-v13.hmod")) { return 4; }
    let result = baseline_rules::install(path, |bytes| {
        let module = horizon_mod_wasm::pack_logic::Logic::load(bytes, &["regeneration".into()])?;
        Ok(move |args| module.call("regeneration", args, 3.0))
    }, horizon_mod_wasm::dynamic_api::install, horizon_mod_wasm::dynamic_api::dispatch, |bytes| {
        let guest = horizon_mod_wasm::pack_logic::food_host::FoodModule::load(bytes)?;
        Ok(Box::new(move |input, queries| guest.step(input, queries)))
    });
    if let Err(e) = result {
        eprintln!("NCLR engine pack refused: {e}");
        return 4;
    }
    let status = horizon_ios_run(resources, home);
    baseline_rules::clear();
    horizon_mod_wasm::dynamic_api::clear();
    status
}
"""

if __name__ == "__main__":
    install(Path(sys.argv[1]),sys.argv[2])
