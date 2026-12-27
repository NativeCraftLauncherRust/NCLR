// Bind the admitted registry to this world's immutable state table. A
// retained predicate must not consult the next session while matching.
#[derive(Clone)]
struct FluidHolders {
    keys: Arc<Vec<(&'static str, FluidKind)>>,
    masks: [u8; 5],
}

impl FluidHolders {
    fn snapshot() -> Self {
        let mut masks = [0; 5];
        let mut keys = Vec::new();
        for [flow, source] in crate::save_session::fluid_registry() {
            let mask = (1u8 << flow) | (1u8 << source);
            masks[flow as usize] = mask;
            masks[source as usize] = mask;
            let kind = FluidKind::ALL[source as usize];
            keys.push((kind.name(), kind));
        }
        for (handle, fluid) in crate::fluid::mod_fluids() {
            keys.push((fluid.id.as_str(), FluidKind::Mod(handle)));
            keys.push((fluid.flowing_id.as_str(), FluidKind::ModFlowing(handle)));
        }
        Self { keys: Arc::new(keys), masks }
    }

    fn lookup(&self, name: &str) -> Result<FluidKind, DecodeError> {
        let id = identifier(name)?;
        self.keys.iter().find_map(|&(key, kind)| (key == id).then_some(kind))
            .ok_or_else(|| DecodeError::Registry(format!("unknown fluid {name}")))
    }

    fn mask(&self, kind: FluidKind) -> u8 {
        kind.vanilla_index().map_or(0, |i| self.masks[i as usize])
    }
}
