use horizon_core::nbt::{Compound, JavaString, Tag};
use serde::Deserialize;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NbtTransform {
    pub scope: String,
    pub name: String,
    #[serde(default)]
    pub read: Vec<NbtOp>,
    #[serde(default)]
    pub write: Vec<NbtOp>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NbtOp {
    pub from: String,
    pub to: String,
    #[serde(rename = "type")]
    pub kind: String,
}

fn valid_nbt_path(path: &str) -> bool {
    let parts: Vec<_> = path.split('.').collect();
    !path.is_empty() && parts.len() <= 8 && parts.iter().all(|p| {
        !p.is_empty() && p.len() <= 64 && p.bytes().all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
    })
}

fn nbt_parent<'a>(root: &'a mut Tag, path: &str) -> Option<(&'a mut Compound, JavaString)> {
    let mut parts = path.split('.').peekable();
    let leaf = JavaString::from(parts.next_back()?);
    let mut node = root;
    for part in parts {
        node = match node {
            Tag::Compound(map) => map.get_mut(&JavaString::from(part))?,
            _ => return None,
        };
    }
    match node { Tag::Compound(map) => Some((map, leaf)), _ => None }
}

pub(crate) fn apply_nbt_ops(root: &mut Tag, ops: &[NbtOp]) -> Result<(), String> {
    let mut candidate = root.clone();
    apply_nbt_ops_in_place(&mut candidate, ops)?;
    *root = candidate;
    Ok(())
}

fn apply_nbt_ops_in_place(root: &mut Tag, ops: &[NbtOp]) -> Result<(), String> {
    if ops.len() > 64 { return Err("too many NBT transform operations".into()); }
    for op in ops {
        if !valid_nbt_path(&op.from) || !valid_nbt_path(&op.to) { return Err("invalid NBT transform path".into()); }
        if !matches!(op.kind.as_str(), "rename" | "int_to_long" | "long_to_int_checked" | "string_to_string") {
            return Err("unsupported NBT transform type".into());
        }
        let value = nbt_parent(root, &op.from).and_then(|(map, key)| map.remove(&key));
        let Some(value) = value else { continue };
        let value = match op.kind.as_str() {
            "rename" => value,
            "int_to_long" => match value { Tag::Int(v) => Tag::Long(i64::from(v)), _ => return Err("NBT int_to_long type mismatch".into()) },
            "long_to_int_checked" => match value { Tag::Long(v) if i32::try_from(v).is_ok() => Tag::Int(v as i32), _ => return Err("NBT long_to_int_checked overflow or type mismatch".into()) },
            "string_to_string" => match value { Tag::String(v) => Tag::String(v), _ => return Err("NBT string type mismatch".into()) },
            _ => unreachable!(),
        };
        let Some((map, key)) = nbt_parent(root, &op.to) else { return Err("NBT transform destination missing".into()) };
        if map.contains_key(&key) { return Err("NBT transform destination already exists".into()); }
        map.insert(key, value);
    }
    Ok(())
}

pub fn validate_nbt_transforms(transforms: &[NbtTransform]) -> Result<(), String> {
    use std::collections::BTreeSet;
    if transforms.len() > 128 { return Err("too many NBT transforms".into()); }
    let mut seen = BTreeSet::new();
    for spec in transforms {
        if !matches!(spec.scope.as_str(), "world_saved_data" | "chunk")
            || spec.name.is_empty() || spec.name.len() > 128
            || (spec.scope == "chunk" && spec.name != "root")
            || !seen.insert((spec.scope.as_str(), spec.name.as_str()))
        { return Err("invalid or duplicate NBT transform profile".into()); }
        for ops in [&spec.read, &spec.write] {
            if ops.len() > 64 { return Err("too many NBT transform operations".into()); }
            for op in ops {
                if !valid_nbt_path(&op.from) || !valid_nbt_path(&op.to)
                    || !matches!(op.kind.as_str(), "rename" | "int_to_long" | "long_to_int_checked" | "string_to_string")
                { return Err("invalid NBT transform operation".into()); }
            }
        }
    }
    Ok(())
}


// New session packs must provide inverse operations in reverse order.
pub fn validate_session(specs: &[NbtTransform]) -> Result<(), String> {
    validate_nbt_transforms(specs)?;
    for spec in specs {
        if spec.read.is_empty() || spec.read.len() != spec.write.len() {
            return Err("missing inverse NBT operations".into());
        }
        // Disallow overlapping paths, including ancestor moves, so a second
        // pass cannot consume an earlier result or move an entire subtree twice.
        let mut paths = std::collections::BTreeSet::new();
        for (a,b) in spec.read.iter().zip(spec.write.iter().rev()) {
            for path in [&a.from, &a.to] {
                if spec.scope == "chunk" && path.split('.').next() == Some("DataVersion") {
                    return Err("reserved chunk DataVersion".into());
                }
                if !paths.insert(path.as_str()) {
                    return Err("overlapping NBT paths".into());
                }
            }
            let inverse = match a.kind.as_str() {
                "int_to_long" => "long_to_int_checked",
                "long_to_int_checked" => "int_to_long",
                other => other,
            };
            if a.from != b.to || a.to != b.from || b.kind != inverse {
                return Err("non-invertible NBT operations".into());
            }
        }
        for path in &paths {
            for (i, _) in path.match_indices('.') {
                if paths.contains(&path[..i]) { return Err("nested NBT paths".into()); }
            }
        }
    }
    Ok(())
}

pub fn transform(specs: &[NbtTransform], scope: &str, name: &str, mut data: Tag, write: bool) -> Tag {
    transform_mut(specs, scope, name, &mut data, write);
    data
}

pub fn transform_mut(specs: &[NbtTransform], scope: &str, name: &str, data: &mut Tag, write: bool) {
    if let Some(spec) = specs.iter().find(|t| t.scope == scope && t.name == name) {
        let ops = if write { &spec.write } else { &spec.read };
        // An absent source is a no-op. If none exist, no operation can
        // produce a later source, so even a large modded chunk needs no copy.
        if ops.iter().any(|op| {
            op.from.split('.').try_fold(&*data, |node, key| node.get(key)).is_some()
        }) {
            // Commit only after the entire sequence succeeds.
            let _ = apply_nbt_ops(data, ops);
        }
    }
}

// Keep DataVersion outside the guest transform and move large saved-data
// subtrees instead of cloning them on the legacy path.
pub fn unpack_saved(root: Tag, transform: impl FnOnce(Tag) -> Tag) -> Option<Tag> {
    let Tag::Compound(mut map) = root else { return None };
    map.remove(&JavaString::from("data")).map(transform)
}

pub fn pack_saved(data: Tag, version: i32, transform: impl FnOnce(Tag) -> Tag) -> Tag {
    Tag::compound([("data", transform(data)), ("DataVersion", Tag::Int(version))])
}
