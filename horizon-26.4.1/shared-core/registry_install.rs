use horizon_protocol::{packets::configuration::RegistryData, registry::Dynamic};

/// Stage one complete packet before replacing the registry. Resource lookup
/// uses translated names, while the host retains ownership of NBT and quotas.
pub fn install(
    registries: &mut Dynamic,
    mut packet: RegistryData,
    wire: i32,
    map: impl FnOnce(i32, &mut RegistryData) -> Result<(), String>,
    prepare: impl FnOnce(&mut RegistryData),
) -> Result<(), Failure> {
    map(wire, &mut packet).map_err(Failure::Alias)?;
    prepare(&mut packet);
    registries.try_add(packet).map_err(Failure::Limit)
}

#[derive(Debug)]
pub enum Failure {
    Alias(String),
    Limit(String),
}
