use hzr_legacy_runtime::models::ModelLibrary;
use hzr_legacy_runtime::registry::Registry;
use std::path::Path;
fn main() {
    let root = std::env::var("MC_1122_EXPORT_DIR").unwrap_or_else(|_| "/tmp/lego".into());
    let registry = Registry::load_from_dir(Path::new(&root)).unwrap();
    let mut lib = ModelLibrary::load_from_dir(Path::new(&root)).unwrap();
    for name in ["grass", "snow_layer", "dirt", "stone", "leaves", "log"] {
        let id = registry.block_id(name).unwrap();
        for meta in [0u8, 1] {
            let state = registry.state_for(id, meta);
            let def = registry.state_def(state);
            let vms = lib.resolved_models_for_state(&registry, state);
            println!("{name} meta{meta} raw={} props={:?} path={:?} vms={:?}", state.raw(), def.map(|d| &d.properties), lib.blockstate_path(&registry, state), vms);
            for vm in vms {
                if let Some(m) = lib.models.get(&vm.model) {
                    println!("  model {} textures={:?} elements={}", m.path, m.textures, m.elements.len());
                    if let Some(e) = m.elements.first() {
                        for (fi, f) in &e.faces {
                            let resolved = f.texture.strip_prefix('#').and_then(|k| m.textures.get(k)).cloned().unwrap_or_else(|| f.texture.clone());
                            println!("    face {} tex {} -> {} tint {} uv {:?}", fi, f.texture, resolved, f.tintindex, f.uv);
                        }
                    }
                }
            }
        }
    }
    println!("texture count {}", lib.textures.len());
    for t in ["blocks/grass_top", "blocks/grass_side", "blocks/grass_side_snowed", "blocks/snow", "blocks/dirt"] {
        println!("{} idx {:?}", t, lib.texture_index.get(t));
    }
}
