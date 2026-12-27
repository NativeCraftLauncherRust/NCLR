use hzr_fetch::nbt;
use serde_json::Value;

pub(crate) fn verify(
    bytes: &[u8],
    entries: &[nbt::Entry],
    version: i32,
    names: &[String],
    models: &serde_json::Map<String, Value>,
    render: &Value,
) -> Result<(), String> {
    let field = |name: &str, kind: u8| {
        let mut matches = entries.iter().filter(|e| e.name == name);
        let entry = matches.next().ok_or_else(|| format!("missing {name}"))?;
        if matches.next().is_some() || bytes[entry.start] != kind {
            return Err(format!("duplicate or invalid {name}"));
        }
        Ok(&bytes[entry.start + 3 + name.len()..entry.end])
    };
    if field("DataVersion", 3)? != version.to_be_bytes() {
        return Err("occlusion DataVersion mismatch".into());
    }
    let count = |key| -> Result<usize, String> {
        let list = field(key, 9)?;
        if list.len() < 5 || list[0] != 10 {
            return Err(format!("invalid {key} list"));
        }
        Ok(u32::from_be_bytes(list[1..5].try_into().unwrap()) as usize)
    };
    let shapes = count("shapes")?;
    let states = count("states")?;
    let indices = field("cached_shapes", 11)?;
    if indices.len() < 4 || (indices.len() - 4) / 4 != states {
        return Err("occlusion state count mismatch".into());
    }
    for (id, index) in indices[4..].chunks_exact(4).enumerate() {
        if u32::from_be_bytes(index.try_into().unwrap()) as usize >= shapes {
            return Err(format!("invalid occlusion shape at state {id}"));
        }
    }
    let mut next = 0;
    for name in names {
        let row = &render[name];
        let ids = row["states"]
            .as_array()
            .ok_or_else(|| format!("missing render states for {name}"))?;
        if ids.is_empty()
            || models
                .get(name)
                .and_then(|v| v["states"].as_array())
                .map(Vec::len)
                != Some(ids.len())
            || !row["face_occluding_ice_tag"].is_boolean()
            || !row["bars_tag"].is_boolean()
            || !row["can_occlude"].is_boolean()
            || !matches!(
                row["rule"].as_str(),
                Some(
                    "never"
                        | "same_block"
                        | "ice"
                        | "bars"
                        | "leaves"
                        | "liquid"
                        | "mangrove_roots"
                )
            )
        {
            return Err(format!("invalid render definition for {name}"));
        }
        for id in ids {
            if id.as_u64() != Some(next) {
                return Err(format!("unexpected render state for {name} at {next}"));
            }
            next += 1;
        }
    }
    if next != states as u64 {
        return Err("render and occlusion state counts disagree".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn staged_tables_must_share_version_order_and_valid_shapes() {
        let mut bytes = vec![10, 0, 0];
        for (tag, key, payload) in [
            (3, "DataVersion", &5023_i32.to_be_bytes()[..]),
            (9, "states", &[10, 0, 0, 0, 1, 0][..]),
            (9, "shapes", &[10, 0, 0, 0, 1, 0][..]),
            (11, "cached_shapes", &[0, 0, 0, 1, 0, 0, 0, 0][..]),
        ] {
            bytes.extend([tag, 0, key.len() as u8]);
            bytes.extend(key.as_bytes());
            bytes.extend(payload);
        }
        bytes.push(0);
        let names = vec![String::from("minecraft:stone")];
        let models =
            json!({"minecraft:stone":{"states":[{}]},"minecraft:item_frame":{"states":[{},{}]}});
        let mut render = json!({"minecraft:stone":{"states":[0],"bars_tag":false,
            "can_occlude":true,"face_occluding_ice_tag":false,"rule":"never"}});
        let check = |data: &[u8], version, rows: &Value| {
            verify(
                data,
                &nbt::entries(data).unwrap(),
                version,
                &names,
                models.as_object().unwrap(),
                rows,
            )
        };
        check(&bytes, 5023, &render).unwrap();
        assert!(check(&bytes, 5141, &render).is_err());
        let pos = bytes.len() - 5;
        for bad in [-1_i32, 1] {
            let mut broken = bytes.clone();
            broken[pos..pos + 4].copy_from_slice(&bad.to_be_bytes());
            assert!(check(&broken, 5023, &render).is_err());
        }
        render["minecraft:stone"]["states"] = json!([1]);
        assert!(check(&bytes, 5023, &render).is_err());
        render["minecraft:stone"]["states"] = json!([0]);
        render["minecraft:stone"]["face_occluding_ice_tag"] = Value::Null;
        assert!(check(&bytes, 5023, &render).is_err());
    }
}
