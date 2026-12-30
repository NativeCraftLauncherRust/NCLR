//! The codec graph comes from the local registration. Complex registry values
//! are delegated to the connection's existing protocol reader.
use super::*;
const MAX_VALUES: usize = 4096;
const MAX_DEPTH: u8 = 16;
const MAX_PACKET: usize = 1 << 20;
const MAX_OUT: usize = 32767;

pub trait NativeWire {
    fn block_snapshot(
        &self,
        _vm: &mut Vm,
        _pos: [i32; 3],
    ) -> Result<Option<(String, String, Value)>> {
        Ok(None)
    }
    fn read(&self, _vm: &mut Vm, _host: &mut Host, kind: &str, _src: &mut &[u8]) -> Result<Value> {
        Err(Error::new(format!("unsupported stream codec {kind}")))
    }
    fn write(&self, _vm: &Vm, kind: &str, _value: Value, _out: &mut Vec<u8>) -> Result<()> {
        Err(Error::new(format!("unsupported output codec {kind}")))
    }
}
impl NativeWire for () {}

fn take<const N: usize>(src: &mut &[u8]) -> Result<[u8; N]> {
    let (bytes, rest) = src.split_first_chunk::<N>().ok_or("truncated stream")?;
    *src = rest;
    Ok(*bytes)
}
fn variable(src: &mut &[u8], bits: u32) -> Result<u64> {
    let mut n = 0;
    for i in (0..bits).step_by(7) {
        let [b] = take(src)?;
        if i + 7 >= bits && (b as u32) >= (1 << (bits - i)) {
            return Err("varint overflow".into());
        }
        n |= u64::from(b & 127) << i;
        if b & 128 == 0 {
            return Ok(n);
        }
    }
    Err("varint length".into())
}
fn var(out: &mut Vec<u8>, mut n: u64) {
    while n >= 128 {
        out.push(n as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
}
fn utf_limit(kind: &str) -> Result<usize> {
    match kind {
        "STRING_UTF8" | "STRING" | "PLAYER_NAME" | "IDENTIFIER" => Ok(32767),
        _ => kind
            .strip_prefix("STRING_UTF8/")
            .and_then(|s| s.parse().ok())
            .filter(|n| *n <= 32767)
            .ok_or_else(|| "string limit".into()),
    }
}
fn boolean(src: &mut &[u8]) -> Result<bool> {
    match take(src)? {
        [0] => Ok(false),
        [1] => Ok(true),
        _ => Err("boolean value".into()),
    }
}
fn list_limit(vm: &Vm, codec: Value) -> Result<usize> {
    Ok(vm
        .obj(codec)?
        .get("#max")
        .map(|v| v.int())
        .transpose()?
        .unwrap_or(1024)
        .clamp(0, 1024) as usize)
}
fn nbt_read_utf(src: &mut &[u8]) -> Result<String> {
    let count = u16::from_be_bytes(take(src)?) as usize;
    let bytes = src.split_off(..count).ok_or("truncated nbt string")?;
    let mut units = Vec::with_capacity(count);
    let mut index = 0;
    while index < bytes.len() {
        let first = bytes[index];
        if first & 0x80 == 0 {
            units.push(u16::from(first));
            index += 1;
        } else if first & 0xe0 == 0xc0 {
            let second = *bytes.get(index + 1).ok_or("truncated nbt string")?;
            if second & 0xc0 != 0x80 {
                return Err("invalid nbt string".into());
            }
            units.push((u16::from(first & 0x1f) << 6) | u16::from(second & 0x3f));
            index += 2;
        } else if first & 0xf0 == 0xe0 {
            let second = *bytes.get(index + 1).ok_or("truncated nbt string")?;
            let third = *bytes.get(index + 2).ok_or("truncated nbt string")?;
            if second & 0xc0 != 0x80 || third & 0xc0 != 0x80 {
                return Err("invalid nbt string".into());
            }
            units.push(
                (u16::from(first & 0x0f) << 12)
                    | (u16::from(second & 0x3f) << 6)
                    | u16::from(third & 0x3f),
            );
            index += 3;
        } else {
            return Err("invalid nbt string".into());
        }
    }
    String::from_utf16(&units).map_err(|_| "invalid nbt string".into())
}

fn nbt_write_utf(out: &mut Vec<u8>, text: &str) -> Result<()> {
    let mut bytes = Vec::with_capacity(text.len());
    for unit in text.encode_utf16() {
        match unit {
            0x0001..=0x007f => bytes.push(unit as u8),
            0x0000 | 0x0080..=0x07ff => {
                bytes.push(0xc0 | (unit >> 6) as u8);
                bytes.push(0x80 | (unit & 0x3f) as u8);
            }
            _ => {
                bytes.push(0xe0 | (unit >> 12) as u8);
                bytes.push(0x80 | ((unit >> 6) & 0x3f) as u8);
                bytes.push(0x80 | (unit & 0x3f) as u8);
            }
        }
    }
    if bytes.len() > u16::MAX as usize {
        return Err("nbt string length".into());
    }
    out.extend((bytes.len() as u16).to_be_bytes());
    out.extend_from_slice(&bytes);
    Ok(())
}

fn nbt_read_payload(
    vm: &mut Vm,
    h: &mut Host,
    src: &mut &[u8],
    kind: u8,
    depth: u8,
) -> Result<Value> {
    if depth > MAX_DEPTH {
        return Err("nbt depth".into());
    }
    vm.charge(2)?;
    match kind {
        0 => crate::tag::make(vm, 0, Null),
        1 => {
            let value = i8::from_be_bytes(take(src)?) as i32;
            crate::tag::make(vm, 1, I(value))
        }
        2 => {
            let value = i16::from_be_bytes(take(src)?) as i32;
            crate::tag::make(vm, 2, I(value))
        }
        3 => {
            let value = i32::from_be_bytes(take(src)?);
            crate::tag::make(vm, 3, I(value))
        }
        4 => {
            let value = i64::from_be_bytes(take(src)?);
            crate::tag::make(vm, 4, J(value))
        }
        5 => {
            let value = f32::from_be_bytes(take(src)?);
            crate::tag::make(vm, 5, F(value))
        }
        6 => {
            let value = f64::from_be_bytes(take(src)?);
            crate::tag::make(vm, 6, D(value))
        }
        7 => {
            let count = i32::from_be_bytes(take(src)?);
            if !(0..=65536).contains(&count) {
                return Err("nbt byte array length".into());
            }
            let count = count as usize;
            let bytes = src.split_off(..count).ok_or("truncated nbt byte array")?;
            let values = bytes.iter().map(|b| I(*b as i8 as i32)).collect::<Vec<_>>();
            let array = vm.sequence("[B", &values)?;
            crate::tag::make(vm, 7, array)
        }
        8 => {
            let text = nbt_read_utf(src)?;
            let value = vm.string(&text)?;
            crate::tag::make(vm, 8, value)
        }
        9 => {
            let [element_kind] = take(src)?;
            let count = i32::from_be_bytes(take(src)?);
            if !(0..=65536).contains(&count) {
                return Err("nbt list length".into());
            }
            let mut values = Vec::with_capacity(count as usize);
            for _ in 0..count {
                values.push(nbt_read_payload(vm, h, src, element_kind, depth + 1)?);
            }
            let list = vm.sequence("java/util/List", &values)?;
            crate::tag::make(vm, 9, list)
        }
        10 => {
            let compound = vm.alloc("net/minecraft/nbt/CompoundTag")?;
            loop {
                let [child_kind] = take(src)?;
                if child_kind == 0 {
                    break;
                }
                let name = nbt_read_utf(src)?;
                let value = nbt_read_payload(vm, h, src, child_kind, depth + 1)?;
                crate::tag::put(vm, compound, &name, value)?;
            }
            Ok(compound)
        }
        11 => {
            let count = i32::from_be_bytes(take(src)?);
            if !(0..=65536).contains(&count) {
                return Err("nbt int array length".into());
            }
            let mut values = Vec::with_capacity(count as usize);
            for _ in 0..count {
                values.push(I(i32::from_be_bytes(take(src)?)));
            }
            let array = vm.sequence("[I", &values)?;
            crate::tag::make(vm, 11, array)
        }
        12 => {
            let count = i32::from_be_bytes(take(src)?);
            if !(0..=65536).contains(&count) {
                return Err("nbt long array length".into());
            }
            let mut values = Vec::with_capacity(count as usize);
            for _ in 0..count {
                values.push(J(i64::from_be_bytes(take(src)?)));
            }
            let array = vm.sequence("[J", &values)?;
            crate::tag::make(vm, 12, array)
        }
        _ => Err("unknown nbt tag type".into()),
    }
}

fn nbt_read_root(vm: &mut Vm, h: &mut Host, src: &mut &[u8]) -> Result<(u8, Value)> {
    let [kind] = take(src)?;
    if kind == 0 {
        return Ok((0, crate::tag::make(vm, 0, Null)?));
    }
    let value = nbt_read_payload(vm, h, src, kind, 0)?;
    Ok((kind, value))
}

fn nbt_write_payload(vm: &Vm, tag: Value, out: &mut Vec<u8>, depth: u8) -> Result<()> {
    if depth > MAX_DEPTH {
        return Err("nbt depth".into());
    }
    let kind = crate::tag::kind(vm, tag)?;
    match kind {
        0 => {}
        1 => out.push(crate::tag::raw(vm, tag)?.int()? as u8),
        2 => out.extend((crate::tag::raw(vm, tag)?.int()? as i16).to_be_bytes()),
        3 => out.extend(crate::tag::raw(vm, tag)?.int()?.to_be_bytes()),
        4 => out.extend(crate::tag::raw(vm, tag)?.long()?.to_be_bytes()),
        5 => out.extend(crate::tag::raw(vm, tag)?.float()?.to_be_bytes()),
        6 => out.extend(crate::tag::raw(vm, tag)?.double()?.to_be_bytes()),
        7 => {
            let raw = crate::tag::raw(vm, tag)?;
            let values = &vm.obj(raw)?.elements;
            if values.len() > 65536 {
                return Err("nbt byte array length".into());
            }
            out.extend((values.len() as i32).to_be_bytes());
            for value in values {
                out.push(value.int()? as u8);
            }
        }
        8 => {
            let raw = crate::tag::raw(vm, tag)?;
            let text = vm.text(raw)?;
            nbt_write_utf(out, text)?;
        }
        9 => {
            let raw = crate::tag::raw(vm, tag)?;
            let values = &vm.obj(raw)?.elements;
            if values.len() > 65536 {
                return Err("nbt list length".into());
            }
            let element_kind = match values.first() {
                Some(value) => crate::tag::kind(vm, *value)?,
                None => 0,
            };
            out.push(element_kind);
            out.extend((values.len() as i32).to_be_bytes());
            for value in values {
                nbt_write_payload(vm, *value, out, depth + 1)?;
            }
        }
        10 => {
            let entries = crate::tag::entries(vm, tag)?
                .map(|(key, value)| (key.to_owned(), value))
                .collect::<Vec<_>>();
            for (key, value) in entries {
                let child_kind = crate::tag::kind(vm, value)?;
                out.push(child_kind);
                nbt_write_utf(out, &key)?;
                nbt_write_payload(vm, value, out, depth + 1)?;
            }
            out.push(0);
        }
        11 => {
            let raw = crate::tag::raw(vm, tag)?;
            let values = &vm.obj(raw)?.elements;
            if values.len() > 65536 {
                return Err("nbt int array length".into());
            }
            out.extend((values.len() as i32).to_be_bytes());
            for value in values {
                out.extend(value.int()?.to_be_bytes());
            }
        }
        12 => {
            let raw = crate::tag::raw(vm, tag)?;
            let values = &vm.obj(raw)?.elements;
            if values.len() > 65536 {
                return Err("nbt long array length".into());
            }
            out.extend((values.len() as i32).to_be_bytes());
            for value in values {
                out.extend(value.long()?.to_be_bytes());
            }
        }
        _ => return Err("unknown nbt tag type".into()),
    }
    Ok(())
}

fn nbt_write_root(vm: &Vm, tag: Value, out: &mut Vec<u8>) -> Result<()> {
    let kind = crate::tag::kind(vm, tag)?;
    out.push(kind);
    if kind != 0 {
        nbt_write_payload(vm, tag, out, 0)?;
    }
    Ok(())
}

fn nbt_string(vm: &Vm, tag: Value) -> Result<String> {
    if crate::tag::kind(vm, tag)? != 8 {
        return Err("expected nbt string".into());
    }
    Ok(vm.text(crate::tag::raw(vm, tag)?)?.to_owned())
}

fn nbt_bool(vm: &Vm, tag: Value) -> Result<bool> {
    Ok(crate::tag::raw(vm, tag)?.int()? != 0)
}

fn nbt_list_elements(vm: &Vm, tag: Value) -> Result<Vec<Value>> {
    if crate::tag::kind(vm, tag)? != 9 {
        return Err("expected nbt list".into());
    }
    let raw = crate::tag::raw(vm, tag)?;
    Ok(vm.obj(raw)?.elements.clone())
}

fn nbt_compound_entries(vm: &Vm, tag: Value) -> Result<Vec<(String, Value)>> {
    if crate::tag::kind(vm, tag)? != 10 {
        return Err("expected nbt compound".into());
    }
    Ok(crate::tag::entries(vm, tag)?
        .map(|(key, value)| (key.to_owned(), value))
        .collect())
}

fn nbt_compound_get(vm: &Vm, tag: Value, key: &str) -> Result<Option<Value>> {
    Ok(nbt_compound_entries(vm, tag)?
        .into_iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value))
}

fn identifier_path(id: &str) -> &str {
    id.split_once(':').map(|(_, path)| path).unwrap_or(id)
}

fn compilable_string(vm: &mut Vm, source: &str, compiled: Value) -> Result<Value> {
    let object = vm.named("net/minecraft/util/CompilableString", source)?;
    let value = vm.string(source)?;
    vm.set(object, "#source", value)?;
    vm.set(object, "#compiled", compiled)?;
    Ok(object)
}

fn compilable_source(vm: &Vm, value: Value) -> Result<String> {
    if vm.kind(value).ok() == Some("net/minecraft/util/CompilableString") {
        if let Some(source) = vm.obj(value)?.get("#source") {
            return Ok(vm.text(source)?.to_owned());
        }
    }
    Ok(vm.text(value)?.to_owned())
}

fn uuid_from_ints(values: &[Value]) -> Result<String> {
    if values.len() != 4 {
        return Err("invalid profile uuid".into());
    }
    let mut bytes = [0u8; 16];
    for (index, value) in values.iter().enumerate() {
        bytes[index * 4..index * 4 + 4].copy_from_slice(&(value.int()? as u32).to_be_bytes());
    }
    let hex = bytes.iter().map(|byte| format!("{byte:02x}")).collect::<String>();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    ))
}

fn profile_from_nbt(vm: &mut Vm, tag: Value) -> Result<Value> {
    let profile = vm.alloc("net/minecraft/world/item/component/ResolvableProfile")?;
    let entries = nbt_compound_entries(vm, tag)?;
    let get = |key: &str| {
        entries
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| *value)
    };
    if let Some(value) = get("name") {
        let name = nbt_string(vm, value)?;
        let text = vm.string(&name)?;
        vm.set(profile, "#name", text)?;
        vm.obj_mut(profile)?.text = name;
    }
    if let Some(value) = get("id") {
        let raw = crate::tag::raw(vm, value)?;
        let values = vm.obj(raw)?.elements.clone();
        let uuid = uuid_from_ints(&values)?;
        let value = vm.intern("java/util/UUID", &uuid)?;
        vm.set(profile, "#uuid", value)?;
        if vm.obj(profile)?.text.is_empty() {
            vm.obj_mut(profile)?.text = uuid;
        }
    }
    vm.set(profile, "#raw", tag)?;
    Ok(profile)
}

fn profile_to_nbt(vm: &mut Vm, profile: Value) -> Result<Value> {
    if let Some(raw) = vm.obj(profile)?.get("#raw") {
        return Ok(raw);
    }
    let compound = crate::tag::make(vm, 10, Null)?;
    if let Some(name) = vm.obj(profile)?.get("#name") {
        let name = vm.text(name)?.to_owned();
        component_put_string(vm, compound, "name", &name)?;
    }
    if let Some(uuid) = vm.obj(profile)?.get("#uuid") {
        let bytes = uuid_bytes(vm, uuid)?;
        let values = (0..4)
            .map(|index| {
                I(i32::from_be_bytes(
                    bytes[index * 4..index * 4 + 4].try_into().unwrap(),
                ))
            })
            .collect::<Vec<_>>();
        let array = vm.sequence("[I", &values)?;
        let tag = crate::tag::make(vm, 11, array)?;
        crate::tag::put(vm, compound, "id", tag)?;
    }
    Ok(compound)
}

fn data_source_new(vm: &mut Vm, field: &str, value: &str) -> Result<Option<Value>> {
    let source = compilable_string(vm, value, Null)?;
    Ok(Some(match field {
        "entity" => {
            let object = vm.alloc("net/minecraft/network/chat/contents/data/EntityDataSource")?;
            vm.set(object, "#selector", source)?;
            vm.obj_mut(object)?.text = value.to_owned();
            object
        }
        "block" => {
            let object = vm.alloc("net/minecraft/network/chat/contents/data/BlockDataSource")?;
            vm.set(object, "#coordinates", source)?;
            vm.obj_mut(object)?.text = value.to_owned();
            object
        }
        "storage" => {
            let object = vm.alloc("net/minecraft/network/chat/contents/data/StorageDataSource")?;
            let id = vm.intern("net/minecraft/resources/Identifier", value)?;
            vm.set(object, "#id", id)?;
            vm.obj_mut(object)?.text = value.to_owned();
            object
        }
        _ => return Ok(None),
    }))
}

fn data_source_field(vm: &Vm, value: Value) -> Result<Option<(&'static str, String)>> {
    Ok(match vm.kind(value)? {
        "net/minecraft/network/chat/contents/data/EntityDataSource" => {
            let selector = vm
                .obj(value)?
                .get("#selector")
                .ok_or("entity data source selector")?;
            Some(("entity", compilable_source(vm, selector)?))
        }
        "net/minecraft/network/chat/contents/data/BlockDataSource" => {
            let coordinates = vm
                .obj(value)?
                .get("#coordinates")
                .ok_or("block data source coordinates")?;
            Some(("block", compilable_source(vm, coordinates)?))
        }
        "net/minecraft/network/chat/contents/data/StorageDataSource" => {
            let id = vm.obj(value)?.get("#id").ok_or("storage data source id")?;
            Some(("storage", vm.text(id)?.to_owned()))
        }
        _ => None,
    })
}

fn nbt_component_text(vm: &Vm, tag: Value, depth: u8) -> Result<String> {
    if depth > MAX_DEPTH {
        return Err("component depth".into());
    }
    Ok(match crate::tag::kind(vm, tag)? {
        8 => vm.text(crate::tag::raw(vm, tag)?)?.to_owned(),
        9 => {
            let raw = crate::tag::raw(vm, tag)?;
            let mut out = String::new();
            for child in vm.obj(raw)?.elements.clone() {
                out.push_str(&nbt_component_text(vm, child, depth + 1)?);
            }
            out
        }
        10 => {
            let entries = nbt_compound_entries(vm, tag)?;
            let get = |key: &str| {
                entries
                    .iter()
                    .find(|(name, _)| name == key)
                    .map(|(_, value)| *value)
            };
            let object = get("sprite").is_some() || get("player").is_some();
            let mut out = if object {
                if let Some(fallback) = get("fallback") {
                    nbt_component_text(vm, fallback, depth + 1)?
                } else if let Some(sprite) = get("sprite") {
                    let sprite = nbt_string(vm, sprite)?;
                    let atlas = match get("atlas") {
                        Some(value) => nbt_string(vm, value)?,
                        None => "minecraft:blocks".into(),
                    };
                    if atlas == "minecraft:blocks" {
                        format!("[{}]", identifier_path(&sprite))
                    } else {
                        format!(
                            "[{}@{}]",
                            identifier_path(&sprite),
                            identifier_path(&atlas)
                        )
                    }
                } else if let Some(player) = get("player") {
                    match nbt_compound_get(vm, player, "name")? {
                        Some(name) => format!("[{} head]", nbt_string(vm, name)?),
                        None => "[unknown player head]".into(),
                    }
                } else {
                    String::new()
                }
            } else if let Some(value) = get("text") {
                nbt_component_text(vm, value, depth + 1)?
            } else if let Some(value) = get("translate") {
                nbt_component_text(vm, value, depth + 1)?
            } else if let Some(value) = get("keybind") {
                nbt_component_text(vm, value, depth + 1)?
            } else if let Some(value) = get("score") {
                match nbt_compound_get(vm, value, "name")? {
                    Some(name) => nbt_component_text(vm, name, depth + 1)?,
                    None => String::new(),
                }
            } else if let Some(value) = get("selector") {
                nbt_component_text(vm, value, depth + 1)?
            } else if let Some(value) = get("nbt") {
                nbt_component_text(vm, value, depth + 1)?
            } else {
                String::new()
            };
            if let Some(extra) = get("extra") {
                for child in nbt_list_elements(vm, extra)? {
                    out.push_str(&nbt_component_text(vm, child, depth + 1)?);
                }
            }
            out
        }
        _ => String::new(),
    })
}

fn component_arg_from_nbt(vm: &mut Vm, tag: Value) -> Result<Value> {
    match crate::tag::kind(vm, tag)? {
        8 => vm.string(&nbt_string(vm, tag)?),
        1 => {
            let value = crate::tag::raw(vm, tag)?.int()?;
            let class = if value == 0 || value == 1 {
                "java/lang/Boolean"
            } else {
                "java/lang/Byte"
            };
            let obj = vm.alloc(class)?;
            vm.set(obj, "#value", I(value))?;
            Ok(obj)
        }
        2 => {
            let obj = vm.alloc("java/lang/Short")?;
            vm.set(obj, "#value", I(crate::tag::raw(vm, tag)?.int()?))?;
            Ok(obj)
        }
        3 => {
            let obj = vm.alloc("java/lang/Integer")?;
            vm.set(obj, "#value", I(crate::tag::raw(vm, tag)?.int()?))?;
            Ok(obj)
        }
        4 => {
            let obj = vm.alloc("java/lang/Long")?;
            vm.set(obj, "#value", J(crate::tag::raw(vm, tag)?.long()?))?;
            Ok(obj)
        }
        5 => {
            let obj = vm.alloc("java/lang/Float")?;
            vm.set(obj, "#value", F(crate::tag::raw(vm, tag)?.float()?))?;
            Ok(obj)
        }
        6 => {
            let obj = vm.alloc("java/lang/Double")?;
            vm.set(obj, "#value", D(crate::tag::raw(vm, tag)?.double()?))?;
            Ok(obj)
        }
        10 => {
            let entries = nbt_compound_entries(vm, tag)?;
            if entries.len() == 1 && entries[0].0.is_empty() {
                let inner = entries[0].1;
                let kind = crate::tag::kind(vm, inner)?;
                let (class, value) = match kind {
                    1 => {
                        let value = crate::tag::raw(vm, inner)?.int()?;
                        (
                            if value == 0 || value == 1 {
                                "java/lang/Boolean"
                            } else {
                                "java/lang/Byte"
                            },
                            I(value),
                        )
                    }
                    2 => ("java/lang/Short", I(crate::tag::raw(vm, inner)?.int()?)),
                    3 => ("java/lang/Integer", I(crate::tag::raw(vm, inner)?.int()?)),
                    4 => ("java/lang/Long", J(crate::tag::raw(vm, inner)?.long()?)),
                    5 => ("java/lang/Float", F(crate::tag::raw(vm, inner)?.float()?)),
                    6 => ("java/lang/Double", D(crate::tag::raw(vm, inner)?.double()?)),
                    _ => return Err("invalid translatable argument".into()),
                };
                let obj = vm.alloc(class)?;
                vm.set(obj, "#value", value)?;
                Ok(obj)
            } else {
                component_from_nbt(vm, tag)
            }
        }
        _ => Err("invalid translatable argument".into()),
    }
}

fn component_from_nbt(vm: &mut Vm, tag: Value) -> Result<Value> {
    let text = nbt_component_text(vm, tag, 0)?;
    let component = vm.named("net/minecraft/network/chat/MutableComponent", &text)?;
    vm.set(component, "#raw", tag)?;
    if crate::tag::kind(vm, tag)? != 10 {
        return Ok(component);
    }
    let entries = nbt_compound_entries(vm, tag)?;
    let get = |key: &str| {
        entries
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| *value)
    };
    if let Some(value) = get("sprite") {
        let sprite_id = nbt_string(vm, value)?;
        let atlas_id = match get("atlas") {
            Some(value) => nbt_string(vm, value)?,
            None => "minecraft:blocks".into(),
        };
        let atlas = vm.intern("net/minecraft/resources/Identifier", &atlas_id)?;
        let sprite = vm.intern("net/minecraft/resources/Identifier", &sprite_id)?;
        let info = vm.alloc("net/minecraft/network/chat/contents/objects/AtlasSprite")?;
        vm.set(info, "#atlas", atlas)?;
        vm.set(info, "#sprite", sprite)?;
        vm.obj_mut(info)?.text = sprite_id;
        let kind = vm.string("atlas")?;
        vm.set(component, "#object_kind", kind)?;
        vm.set(component, "#atlas", atlas)?;
        vm.set(component, "#sprite", sprite)?;
    } else if let Some(value) = get("player") {
        let profile = profile_from_nbt(vm, value)?;
        let hat = match get("hat") {
            Some(value) => nbt_bool(vm, value)?,
            None => true,
        };
        let info = vm.alloc("net/minecraft/network/chat/contents/objects/PlayerSprite")?;
        vm.set(info, "#player", profile)?;
        vm.set(info, "#hat", I(hat as i32))?;
        let kind = vm.string("player")?;
        vm.set(component, "#object_kind", kind)?;
        vm.set(component, "#player", profile)?;
        vm.set(component, "#hat", I(hat as i32))?;
    }
    if let Some(value) = get("translate") {
        let key = nbt_string(vm, value)?;
        let value = vm.string(&key)?;
        vm.set(component, "#key", value)?;
    }
    if let Some(value) = get("fallback") {
        let fallback = nbt_string(vm, value)?;
        let value = vm.string(&fallback)?;
        vm.set(component, "#fallback", value)?;
    }
    if let Some(value) = get("with") {
        let mut args = Vec::new();
        for item in nbt_list_elements(vm, value)? {
            args.push(component_arg_from_nbt(vm, item)?);
        }
        let array = vm.sequence("[Ljava/lang/Object;", &args)?;
        vm.set(component, "#args", array)?;
    }
    if let Some(value) = get("keybind") {
        let name = nbt_string(vm, value)?;
        let value = vm.string(&name)?;
        vm.set(component, "#keybind", value)?;
    }
    if let Some(value) = get("score") {
        if let Some(name) = nbt_compound_get(vm, value, "name")? {
            let name = nbt_string(vm, name)?;
            let value = vm.string(&name)?;
            vm.set(component, "#score_name", value)?;
        }
        if let Some(objective) = nbt_compound_get(vm, value, "objective")? {
            let objective = nbt_string(vm, objective)?;
            let value = vm.string(&objective)?;
            vm.set(component, "#score_objective", value)?;
        }
    }
    if let Some(value) = get("selector") {
        let selector = nbt_string(vm, value)?;
        let value = compilable_string(vm, &selector, Null)?;
        vm.set(component, "#selector", value)?;
    }
    if let Some(value) = get("nbt") {
        let path = nbt_string(vm, value)?;
        let value = compilable_string(vm, &path, Null)?;
        vm.set(component, "#nbt_path", value)?;
    }
    if let Some(value) = get("interpret") {
        vm.set(component, "#nbt_interpret", I(nbt_bool(vm, value)? as i32))?;
    }
    if let Some(value) = get("plain") {
        vm.set(component, "#nbt_plain", I(nbt_bool(vm, value)? as i32))?;
    }
    for (key, field) in [
        ("entity", "#nbt_entity"),
        ("block", "#nbt_block"),
        ("storage", "#nbt_storage"),
    ] {
        if let Some(value) = get(key) {
            let text = nbt_string(vm, value)?;
            let value = vm.string(&text)?;
            vm.set(component, field, value)?;
            if let Some(source) = data_source_new(vm, key, &text)? {
                vm.set(component, "#data_source", source)?;
            }
        }
    }
    if let Some(value) = get("separator") {
        let separator = component_from_nbt(vm, value)?;
        vm.set(component, "#separator", separator)?;
    }
    if let Some(value) = get("extra") {
        let mut siblings = Vec::new();
        for item in nbt_list_elements(vm, value)? {
            siblings.push(component_from_nbt(vm, item)?);
        }
        let array = vm.sequence("[Lnet/minecraft/network/chat/Component;", &siblings)?;
        vm.set(component, "#siblings", array)?;
    }
    let content = [
        "text",
        "sprite",
        "atlas",
        "player",
        "hat",
        "object",
        "translate",
        "fallback",
        "with",
        "keybind",
        "score",
        "selector",
        "nbt",
        "interpret",
        "plain",
        "entity",
        "block",
        "storage",
        "separator",
        "extra",
    ];
    let style_entries: Vec<(String, Value)> = entries
        .iter()
        .filter(|(key, _)| !content.contains(&key.as_str()))
        .cloned()
        .collect();
    if !style_entries.is_empty() {
        let style = crate::tag::make(vm, 10, Null)?;
        for (key, value) in style_entries {
            crate::tag::put(vm, style, &key, value)?;
        }
        vm.set(component, "#style", style)?;
    }
    Ok(component)
}

fn component_put_string(vm: &mut Vm, compound: Value, key: &str, value: &str) -> Result<()> {
    let raw = vm.string(value)?;
    let tag = crate::tag::make(vm, 8, raw)?;
    crate::tag::put(vm, compound, key, tag)?;
    Ok(())
}

fn component_put_bool(vm: &mut Vm, compound: Value, key: &str, value: bool) -> Result<()> {
    let tag = crate::tag::make(vm, 1, I(value as i32))?;
    crate::tag::put(vm, compound, key, tag)?;
    Ok(())
}

fn component_arg_to_nbt(vm: &mut Vm, arg: Value) -> Result<Value> {
    let kind = vm.kind(arg).ok();
    if kind == Some("java/lang/String") {
        let text = vm.text(arg)?.to_owned();
        let raw = vm.string(&text)?;
        return crate::tag::make(vm, 8, raw);
    }
    if matches!(
        kind,
        Some("net/minecraft/network/chat/MutableComponent" | "net/minecraft/network/chat/Component")
    ) {
        return component_to_nbt(vm, arg);
    }
    let (tag_kind, raw) = match kind {
        Some("java/lang/Boolean") => {
            let value = vm
                .obj(arg)?
                .get("#value")
                .map(|v| v.boolean().unwrap_or(false))
                .unwrap_or(false);
            (1u8, I(value as i32))
        }
        Some("java/lang/Byte") => (
            1,
            I(vm.obj(arg)?.get("#value").map(|v| v.int().unwrap_or(0)).unwrap_or(0)),
        ),
        Some("java/lang/Short") => (
            2,
            I(vm.obj(arg)?.get("#value").map(|v| v.int().unwrap_or(0)).unwrap_or(0)),
        ),
        Some("java/lang/Integer") => (
            3,
            I(vm.obj(arg)?.get("#value").map(|v| v.int().unwrap_or(0)).unwrap_or(0)),
        ),
        Some("java/lang/Long") => (
            4,
            J(vm.obj(arg)?.get("#value").map(|v| v.long().unwrap_or(0)).unwrap_or(0)),
        ),
        Some("java/lang/Float") => (
            5,
            F(vm.obj(arg)?.get("#value").map(|v| v.float().unwrap_or(0.0)).unwrap_or(0.0)),
        ),
        Some("java/lang/Double") => (
            6,
            D(vm.obj(arg)?.get("#value").map(|v| v.double().unwrap_or(0.0)).unwrap_or(0.0)),
        ),
        _ => match arg {
            I(value) => (3, I(value)),
            J(value) => (4, J(value)),
            F(value) => (5, F(value)),
            D(value) => (6, D(value)),
            _ => return Err("invalid translatable argument".into()),
        },
    };
    let inner = crate::tag::make(vm, tag_kind, raw)?;
    let wrapper = crate::tag::make(vm, 10, Null)?;
    crate::tag::put(vm, wrapper, "", inner)?;
    Ok(wrapper)
}

fn component_to_nbt(vm: &mut Vm, component: Value) -> Result<Value> {
    if let Some(raw) = vm.obj(component)?.get("#raw") {
        return Ok(raw);
    }
    let obj = vm.obj(component)?;
    let text = obj.text.clone();
    let key = obj.get("#key");
    let fallback = obj.get("#fallback");
    let args = obj.get("#args");
    let keybind = obj.get("#keybind");
    let score_name = obj.get("#score_name");
    let score_objective = obj.get("#score_objective");
    let selector = obj.get("#selector");
    let separator = obj.get("#separator");
    let nbt_path = obj.get("#nbt_path");
    let nbt_interpret = obj.get("#nbt_interpret");
    let nbt_plain = obj.get("#nbt_plain");
    let nbt_entity = obj.get("#nbt_entity");
    let nbt_block = obj.get("#nbt_block");
    let nbt_storage = obj.get("#nbt_storage");
    let siblings = obj.get("#siblings");
    let style = obj.get("#style");
    let color = obj.get("#color");
    let bold = obj.get("#bold");
    let object_kind = obj.get("#object_kind");
    let atlas = obj.get("#atlas");
    let sprite = obj.get("#sprite");
    let player = obj.get("#player");
    let hat = obj.get("#hat");
    let data_source = obj.get("#data_source");
    let has_content = key.is_some()
        || keybind.is_some()
        || score_name.is_some()
        || selector.is_some()
        || nbt_path.is_some()
        || object_kind.is_some();
    if !has_content && siblings.is_none() && style.is_none() && color.is_none() && bold.is_none() {
        let raw = vm.string(&text)?;
        return crate::tag::make(vm, 8, raw);
    }
    let compound = crate::tag::make(vm, 10, Null)?;
    if let Some(object_kind) = object_kind {
        let object_kind = vm.text(object_kind)?.to_owned();
        match object_kind.as_str() {
            "atlas" => {
                let sprite = sprite.ok_or("missing atlas sprite")?;
                let sprite = vm.text(sprite)?.to_owned();
                component_put_string(vm, compound, "sprite", &sprite)?;
                let atlas = atlas.ok_or("missing atlas")?;
                let atlas = vm.text(atlas)?.to_owned();
                if atlas != "minecraft:blocks" {
                    component_put_string(vm, compound, "atlas", &atlas)?;
                }
            }
            "player" => {
                let player = player.ok_or("missing player sprite profile")?;
                let tag = profile_to_nbt(vm, player)?;
                crate::tag::put(vm, compound, "player", tag)?;
                let hat = hat.map(|value| value.int().unwrap_or(1) != 0).unwrap_or(true);
                if !hat {
                    component_put_bool(vm, compound, "hat", false)?;
                }
            }
            _ => return Err("unknown object component".into()),
        }
        if let Some(fallback) = fallback {
            let tag = component_to_nbt(vm, fallback)?;
            crate::tag::put(vm, compound, "fallback", tag)?;
        }
    } else if let Some(key) = key {
        let key = vm.text(key)?.to_owned();
        component_put_string(vm, compound, "translate", &key)?;
        if let Some(fallback) = fallback {
            let fallback = vm.text(fallback)?.to_owned();
            component_put_string(vm, compound, "fallback", &fallback)?;
        }
        if let Some(args) = args {
            let mut items = Vec::new();
            for arg in vm.obj(args)?.elements.clone() {
                items.push(component_arg_to_nbt(vm, arg)?);
            }
            if !items.is_empty() {
                let list = vm.sequence("java/util/List", &items)?;
                let tag = crate::tag::make(vm, 9, list)?;
                crate::tag::put(vm, compound, "with", tag)?;
            }
        }
    } else if let Some(keybind) = keybind {
        let keybind = vm.text(keybind)?.to_owned();
        component_put_string(vm, compound, "keybind", &keybind)?;
    } else if score_name.is_some() || score_objective.is_some() {
        let score = crate::tag::make(vm, 10, Null)?;
        if let Some(name) = score_name {
            let name = vm.text(name)?.to_owned();
            component_put_string(vm, score, "name", &name)?;
        }
        if let Some(objective) = score_objective {
            let objective = vm.text(objective)?.to_owned();
            component_put_string(vm, score, "objective", &objective)?;
        }
        crate::tag::put(vm, compound, "score", score)?;
    } else if let Some(selector) = selector {
        let selector = compilable_source(vm, selector)?;
        component_put_string(vm, compound, "selector", &selector)?;
        if let Some(separator) = separator {
            let tag = component_to_nbt(vm, separator)?;
            crate::tag::put(vm, compound, "separator", tag)?;
        }
    } else if let Some(nbt_path) = nbt_path {
        let nbt_path = compilable_source(vm, nbt_path)?;
        component_put_string(vm, compound, "nbt", &nbt_path)?;
        if nbt_interpret.is_some_and(|v| v.int().unwrap_or(0) != 0) {
            component_put_bool(vm, compound, "interpret", true)?;
        }
        if nbt_plain.is_some_and(|v| v.int().unwrap_or(0) != 0) {
            component_put_bool(vm, compound, "plain", true)?;
        }
        if let Some(separator) = separator {
            let tag = component_to_nbt(vm, separator)?;
            crate::tag::put(vm, compound, "separator", tag)?;
        }
        let mut wrote_source = false;
        if let Some(data_source) = data_source {
            if let Some((field, value)) = data_source_field(vm, data_source)? {
                component_put_string(vm, compound, field, &value)?;
                wrote_source = true;
            }
        }
        if !wrote_source {
            for (value, field) in [
                (nbt_entity, "entity"),
                (nbt_block, "block"),
                (nbt_storage, "storage"),
            ] {
                if let Some(value) = value {
                    let value = compilable_source(vm, value)?;
                    component_put_string(vm, compound, field, &value)?;
                }
            }
        }
    } else {
        component_put_string(vm, compound, "text", &text)?;
    }
    if let Some(siblings) = siblings {
        let mut items = Vec::new();
        for sibling in vm.obj(siblings)?.elements.clone() {
            items.push(component_to_nbt(vm, sibling)?);
        }
        let list = vm.sequence("java/util/List", &items)?;
        let tag = crate::tag::make(vm, 9, list)?;
        crate::tag::put(vm, compound, "extra", tag)?;
    }
    if let Some(style) = style {
        for (key, value) in nbt_compound_entries(vm, style)? {
            crate::tag::put(vm, compound, &key, value)?;
        }
    }
    if let Some(color) = color {
        let color = vm.text(color)?.to_owned();
        component_put_string(vm, compound, "color", &color)?;
    }
    if let Some(bold) = bold {
        if bold.int().unwrap_or(0) != 0 {
            component_put_bool(vm, compound, "bold", true)?;
        }
    }
    Ok(compound)
}

fn optional_int(vm: &mut Vm, value: Option<i32>) -> Result<Value> {
    let optional = vm.alloc("java/util/OptionalInt")?;
    if let Some(value) = value {
        vm.set(optional, "#value", I(value))?;
    }
    Ok(optional)
}

fn scalar(
    vm: &mut Vm,
    h: &mut Host,
    name: &str,
    src: &mut &[u8],
    wire: &dyn NativeWire,
) -> Result<Value> {
    if name == "VECTOR3F" {
        let x = f32::from_be_bytes(take(src)?);
        let y = f32::from_be_bytes(take(src)?);
        let z = f32::from_be_bytes(take(src)?);
        let v = vm.alloc("net/minecraft/world/phys/Vec3")?;
        vm.set(v, "x", D(f64::from(x)))?;
        vm.set(v, "y", D(f64::from(y)))?;
        vm.set(v, "z", D(f64::from(z)))?;
        return Ok(v);
    }
    if name == "QUATERNIONF" {
        let x = f32::from_be_bytes(take(src)?);
        let y = f32::from_be_bytes(take(src)?);
        let z = f32::from_be_bytes(take(src)?);
        let w = f32::from_be_bytes(take(src)?);
        let v = vm.alloc("org/joml/Quaternionf")?;
        vm.set(v, "x", F(x))?;
        vm.set(v, "y", F(y))?;
        vm.set(v, "z", F(z))?;
        vm.set(v, "w", F(w))?;
        return Ok(v);
    }
    if matches!(name, "NBT_COMPOUND" | "COMPOUND_TAG" | "TRUSTED_COMPOUND_TAG" | "UNLIMITED_NBT_COMPOUND") {
        let (kind, tag) = nbt_read_root(vm, h, src)?;
        if kind != 10 {
            return Err("expected nbt compound".into());
        }
        return Ok(tag);
    }
    if matches!(name, "NBT_ELEMENT" | "TAG" | "TRUSTED_TAG" | "UNLIMITED_NBT_ELEMENT") {
        let (_, tag) = nbt_read_root(vm, h, src)?;
        return Ok(tag);
    }
    if matches!(name, "OPTIONAL_NBT" | "OPTIONAL_COMPOUND_TAG" | "OPTIONAL_TAG") {
        let optional = vm.alloc("java/util/Optional")?;
        let (kind, tag) = nbt_read_root(vm, h, src)?;
        if kind != 0 {
            if name == "OPTIONAL_COMPOUND_TAG" && kind != 10 {
                return Err("expected nbt compound".into());
            }
            vm.set(optional, "#some", tag)?;
        }
        return Ok(optional);
    }
    if name == "OPTIONAL_INT" || name == "OPTIONAL_VAR_INT" {
        let value = variable(src, 32)?;
        return optional_int(vm, if value == 0 { None } else { Some((value - 1) as i32) });
    }
    if name == "COMPONENT" {
        let (_, tag) = nbt_read_root(vm, h, src)?;
        return component_from_nbt(vm, tag);
    }
    if name == "OPTIONAL_COMPONENT" {
        let optional = vm.alloc("java/util/Optional")?;
        if boolean(src)? {
            let (_, tag) = nbt_read_root(vm, h, src)?;
            let component = component_from_nbt(vm, tag)?;
            vm.set(optional, "#some", component)?;
        }
        return Ok(optional);
    }
    if name == "LONG_ARRAY" {
        let count = variable(src, 32)? as usize;
        if count > 65536 {
            return Err("long array length".into());
        }
        let mut values = Vec::with_capacity(count);
        for _ in 0..count {
            values.push(J(i64::from_be_bytes(take(src)?)));
        }
        return vm.sequence("[J", &values);
    }
    if matches!(name, "ROTATION_BYTE" | "DEGREES" | "BINARY_DEGREES") {
        let packed = i8::from_be_bytes(take(src)?) as f32;
        let value = packed * 360.0 / 256.0;
        let r = vm.alloc("java/lang/Float")?;
        vm.set(r, "#value", F(value))?;
        return Ok(r);
    }
    if matches!(name, "RGB_COLOR" | "CONTAINER_ID" | "SYNC_ID") {
        let value = if name == "RGB_COLOR" {
            let [r, g, b] = take(src)?;
            (0xff00_0000u32 | (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)) as i32
        } else {
            variable(src, 32)? as i32
        };
        let r = vm.alloc("java/lang/Integer")?;
        vm.set(r, "#value", I(value))?;
        return Ok(r);
    }
    if name == "UUID" {
        let msb = u64::from_be_bytes(take(src)?);
        let lsb = u64::from_be_bytes(take(src)?);
        let mut bytes = [0u8; 16];
        bytes[..8].copy_from_slice(&msb.to_be_bytes());
        bytes[8..].copy_from_slice(&lsb.to_be_bytes());
        let text = uuid_text(&bytes);
        let uuid = vm.named("java/util/UUID", &text)?;
        let value = vm.string(&text)?;
        vm.set(uuid, "#value", value)?;
        return Ok(uuid);
    }
    if name == "BIT_SET" {
        let count = variable(src, 32)? as usize;
        if count > 8192 {
            return Err("bit set length".into());
        }
        let bytes = src.split_off(..count).ok_or("truncated bit set")?;
        let mut bits = Vec::new();
        for (index, byte) in bytes.iter().enumerate() {
            for bit in 0..8 {
                if byte & (1 << bit) != 0 {
                    bits.push(I((index * 8 + bit) as i32));
                }
            }
        }
        let set = vm.alloc("java/util/BitSet")?;
        vm.obj_mut(set)?.elements = bits;
        return Ok(set);
    }
    let (boxed, raw) = match name {
        "INT" => ("Integer", I(i32::from_be_bytes(take(src)?))),
        "VAR_INT" => ("Integer", I(variable(src, 32)? as i32)),
        "VAR_LONG" => ("Long", J(variable(src, 64)? as i64)),
        "BOOL" => ("Boolean", I(boolean(src)? as i32)),
        "BYTE" => ("Byte", I(i8::from_be_bytes(take(src)?) as i32)),
        "UNSIGNED_BYTE" => ("Integer", I(u8::from_be_bytes(take(src)?) as i32)),
        "SHORT" => ("Short", I(i16::from_be_bytes(take(src)?) as i32)),
        "UNSIGNED_SHORT" => ("Integer", I(u16::from_be_bytes(take(src)?) as i32)),
        "LONG" => ("Long", J(i64::from_be_bytes(take(src)?))),
        "FLOAT" => ("Float", F(f32::from_be_bytes(take(src)?))),
        "DOUBLE" => ("Double", D(f64::from_be_bytes(take(src)?))),
        "BLOCK_POS" => {
            let p = i64::from_be_bytes(take(src)?);
            let coords = [
                (p >> 38) as i32,
                (p << 52 >> 52) as i32,
                (p << 26 >> 38) as i32,
            ];
            let pos = super::game::position(vm, coords[0], coords[1], coords[2])?;
            if let Some((id, block, data)) = wire.block_snapshot(vm, coords)? {
                super::block::attach(vm, h, pos, &id, &block, data)?;
            }
            return Ok(pos);
        }
        "BYTE_ARRAY" => {
            let count = variable(src, 32)? as usize;
            if count > 65536 {
                return Err("byte array length".into());
            }
            let bytes = src.split_off(..count).ok_or("truncated byte array")?;
            vm.charge(count as u64)?;
            return vm.sequence(
                "[B",
                &bytes.iter().map(|b| I(*b as i8 as i32)).collect::<Vec<_>>(),
            );
        }
        s if s.starts_with("STRING_UTF8") || s == "STRING" || s == "PLAYER_NAME" || s == "IDENTIFIER" => {
            let max = utf_limit(name)?;
            let count = variable(src, 32)? as usize;
            if count > max * 3 {
                return Err("string too long".into());
            }
            let bytes = src.split_off(..count).ok_or("truncated string")?;
            let s = std::str::from_utf8(bytes).map_err(|_| "invalid UTF-8")?;
            if s.encode_utf16().count() > max {
                return Err("string too long".into());
            }
            return if name == "IDENTIFIER" {
                vm.named("net/minecraft/resources/Identifier", s)
            } else {
                vm.string(s)
            };
        }
        _ => return wire.read(vm, h, name, src),
    };
    let r = vm.alloc(&format!("java/lang/{boxed}"))?;
    vm.set(r, "#value", raw)?;
    Ok(r)
}

pub(crate) fn decode(
    vm: &mut Vm,
    host: &mut Host,
    codec: Value,
    source: &[u8],
    wire: &dyn NativeWire,
) -> Result<Value> {
    struct Input<'a> {
        bytes: &'a [u8],
        left: usize,
        wire: &'a dyn NativeWire,
    }
    impl Input<'_> {
        fn read(&mut self, vm: &mut Vm, h: &mut Host, c: Value, depth: u8) -> Result<Value> {
            if depth > MAX_DEPTH || self.left == 0 {
                return Err("codec depth or size".into());
            }
            self.left -= 1;
            vm.charge(2)?;
            let obj = vm.obj(c)?;
            if obj.class != "net/minecraft/network/codec/StreamCodec" || obj.elements.len() > 33 {
                return Err("invalid codec".into());
            }
            let name = obj.text.clone();
            let parts = obj.elements.clone();
            Ok(match (name.as_str(), parts.as_slice()) {
                ("unit", [v]) => *v,
                ("optional", [inner]) => {
                    let v = vm.alloc("java/util/Optional")?;
                    if boolean(&mut self.bytes)? {
                        let some = self.read(vm, h, *inner, depth + 1)?;
                        vm.set(v, "#some", some)?;
                    }
                    v
                }
                ("list", [inner]) => {
                    let count = variable(&mut self.bytes, 32)? as usize;
                    if count > list_limit(vm, c)?.min(self.left) {
                        return Err("list length".into());
                    }
                    let mut list = Vec::with_capacity(count);
                    for _ in 0..count {
                        list.push(self.read(vm, h, *inner, depth + 1)?);
                    }
                    vm.sequence("java/util/ArrayList", &list)?
                }
                ("map", [inner, decode, _]) => {
                    let v = self.read(vm, h, *inner, depth + 1)?;
                    vm.apply(h, *decode, &[v])?
                }
                ("composite", [fields @ .., factory]) if fields.len() % 2 == 0 => {
                    let mut args = Vec::with_capacity(fields.len() / 2);
                    for p in fields.chunks_exact(2) {
                        args.push(self.read(vm, h, p[0], depth + 1)?);
                    }
                    vm.apply(h, *factory, &args)?
                }
                (_, []) => scalar(vm, h, &name, &mut self.bytes, self.wire)?,
                _ => return Err("invalid composite codec".into()),
            })
        }
    }
    if source.len() > MAX_PACKET {
        return Err("oversized packet".into());
    }
    let mut input = Input {
        bytes: source,
        left: MAX_VALUES,
        wire,
    };
    let value = input.read(vm, host, codec, 0)?;
    if !input.bytes.is_empty() {
        return Err("trailing payload bytes".into());
    }
    Ok(value)
}
fn uuid_text(bytes: &[u8; 16]) -> String {
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}
fn uuid_bytes(vm: &Vm, value: Value) -> Result<[u8; 16]> {
    let text = if let Some(inner) = vm.obj(value).ok().and_then(|obj| obj.get("#value")) {
        vm.text(inner)?.to_owned()
    } else {
        vm.text(value)?.to_owned()
    };
    let hex: String = text.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() != 32 {
        return Err("invalid uuid".into());
    }
    let mut bytes = [0u8; 16];
    for index in 0..16 {
        bytes[index] = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16)
            .map_err(|_| "invalid uuid")?;
    }
    Ok(bytes)
}
fn scalar_write(
    vm: &mut Vm,
    name: &str,
    x: Value,
    out: &mut Vec<u8>,
    wire: &dyn NativeWire,
) -> Result<()> {
    if name == "VECTOR3F" {
        let obj = vm.obj(x)?;
        let get = |key: &str| -> Result<f32> {
            Ok(obj.get(key).unwrap_or(D(0.0)).double()? as f32)
        };
        out.extend(get("x")?.to_be_bytes());
        out.extend(get("y")?.to_be_bytes());
        out.extend(get("z")?.to_be_bytes());
        return Ok(());
    }
    if name == "QUATERNIONF" {
        let obj = vm.obj(x)?;
        let get = |key: &str| -> Result<f32> {
            Ok(obj.get(key).unwrap_or(F(0.0)).float()?)
        };
        out.extend(get("x")?.to_be_bytes());
        out.extend(get("y")?.to_be_bytes());
        out.extend(get("z")?.to_be_bytes());
        out.extend(get("w")?.to_be_bytes());
        return Ok(());
    }
    if matches!(name, "NBT_COMPOUND" | "COMPOUND_TAG" | "TRUSTED_COMPOUND_TAG" | "UNLIMITED_NBT_COMPOUND") {
        if crate::tag::kind(vm, x)? != 10 {
            return Err("expected nbt compound".into());
        }
        nbt_write_root(vm, x, out)?;
        return Ok(());
    }
    if matches!(name, "NBT_ELEMENT" | "TAG" | "TRUSTED_TAG" | "UNLIMITED_NBT_ELEMENT") {
        nbt_write_root(vm, x, out)?;
        return Ok(());
    }
    if name == "OPTIONAL_COMPONENT" {
        let some = vm.obj(x)?.get("#some");
        out.push(some.is_some() as u8);
        if let Some(value) = some {
            let tag = component_to_nbt(vm, value)?;
            nbt_write_root(vm, tag, out)?;
        }
        return Ok(());
    }
    if matches!(name, "OPTIONAL_NBT" | "OPTIONAL_COMPOUND_TAG" | "OPTIONAL_TAG") {
        let some = vm.obj(x)?.get("#some");
        match some {
            Some(value) => {
                if name == "OPTIONAL_COMPOUND_TAG" && crate::tag::kind(vm, value)? != 10 {
                    return Err("expected nbt compound".into());
                }
                nbt_write_root(vm, value, out)?;
            }
            None => out.push(0),
        }
        return Ok(());
    }
    if name == "OPTIONAL_INT" || name == "OPTIONAL_VAR_INT" {
        let value = vm.obj(x)?.get("#value");
        match value {
            Some(value) => var(out, value.int()?.wrapping_add(1) as u32 as u64),
            None => var(out, 0),
        }
        return Ok(());
    }
    if name == "COMPONENT" {
        let tag = component_to_nbt(vm, x)?;
        nbt_write_root(vm, tag, out)?;
        return Ok(());
    }
    if name == "LONG_ARRAY" {
        let values = &vm.obj(x)?.elements;
        if values.len() > 65536 {
            return Err("long array length".into());
        }
        var(out, values.len() as u64);
        for value in values {
            out.extend(value.long()?.to_be_bytes());
        }
        return Ok(());
    }
    if matches!(name, "ROTATION_BYTE" | "DEGREES" | "BINARY_DEGREES") {
        let value = vm.obj(x)?.get("#value").unwrap_or(x).float()?;
        let packed = ((value * 256.0 / 360.0).floor() as i32) as u8;
        out.push(packed);
        return Ok(());
    }
    if matches!(name, "RGB_COLOR" | "CONTAINER_ID" | "SYNC_ID") {
        let value = vm.obj(x)?.get("#value").unwrap_or(x).int()?;
        if name == "RGB_COLOR" {
            out.push((value >> 16) as u8);
            out.push((value >> 8) as u8);
            out.push(value as u8);
        } else {
            var(out, value as u32 as u64);
        }
        return Ok(());
    }
    if name == "UUID" {
        let bytes = uuid_bytes(vm, x)?;
        out.extend_from_slice(&bytes);
        return Ok(());
    }
    if name == "BIT_SET" {
        let mut bits: Vec<i32> = vm
            .obj(x)?
            .elements
            .iter()
            .filter_map(|value| value.int().ok())
            .filter(|bit| *bit >= 0)
            .collect();
        bits.sort_unstable();
        bits.dedup();
        let bytes = bits.last().map_or(0, |bit| (*bit as usize) / 8 + 1);
        if bytes > 8192 {
            return Err("bit set length".into());
        }
        var(out, bytes as u64);
        let mut packed = vec![0u8; bytes];
        for bit in bits {
            packed[bit as usize / 8] |= 1 << (bit % 8);
        }
        out.extend_from_slice(&packed);
        return Ok(());
    }
    let v = if matches!(x, Ref(_)) {
        vm.obj(x)?.get("#value").unwrap_or(x)
    } else {
        x
    };
    match name {
        "INT" => out.extend(v.int()?.to_be_bytes()),
        "VAR_INT" => var(out, v.int()? as u32 as u64),
        "VAR_LONG" => var(out, v.long()? as u64),
        "BOOL" => out.push(v.boolean()? as u8),
        "BYTE" | "UNSIGNED_BYTE" => out.push(v.int()? as u8),
        "SHORT" | "UNSIGNED_SHORT" => out.extend((v.int()? as i16).to_be_bytes()),
        "LONG" => out.extend(v.long()?.to_be_bytes()),
        "FLOAT" => out.extend(v.float()?.to_be_bytes()),
        "DOUBLE" => out.extend(v.double()?.to_be_bytes()),
        "BLOCK_POS" => {
            let get = |f| -> Result<i64> { Ok(vm.obj(v)?.get(f).ok_or("position")?.int()? as i64) };
            let packed = ((get("x")? & 0x3ff_ffff) << 38)
                | ((get("z")? & 0x3ff_ffff) << 12)
                | (get("y")? & 4095);
            out.extend(packed.to_be_bytes());
        }
        "BYTE_ARRAY" => {
            let bytes = &vm.obj(v)?.elements;
            if bytes.len() > MAX_OUT {
                return Err("byte array size".into());
            }
            var(out, bytes.len() as u64);
            for b in bytes {
                out.push(b.int()? as u8);
            }
        }
        s if s.starts_with("STRING_UTF8") || s == "STRING" || s == "PLAYER_NAME" || s == "IDENTIFIER" => {
            let text = vm.text(v)?;
            if text.len() > MAX_OUT || text.encode_utf16().count() > utf_limit(s)? {
                return Err("string size".into());
            }
            var(out, text.len() as u64);
            out.extend(text.as_bytes());
        }
        _ => wire.write(vm, name, x, out)?,
    }
    Ok(())
}
pub(crate) fn encode(
    vm: &mut Vm,
    h: &mut Host,
    c: Value,
    v: Value,
    wire: &dyn NativeWire,
) -> Result<Vec<u8>> {
    struct Output<'a> {
        bytes: Vec<u8>,
        left: usize,
        wire: &'a dyn NativeWire,
    }
    impl Output<'_> {
        fn write(
            &mut self,
            vm: &mut Vm,
            h: &mut Host,
            c: Value,
            v: Value,
            depth: u8,
        ) -> Result<()> {
            if depth > MAX_DEPTH || self.left == 0 {
                return Err("codec depth or size".into());
            }
            self.left -= 1;
            vm.charge(2)?;
            let obj = vm.obj(c)?;
            if obj.class != "net/minecraft/network/codec/StreamCodec" || obj.elements.len() > 33 {
                return Err("invalid codec".into());
            }
            let name = obj.text.clone();
            let parts = obj.elements.clone();
            match (name.as_str(), parts.as_slice()) {
                ("unit", [_]) => {}
                ("optional", [inner]) => {
                    let some = vm.obj(v)?.get("#some");
                    self.bytes.push(some.is_some() as u8);
                    if let Some(x) = some {
                        self.write(vm, h, *inner, x, depth + 1)?;
                    }
                }
                ("list", [inner]) => {
                    let list = &vm.obj(v)?.elements;
                    if list.len() > list_limit(vm, c)?.min(self.left) {
                        return Err("list length".into());
                    }
                    var(&mut self.bytes, list.len() as u64);
                    for x in list.clone() {
                        self.write(vm, h, *inner, x, depth + 1)?;
                    }
                }
                ("map", [inner, _, encode]) => {
                    let x = vm.apply(h, *encode, &[v])?;
                    self.write(vm, h, *inner, x, depth + 1)?;
                }
                ("composite", [fields @ .., _]) if fields.len() % 2 == 0 => {
                    for p in fields.chunks_exact(2) {
                        let x = vm.apply(h, p[1], &[v])?;
                        self.write(vm, h, p[0], x, depth + 1)?;
                    }
                }
                (_, []) => scalar_write(vm, &name, v, &mut self.bytes, self.wire)?,
                _ => return Err("invalid composite codec".into()),
            }
            if self.bytes.len() > MAX_OUT {
                return Err("payload limit".into());
            }
            Ok(())
        }
    }
    let mut output = Output {
        bytes: Vec::new(),
        left: MAX_VALUES,
        wire,
    };
    output.write(vm, h, c, v, 0)?;
    Ok(output.bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    const STREAM: &str = "net/minecraft/network/codec/StreamCodec";

    #[test]
    fn scalar_boundaries_round_trip_and_reject_truncation() {
        let mut vm = Vm::new(Default::default(), Default::default());
        let mut h = Host::default();
        for (kind, bytes) in [
            ("VAR_INT", vec![255, 255, 255, 255, 15]),
            (
                "VAR_LONG",
                vec![255, 255, 255, 255, 255, 255, 255, 255, 255, 1],
            ),
            ("UNSIGNED_SHORT", vec![255, 255]),
            ("BOOL", vec![1]),
            ("BYTE_ARRAY", vec![3, 127, 128, 255]),
            ("BLOCK_POS", vec![255, 255, 255, 255, 255, 255, 255, 255]),
            ("STRING_UTF8/2", vec![4, 240, 159, 154, 178]),
            (
                "UUID",
                vec![
                    0x12, 0x3e, 0x45, 0x67, 0xe8, 0x9b, 0x12, 0xd3, 0xa4, 0x56, 0x42, 0x66, 0x14,
                    0x17, 0x40, 0x00,
                ],
            ),
            (
                "BIT_SET",
                vec![9, 9, 0, 0, 0, 0, 0, 0, 0, 1],
            ),
        ] {
            let codec = vm.intern(STREAM, kind).unwrap();
            let v = decode(&mut vm, &mut h, codec, &bytes, &()).unwrap();
            assert_eq!(encode(&mut vm, &mut h, codec, v, &()).unwrap(), bytes);
            for i in 0..bytes.len() {
                assert!(
                    decode(&mut vm, &mut h, codec, &bytes[..i], &()).is_err(),
                    "{kind} length {i}"
                );
            }
            let mut trailing = bytes;
            trailing.push(0);
            assert!(decode(&mut vm, &mut h, codec, &trailing, &()).is_err());
        }
    }
    #[test]
    fn reject_invalid_lengths_overflow_and_oversized_nested_values() {
        let mut vm = Vm::new(Default::default(), Default::default());
        let mut h = Host::default();
        for (kind, bytes) in [
            ("BOOL", vec![2]),
            ("VAR_INT", vec![255, 255, 255, 255, 16]),
            (
                "VAR_LONG",
                vec![255, 255, 255, 255, 255, 255, 255, 255, 255, 2],
            ),
            ("STRING_UTF8/1", vec![2, b'a', b'b']),
            ("STRING_UTF8/2", vec![1, 255]),
            ("BYTE_ARRAY", vec![129, 128, 4]),
            ("BIT_SET", vec![129, 8]),
            ("BIT_SET", vec![0x81, 0x40]),
        ] {
            let codec = vm.intern(STREAM, kind).unwrap();
            assert!(decode(&mut vm, &mut h, codec, &bytes, &()).is_err());
        }
        let item = vm.intern(STREAM, "BOOL").unwrap();
        let list = vm.sequence(STREAM, &[item]).unwrap();
        vm.obj_mut(list).unwrap().text = "list".into();
        vm.set(list, "#max", I(2)).unwrap();
        assert!(decode(&mut vm, &mut h, list, &[3, 1, 1, 1], &()).is_err());
        let values = decode(&mut vm, &mut h, list, &[2, 1, 0], &()).unwrap();
        assert_eq!(
            encode(&mut vm, &mut h, list, values, &()).unwrap(),
            [2, 1, 0]
        );
        vm.obj_mut(list).unwrap().elements[0] = list;
        assert!(decode(&mut vm, &mut h, list, &[1; 32], &()).is_err());
        assert!(Codec::read(&vm, list).is_err());
    }

    #[test]
    fn extended_scalars_round_trip() {
        let mut vm = Vm::new(Default::default(), Default::default());
        let mut h = Host::default();
        let vec = vm.alloc("net/minecraft/world/phys/Vec3").unwrap();
        vm.set(vec, "x", D(1.5)).unwrap();
        vm.set(vec, "y", D(2.5)).unwrap();
        vm.set(vec, "z", D(3.5)).unwrap();
        let codec = vm.intern(STREAM, "VECTOR3F").unwrap();
        let bytes = encode(&mut vm, &mut h, codec, vec, &()).unwrap();
        assert_eq!(bytes.len(), 12);
        let decoded = decode(&mut vm, &mut h, codec, &bytes, &()).unwrap();
        assert_eq!(vm.obj(decoded).unwrap().get("x"), Some(D(1.5)));
        assert_eq!(vm.obj(decoded).unwrap().get("y"), Some(D(2.5)));
        assert_eq!(vm.obj(decoded).unwrap().get("z"), Some(D(3.5)));

        let quat = vm.alloc("org/joml/Quaternionf").unwrap();
        vm.set(quat, "x", F(0.5)).unwrap();
        vm.set(quat, "y", F(0.25)).unwrap();
        vm.set(quat, "z", F(0.125)).unwrap();
        vm.set(quat, "w", F(1.0)).unwrap();
        let codec = vm.intern(STREAM, "QUATERNIONF").unwrap();
        let bytes = encode(&mut vm, &mut h, codec, quat, &()).unwrap();
        assert_eq!(bytes.len(), 16);
        let decoded = decode(&mut vm, &mut h, codec, &bytes, &()).unwrap();
        assert_eq!(vm.obj(decoded).unwrap().get("w"), Some(F(1.0)));

        let text = vm.string("hello").unwrap();
        for kind in ["STRING", "PLAYER_NAME"] {
            let codec = vm.intern(STREAM, kind).unwrap();
            let bytes = encode(&mut vm, &mut h, codec, text, &()).unwrap();
            assert_eq!(bytes, [5, b'h', b'e', b'l', b'l', b'o']);
            let decoded = decode(&mut vm, &mut h, codec, &bytes, &()).unwrap();
            assert_eq!(vm.text(decoded).unwrap(), "hello");
        }

        let opt = vm.alloc("java/util/OptionalInt").unwrap();
        vm.set(opt, "#value", I(7)).unwrap();
        let codec = vm.intern(STREAM, "OPTIONAL_INT").unwrap();
        let bytes = encode(&mut vm, &mut h, codec, opt, &()).unwrap();
        assert_eq!(bytes, [8]);
        let decoded = decode(&mut vm, &mut h, codec, &bytes, &()).unwrap();
        assert_eq!(vm.obj(decoded).unwrap().get("#value"), Some(I(7)));
        let empty = vm.alloc("java/util/OptionalInt").unwrap();
        let bytes = encode(&mut vm, &mut h, codec, empty, &()).unwrap();
        assert_eq!(bytes, [0]);
        let decoded = decode(&mut vm, &mut h, codec, &bytes, &()).unwrap();
        assert!(vm.obj(decoded).unwrap().get("#value").is_none());

        let array = vm.sequence("[J", &[J(1), J(-2)]).unwrap();
        let codec = vm.intern(STREAM, "LONG_ARRAY").unwrap();
        let bytes = encode(&mut vm, &mut h, codec, array, &()).unwrap();
        assert_eq!(bytes.len(), 1 + 16);
        assert_eq!(bytes[0], 2);
        let decoded = decode(&mut vm, &mut h, codec, &bytes, &()).unwrap();
        assert_eq!(vm.obj(decoded).unwrap().elements, vec![J(1), J(-2)]);

        let rotation = vm.alloc("java/lang/Float").unwrap();
        vm.set(rotation, "#value", F(90.0)).unwrap();
        let codec = vm.intern(STREAM, "ROTATION_BYTE").unwrap();
        let bytes = encode(&mut vm, &mut h, codec, rotation, &()).unwrap();
        assert_eq!(bytes, [64]);
        let decoded = decode(&mut vm, &mut h, codec, &bytes, &()).unwrap();
        assert_eq!(vm.obj(decoded).unwrap().get("#value"), Some(F(90.0)));

        let color = vm.alloc("java/lang/Integer").unwrap();
        vm.set(color, "#value", I(0x112233)).unwrap();
        let codec = vm.intern(STREAM, "RGB_COLOR").unwrap();
        let bytes = encode(&mut vm, &mut h, codec, color, &()).unwrap();
        assert_eq!(bytes, [0x11, 0x22, 0x33]);
        let decoded = decode(&mut vm, &mut h, codec, &bytes, &()).unwrap();
        assert_eq!(
            vm.obj(decoded).unwrap().get("#value"),
            Some(I(0xff11_2233u32 as i32))
        );
    }

    fn check_vector(vm: &mut Vm, h: &mut Host, kind: &str, value: Value, expected: &[u8]) {
        let codec = vm.intern(STREAM, kind).unwrap();
        let bytes = encode(vm, h, codec, value, &()).unwrap();
        assert_eq!(bytes, expected, "{kind} encode");
        let decoded = decode(vm, h, codec, expected, &()).unwrap();
        let again = encode(vm, h, codec, decoded, &()).unwrap();
        assert_eq!(again, expected, "{kind} decode");
    }

    #[test]
    fn wire_matches_minecraft_protocol_vectors() {
        let mut vm = Vm::new(Default::default(), Default::default());
        let mut h = Host::default();
        let boxed = |vm: &mut Vm, class: &str, value: Value| {
            let x = vm.alloc(class).unwrap();
            vm.set(x, "#value", value).unwrap();
            x
        };

        for (value, expected) in [
            (0, vec![0]),
            (1, vec![1]),
            (127, vec![127]),
            (128, vec![0x80, 0x01]),
            (255, vec![0xff, 0x01]),
            (25565, vec![0xdd, 0xc7, 0x01]),
            (-1, vec![0xff, 0xff, 0xff, 0xff, 0x0f]),
            (-2147483648, vec![0x80, 0x80, 0x80, 0x80, 0x08]),
        ] {
            let v = boxed(&mut vm, "java/lang/Integer", I(value));
            check_vector(&mut vm, &mut h, "VAR_INT", v, &expected);
        }
        for (value, expected) in [
            (0i64, vec![0]),
            (127, vec![127]),
            (128, vec![0x80, 0x01]),
            (9223372036854775807, vec![0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f]),
            (-1, vec![0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01]),
            (-9223372036854775808, vec![0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x01]),
        ] {
            let v = boxed(&mut vm, "java/lang/Long", J(value));
            check_vector(&mut vm, &mut h, "VAR_LONG", v, &expected);
        }
        let v = boxed(&mut vm, "java/lang/Boolean", I(1));
        check_vector(&mut vm, &mut h, "BOOL", v, &[1]);
        let v = boxed(&mut vm, "java/lang/Boolean", I(0));
        check_vector(&mut vm, &mut h, "BOOL", v, &[0]);
        let v = boxed(&mut vm, "java/lang/Byte", I(-1));
        check_vector(&mut vm, &mut h, "BYTE", v, &[0xff]);
        let v = boxed(&mut vm, "java/lang/Integer", I(255));
        check_vector(&mut vm, &mut h, "UNSIGNED_BYTE", v, &[0xff]);
        let v = boxed(&mut vm, "java/lang/Short", I(-2));
        check_vector(&mut vm, &mut h, "SHORT", v, &[0xff, 0xfe]);
        let v = boxed(&mut vm, "java/lang/Integer", I(65535));
        check_vector(&mut vm, &mut h, "UNSIGNED_SHORT", v, &[0xff, 0xff]);
        let v = boxed(&mut vm, "java/lang/Integer", I(0x01020304));
        check_vector(&mut vm, &mut h, "INT", v, &[1, 2, 3, 4]);
        let v = boxed(&mut vm, "java/lang/Long", J(0x0102030405060708));
        check_vector(&mut vm, &mut h, "LONG", v, &[1, 2, 3, 4, 5, 6, 7, 8]);
        let v = boxed(&mut vm, "java/lang/Float", F(1.0));
        check_vector(&mut vm, &mut h, "FLOAT", v, &[0x3f, 0x80, 0, 0]);
        let v = boxed(&mut vm, "java/lang/Double", D(1.0));
        check_vector(&mut vm, &mut h, "DOUBLE", v, &[0x3f, 0xf0, 0, 0, 0, 0, 0, 0]);

        let hello = vm.string("hello").unwrap();
        check_vector(&mut vm, &mut h, "STRING", hello, &[5, b'h', b'e', b'l', b'l', b'o']);
        let unicode = vm.string("你好").unwrap();
        check_vector(&mut vm, &mut h, "STRING", unicode, &[6, 0xe4, 0xbd, 0xa0, 0xe5, 0xa5, 0xbd]);
        let identifier = vm.named("net/minecraft/resources/Identifier", "minecraft:stone").unwrap();
        let mut id_bytes = vec![15];
        id_bytes.extend_from_slice(b"minecraft:stone");
        check_vector(&mut vm, &mut h, "IDENTIFIER", identifier, &id_bytes);

        let pos = crate::game::position(&mut vm, 1, 2, 3).unwrap();
        check_vector(&mut vm, &mut h, "BLOCK_POS", pos, &[0, 0, 0, 0x40, 0, 0, 0x30, 0x02]);
        let uuid = vm.named("java/util/UUID", "123e4567-e89b-12d3-a456-426614174000").unwrap();
        check_vector(
            &mut vm,
            &mut h,
            "UUID",
            uuid,
            &[0x12, 0x3e, 0x45, 0x67, 0xe8, 0x9b, 0x12, 0xd3, 0xa4, 0x56, 0x42, 0x66, 0x14, 0x17, 0x40, 0x00],
        );
        let bits = vm.alloc("java/util/BitSet").unwrap();
        vm.obj_mut(bits).unwrap().elements = vec![I(0), I(3), I(64)];
        check_vector(
            &mut vm,
            &mut h,
            "BIT_SET",
            bits,
            &[9, 9, 0, 0, 0, 0, 0, 0, 0, 1],
        );
        let optional_int = vm.alloc("java/util/OptionalInt").unwrap();
        vm.set(optional_int, "#value", I(7)).unwrap();
        check_vector(&mut vm, &mut h, "OPTIONAL_INT", optional_int, &[8]);
        let empty_int = vm.alloc("java/util/OptionalInt").unwrap();
        check_vector(&mut vm, &mut h, "OPTIONAL_INT", empty_int, &[0]);
        let rotation = boxed(&mut vm, "java/lang/Float", F(90.0));
        check_vector(&mut vm, &mut h, "ROTATION_BYTE", rotation, &[64]);
        let color = boxed(&mut vm, "java/lang/Integer", I(0x112233));
        check_vector(&mut vm, &mut h, "RGB_COLOR", color, &[0x11, 0x22, 0x33]);
        let long_array = vm.sequence("[J", &[J(1), J(-2)]).unwrap();
        let mut long_bytes = vec![2];
        long_bytes.extend_from_slice(&1i64.to_be_bytes());
        long_bytes.extend_from_slice(&(-2i64).to_be_bytes());
        check_vector(&mut vm, &mut h, "LONG_ARRAY", long_array, &long_bytes);

        let compound = crate::tag::make(&mut vm, 10, Null).unwrap();
        let text = vm.string("hello").unwrap();
        let tag = crate::tag::make(&mut vm, 8, text).unwrap();
        crate::tag::put(&mut vm, compound, "text", tag).unwrap();
        let compound_bytes = vec![10, 8, 0, 4, b't', b'e', b'x', b't', 0, 5, b'h', b'e', b'l', b'l', b'o', 0];
        check_vector(&mut vm, &mut h, "NBT_COMPOUND", compound, &compound_bytes);
        let element_text = vm.string("hello").unwrap();
        let element = crate::tag::make(&mut vm, 8, element_text).unwrap();
        check_vector(&mut vm, &mut h, "NBT_ELEMENT", element, &[8, 0, 5, b'h', b'e', b'l', b'l', b'o']);
        let optional = vm.alloc("java/util/Optional").unwrap();
        vm.set(optional, "#some", compound).unwrap();
        check_vector(&mut vm, &mut h, "OPTIONAL_NBT", optional, &compound_bytes);
        let component = vm.named("net/minecraft/network/chat/MutableComponent", "hi").unwrap();
        check_vector(&mut vm, &mut h, "COMPONENT", component, &[8, 0, 2, b'h', b'i']);
        let optional_component = vm.alloc("java/util/Optional").unwrap();
        vm.set(optional_component, "#some", component).unwrap();
        check_vector(&mut vm, &mut h, "OPTIONAL_COMPONENT", optional_component, &[1, 8, 0, 2, b'h', b'i']);

        let inner = vm.intern(STREAM, "VAR_INT").unwrap();
        let list = vm.sequence(STREAM, &[inner]).unwrap();
        vm.obj_mut(list).unwrap().text = "list".into();
        vm.set(list, "#max", I(16)).unwrap();
        let values = vm.sequence("java/util/ArrayList", &[I(1), I(2), I(3)]).unwrap();
        let bytes = encode(&mut vm, &mut h, list, values, &()).unwrap();
        assert_eq!(bytes, [3, 1, 2, 3]);
        let decoded = decode(&mut vm, &mut h, list, &bytes, &()).unwrap();
        assert_eq!(vm.obj(decoded).unwrap().elements.len(), 3);

        let bool_codec = vm.intern(STREAM, "BOOL").unwrap();
        let optional_codec = vm.sequence(STREAM, &[bool_codec]).unwrap();
        vm.obj_mut(optional_codec).unwrap().text = "optional".into();
        let some = vm.alloc("java/util/Optional").unwrap();
        vm.set(some, "#some", I(1)).unwrap();
        let bytes = encode(&mut vm, &mut h, optional_codec, some, &()).unwrap();
        assert_eq!(bytes, [1, 1]);
        let none = vm.alloc("java/util/Optional").unwrap();
        let bytes = encode(&mut vm, &mut h, optional_codec, none, &()).unwrap();
        assert_eq!(bytes, [0]);
    }

    #[test]
    fn nbt_and_component_codecs_round_trip() {
        let mut vm = Vm::new(Default::default(), Default::default());
        let mut h = Host::default();
        let compound = crate::tag::make(&mut vm, 10, Null).unwrap();
        let text = vm.string("hello").unwrap();
        let tag = crate::tag::make(&mut vm, 8, text).unwrap();
        crate::tag::put(&mut vm, compound, "text", tag).unwrap();
        let codec = vm.intern(STREAM, "NBT_COMPOUND").unwrap();
        let bytes = encode(&mut vm, &mut h, codec, compound, &()).unwrap();
        assert_eq!(bytes[0], 10);
        assert_eq!(&bytes[1..3], &[8, 0]);
        let decoded = decode(&mut vm, &mut h, codec, &bytes, &()).unwrap();
        assert_eq!(crate::tag::kind(&vm, decoded).unwrap(), 10);
        let entries = crate::tag::entries(&vm, decoded)
            .unwrap()
            .map(|(key, value)| (key.to_owned(), value))
            .collect::<Vec<_>>();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0, "text");
        assert_eq!(crate::tag::kind(&vm, entries[0].1).unwrap(), 8);

        let element_codec = vm.intern(STREAM, "NBT_ELEMENT").unwrap();
        let element_bytes = encode(&mut vm, &mut h, element_codec, tag, &()).unwrap();
        assert_eq!(element_bytes[0], 8);
        let element = decode(&mut vm, &mut h, element_codec, &element_bytes, &()).unwrap();
        assert_eq!(vm.text(crate::tag::raw(&vm, element).unwrap()).unwrap(), "hello");

        let optional = vm.alloc("java/util/Optional").unwrap();
        vm.set(optional, "#some", compound).unwrap();
        let optional_codec = vm.intern(STREAM, "OPTIONAL_NBT").unwrap();
        let optional_bytes = encode(&mut vm, &mut h, optional_codec, optional, &()).unwrap();
        assert_eq!(optional_bytes[0], 10);
        let decoded = decode(&mut vm, &mut h, optional_codec, &optional_bytes, &()).unwrap();
        assert!(vm.obj(decoded).unwrap().get("#some").is_some());
        let empty_optional = vm.alloc("java/util/Optional").unwrap();
        assert_eq!(
            encode(&mut vm, &mut h, optional_codec, empty_optional, &()).unwrap(),
            [0]
        );

        let component = vm
            .named("net/minecraft/network/chat/MutableComponent", "hi")
            .unwrap();
        let component_codec = vm.intern(STREAM, "COMPONENT").unwrap();
        let component_bytes = encode(&mut vm, &mut h, component_codec, component, &()).unwrap();
        assert_eq!(component_bytes[0], 8);
        let decoded = decode(&mut vm, &mut h, component_codec, &component_bytes, &()).unwrap();
        assert_eq!(vm.text(decoded).unwrap(), "hi");

        let optional_component = vm.alloc("java/util/Optional").unwrap();
        vm.set(optional_component, "#some", component).unwrap();
        let optional_component_codec = vm.intern(STREAM, "OPTIONAL_COMPONENT").unwrap();
        let optional_component_bytes = encode(
            &mut vm,
            &mut h,
            optional_component_codec,
            optional_component,
            &(),
        )
        .unwrap();
        assert_eq!(optional_component_bytes[0], 1);
        assert_eq!(optional_component_bytes[1], 8);
        let decoded = decode(
            &mut vm,
            &mut h,
            optional_component_codec,
            &optional_component_bytes,
            &(),
        )
        .unwrap();
        let some = vm.obj(decoded).unwrap().get("#some").unwrap();
        assert_eq!(vm.text(some).unwrap(), "hi");

        let serialization = h
            .get_static(
                &mut vm,
                &Method::new(
                    "net/minecraft/network/chat/ComponentSerialization",
                    "STREAM_CODEC",
                    "Lnet/minecraft/network/codec/StreamCodec;",
                ),
            )
            .unwrap()
            .unwrap();
        assert_eq!(vm.obj(serialization).unwrap().text, "COMPONENT");
    }

    fn hex_bytes(text: &str) -> Vec<u8> {
        assert!(text.len() % 2 == 0, "odd hex length: {text}");
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    fn boxed(vm: &mut Vm, class: &str, value: Value) -> Value {
        let x = vm.alloc(class).unwrap();
        vm.set(x, "#value", value).unwrap();
        x
    }

    fn real_single_compound(vm: &mut Vm) -> Value {
        let compound = crate::tag::make(vm, 10, Null).unwrap();
        let text = vm.string("hello").unwrap();
        let tag = crate::tag::make(vm, 8, text).unwrap();
        crate::tag::put(vm, compound, "text", tag).unwrap();
        compound
    }

    fn real_complex_compound(vm: &mut Vm) -> Value {
        let compound = crate::tag::make(vm, 10, Null).unwrap();
        let put = |vm: &mut Vm, key: &str, kind: u8, raw: Value| {
            let tag = crate::tag::make(vm, kind, raw).unwrap();
            crate::tag::put(vm, compound, key, tag).unwrap();
        };
        let text = vm.string("hello").unwrap();
        put(vm, "text", 8, text);
        put(vm, "count", 3, I(42));
        put(vm, "big", 4, J(1234567890123));
        put(vm, "flag", 1, I(1));
        put(vm, "small", 2, I(-2));
        put(vm, "ratio", 5, F(1.5));
        put(vm, "precise", 6, D(2.25));
        let bytes = vm.sequence("[B", &[I(1), I(2), I(-1)]).unwrap();
        put(vm, "bytes", 7, bytes);
        let ints = vm.sequence("[I", &[I(1), I(-2), I(3)]).unwrap();
        put(vm, "ints", 11, ints);
        let longs = vm.sequence("[J", &[J(1), J(-2)]).unwrap();
        put(vm, "longs", 12, longs);
        let a_text = vm.string("a").unwrap();
        let a = crate::tag::make(vm, 8, a_text).unwrap();
        let b_text = vm.string("b").unwrap();
        let b = crate::tag::make(vm, 8, b_text).unwrap();
        let list = vm.sequence("java/util/List", &[a, b]).unwrap();
        put(vm, "list", 9, list);
        let nested = crate::tag::make(vm, 10, Null).unwrap();
        let value_text = vm.string("v").unwrap();
        let value = crate::tag::make(vm, 8, value_text).unwrap();
        crate::tag::put(vm, nested, "k", value).unwrap();
        crate::tag::put(vm, compound, "nested", nested).unwrap();
        compound
    }

    fn component_value(vm: &mut Vm, text: &str) -> Value {
        vm.named("net/minecraft/network/chat/MutableComponent", text)
            .unwrap()
    }

    fn string_value(vm: &mut Vm, text: &str) -> Value {
        vm.string(text).unwrap()
    }

    fn set_string(vm: &mut Vm, obj: Value, key: &str, text: &str) {
        let value = vm.string(text).unwrap();
        vm.set(obj, key, value).unwrap();
    }

    fn set_component(vm: &mut Vm, obj: Value, key: &str, text: &str) {
        let value = component_value(vm, text);
        vm.set(obj, key, value).unwrap();
    }

    fn real_value(vm: &mut Vm, kind: &str, label: &str) -> Value {
        let parse_i32 = || label.parse::<i32>().unwrap();
        let parse_i64 = || label.parse::<i64>().unwrap();
        let parse_f32 = || label.parse::<f32>().unwrap();
        let parse_f64 = || label.parse::<f64>().unwrap();
        match kind {
            "BOOL" => boxed(vm, "java/lang/Boolean", I((label == "true") as i32)),
            "BYTE" => boxed(vm, "java/lang/Byte", I(parse_i32())),
            "SHORT" => boxed(vm, "java/lang/Short", I(parse_i32())),
            "UNSIGNED_SHORT" => boxed(vm, "java/lang/Integer", I(parse_i32())),
            "INT" | "VAR_INT" | "CONTAINER_ID" => boxed(vm, "java/lang/Integer", I(parse_i32())),
            "LONG" | "VAR_LONG" => boxed(vm, "java/lang/Long", J(parse_i64())),
            "FLOAT" | "ROTATION_BYTE" => boxed(vm, "java/lang/Float", F(parse_f32())),
            "DOUBLE" => boxed(vm, "java/lang/Double", D(parse_f64())),
            "RGB_COLOR" => boxed(vm, "java/lang/Integer", I(parse_i32())),
            "OPTIONAL_VAR_INT" => {
                let optional = vm.alloc("java/util/OptionalInt").unwrap();
                if label != "empty" {
                    vm.set(optional, "#value", I(parse_i32())).unwrap();
                }
                optional
            }
            "BYTE_ARRAY" => {
                let bytes = if label == "empty" {
                    Vec::new()
                } else {
                    hex_bytes(label)
                };
                let values = bytes
                    .iter()
                    .map(|b| I(*b as i8 as i32))
                    .collect::<Vec<_>>();
                vm.sequence("[B", &values).unwrap()
            }
            "LONG_ARRAY" => {
                let values = match label {
                    "empty" => Vec::new(),
                    "1,-2" => vec![J(1), J(-2)],
                    "min,max" => vec![J(i64::MIN), J(i64::MAX)],
                    _ => panic!("unknown LONG_ARRAY label {label}"),
                };
                vm.sequence("[J", &values).unwrap()
            }
            "BIT_SET" => {
                let bits = match label {
                    "empty" => Vec::new(),
                    "0,3,64" => vec![0, 3, 64],
                    "1,63,64,127" => vec![1, 63, 64, 127],
                    _ => panic!("unknown BIT_SET label {label}"),
                };
                let set = vm.alloc("java/util/BitSet").unwrap();
                vm.obj_mut(set).unwrap().elements = bits.into_iter().map(I).collect();
                set
            }
            "STRING_UTF8" | "STRING_UTF8/2" | "PLAYER_NAME" => {
                let text = if label == "empty" { "" } else { label };
                vm.string(text).unwrap()
            }
            "IDENTIFIER" => vm.named("net/minecraft/resources/Identifier", label).unwrap(),
            "BLOCK_POS" => {
                let coords = label
                    .split(',')
                    .map(|part| part.parse::<i32>().unwrap())
                    .collect::<Vec<_>>();
                crate::game::position(vm, coords[0], coords[1], coords[2]).unwrap()
            }
            "UUID" => vm.named("java/util/UUID", label).unwrap(),
            "VECTOR3F" => {
                let coords = label
                    .split(',')
                    .map(|part| part.parse::<f32>().unwrap())
                    .collect::<Vec<_>>();
                let v = vm.alloc("net/minecraft/world/phys/Vec3").unwrap();
                for (key, value) in ["x", "y", "z"].into_iter().zip(coords) {
                    vm.set(v, key, D(f64::from(value))).unwrap();
                }
                v
            }
            "QUATERNIONF" => {
                let coords = label
                    .split(',')
                    .map(|part| part.parse::<f32>().unwrap())
                    .collect::<Vec<_>>();
                let v = vm.alloc("org/joml/Quaternionf").unwrap();
                for (key, value) in ["x", "y", "z", "w"].into_iter().zip(coords) {
                    vm.set(v, key, F(value)).unwrap();
                }
                v
            }
            "COMPOUND_TAG" | "TRUSTED_COMPOUND_TAG" => match label {
                "single" => real_single_compound(vm),
                "complex" => real_complex_compound(vm),
                _ => panic!("unknown compound label {label}"),
            },
            "TAG" | "TRUSTED_TAG" => match label {
                "string" => {
                    let text = vm.string("hello").unwrap();
                    crate::tag::make(vm, 8, text).unwrap()
                }
                "unicode" => {
                    let text = vm.string("你好").unwrap();
                    crate::tag::make(vm, 8, text).unwrap()
                }
                "emoji" => {
                    let text = vm.string("😀").unwrap();
                    crate::tag::make(vm, 8, text).unwrap()
                }
                "nul" => {
                    let text = vm.string("\0").unwrap();
                    crate::tag::make(vm, 8, text).unwrap()
                }
                "int" => crate::tag::make(vm, 3, I(42)).unwrap(),
                "compound" => real_complex_compound(vm),
                _ => panic!("unknown tag label {label}"),
            },
            "OPTIONAL_COMPOUND_TAG" => {
                let optional = vm.alloc("java/util/Optional").unwrap();
                match label {
                    "empty" => {}
                    "single" => {
                        let compound = real_single_compound(vm);
                        vm.set(optional, "#some", compound).unwrap();
                    }
                    "complex" => {
                        let compound = real_complex_compound(vm);
                        vm.set(optional, "#some", compound).unwrap();
                    }
                    _ => panic!("unknown optional compound label {label}"),
                }
                optional
            }
            "COMPONENT" => match label {
                "empty" => component_value(vm, ""),
                "emoji" => component_value(vm, "😀"),
                "hi" | "hello" => component_value(vm, label),
                "translatable" => {
                    let c = component_value(vm, "block.minecraft.stone");
                    set_string(vm, c, "#key", "block.minecraft.stone");
                    c
                }
                "translatable_args" => {
                    let c = component_value(vm, "chat.type.text");
                    set_string(vm, c, "#key", "chat.type.text");
                    let a = string_value(vm, "Steve");
                    let b = string_value(vm, "hello");
                    let args = vm.sequence("[Ljava/lang/Object;", &[a, b]).unwrap();
                    vm.set(c, "#args", args).unwrap();
                    c
                }
                "translatable_component_args" => {
                    let c = component_value(vm, "chat.type.text");
                    set_string(vm, c, "#key", "chat.type.text");
                    let a = component_value(vm, "Steve");
                    let b = component_value(vm, "hello");
                    let args = vm.sequence("[Ljava/lang/Object;", &[a, b]).unwrap();
                    vm.set(c, "#args", args).unwrap();
                    c
                }
                "translatable_primitives" => {
                    let c = component_value(vm, "x");
                    set_string(vm, c, "#key", "x");
                    let a = boxed(vm, "java/lang/Integer", I(42));
                    let b = boxed(vm, "java/lang/Boolean", I(1));
                    let args = vm.sequence("[Ljava/lang/Object;", &[a, b]).unwrap();
                    vm.set(c, "#args", args).unwrap();
                    c
                }
                "translatable_fallback" => {
                    let c = component_value(vm, "key");
                    set_string(vm, c, "#key", "key");
                    set_string(vm, c, "#fallback", "Fallback");
                    c
                }
                "keybind" => {
                    let c = component_value(vm, "key.jump");
                    set_string(vm, c, "#keybind", "key.jump");
                    c
                }
                "score" => {
                    let c = component_value(vm, "@p");
                    set_string(vm, c, "#score_name", "@p");
                    set_string(vm, c, "#score_objective", "obj");
                    c
                }
                "score_literal" => {
                    let c = component_value(vm, "Steve");
                    set_string(vm, c, "#score_name", "Steve");
                    set_string(vm, c, "#score_objective", "obj");
                    c
                }
                "selector" => {
                    let c = component_value(vm, "@p");
                    set_string(vm, c, "#selector", "@p");
                    c
                }
                "selector_separator" => {
                    let c = component_value(vm, "@p");
                    set_string(vm, c, "#selector", "@p");
                    set_component(vm, c, "#separator", ", ");
                    c
                }
                "nbt_entity" => {
                    let c = component_value(vm, "foo");
                    set_string(vm, c, "#nbt_path", "foo");
                    set_string(vm, c, "#nbt_entity", "@s");
                    c
                }
                "nbt_block" => {
                    let c = component_value(vm, "foo");
                    set_string(vm, c, "#nbt_path", "foo");
                    set_string(vm, c, "#nbt_block", "0 0 0");
                    c
                }
                "nbt_storage" => {
                    let c = component_value(vm, "foo");
                    set_string(vm, c, "#nbt_path", "foo");
                    set_string(vm, c, "#nbt_storage", "ns:id");
                    c
                }
                "nbt_interpret" => {
                    let c = component_value(vm, "foo");
                    set_string(vm, c, "#nbt_path", "foo");
                    vm.set(c, "#nbt_interpret", I(1)).unwrap();
                    set_string(vm, c, "#nbt_entity", "@s");
                    c
                }
                "nbt_plain" => {
                    let c = component_value(vm, "foo");
                    set_string(vm, c, "#nbt_path", "foo");
                    vm.set(c, "#nbt_plain", I(1)).unwrap();
                    set_string(vm, c, "#nbt_entity", "@s");
                    c
                }
                "nbt_separator" => {
                    let c = component_value(vm, "foo");
                    set_string(vm, c, "#nbt_path", "foo");
                    set_component(vm, c, "#separator", ", ");
                    set_string(vm, c, "#nbt_entity", "@s");
                    c
                }
                "siblings" => {
                    let c = component_value(vm, "a");
                    let b = component_value(vm, "b");
                    let siblings = vm
                        .sequence("[Lnet/minecraft/network/chat/Component;", &[b])
                        .unwrap();
                    vm.set(c, "#siblings", siblings).unwrap();
                    c
                }
                "styled" => {
                    let c = component_value(vm, "hi");
                    set_string(vm, c, "#color", "red");
                    vm.set(c, "#bold", I(1)).unwrap();
                    c
                }
                "object_atlas" | "object_atlas_custom" | "object_atlas_fallback" => {
                    let (atlas_id, sprite_id, fallback) = match label {
                        "object_atlas" => ("minecraft:blocks", "minecraft:stone", None),
                        "object_atlas_custom" => ("minecraft:items", "minecraft:diamond", None),
                        _ => ("minecraft:blocks", "minecraft:stone", Some("fb")),
                    };
                    let atlas = vm
                        .intern("net/minecraft/resources/Identifier", atlas_id)
                        .unwrap();
                    let sprite = vm
                        .intern("net/minecraft/resources/Identifier", sprite_id)
                        .unwrap();
                    let text = if atlas_id == "minecraft:blocks" {
                        format!("[{}]", sprite_id.split_once(':').unwrap().1)
                    } else {
                        format!(
                            "[{}@{}]",
                            sprite_id.split_once(':').unwrap().1,
                            atlas_id.split_once(':').unwrap().1
                        )
                    };
                    let c = component_value(vm, fallback.unwrap_or(&text));
                    set_string(vm, c, "#object_kind", "atlas");
                    vm.set(c, "#atlas", atlas).unwrap();
                    vm.set(c, "#sprite", sprite).unwrap();
                    if let Some(fallback) = fallback {
                        let value = component_value(vm, fallback);
                        vm.set(c, "#fallback", value).unwrap();
                    }
                    c
                }
                "object_player" | "object_player_nohat" | "object_player_fallback"
                | "object_player_uuid" => {
                    let profile = vm
                        .alloc("net/minecraft/world/item/component/ResolvableProfile")
                        .unwrap();
                    let name = if label == "object_player_uuid" {
                        None
                    } else {
                        Some("Steve")
                    };
                    let uuid = if label == "object_player_uuid" {
                        Some("123e4567-e89b-12d3-a456-426614174000")
                    } else {
                        None
                    };
                    if let Some(name) = name {
                        set_string(vm, profile, "#name", name);
                        vm.obj_mut(profile).unwrap().text = name.into();
                    }
                    if let Some(uuid) = uuid {
                        let value = vm.intern("java/util/UUID", uuid).unwrap();
                        vm.set(profile, "#uuid", value).unwrap();
                        vm.obj_mut(profile).unwrap().text = uuid.into();
                    }
                    let hat = label != "object_player_nohat";
                    let fallback = if label == "object_player_fallback" {
                        Some("fb")
                    } else {
                        None
                    };
                    let text = fallback.map(str::to_owned).unwrap_or_else(|| match name {
                        Some(name) => format!("[{name} head]"),
                        None => "[unknown player head]".into(),
                    });
                    let c = component_value(vm, &text);
                    set_string(vm, c, "#object_kind", "player");
                    vm.set(c, "#player", profile).unwrap();
                    vm.set(c, "#hat", I(hat as i32)).unwrap();
                    if let Some(fallback) = fallback {
                        let value = component_value(vm, fallback);
                        vm.set(c, "#fallback", value).unwrap();
                    }
                    c
                }
                _ => panic!("unknown component label {label}"),
            },
            "OPTIONAL_COMPONENT" => {
                let optional = vm.alloc("java/util/Optional").unwrap();
                match label {
                    "empty" => {}
                    "hi" => {
                        let component = component_value(vm, "hi");
                        vm.set(optional, "#some", component).unwrap();
                    }
                    "translatable" => {
                        let component = component_value(vm, "block.minecraft.stone");
                        set_string(vm, component, "#key", "block.minecraft.stone");
                        vm.set(optional, "#some", component).unwrap();
                    }
                    _ => panic!("unknown optional component label {label}"),
                }
                optional
            }
            "OPTIONAL_TAG" => {
                let optional = vm.alloc("java/util/Optional").unwrap();
                match label {
                    "empty" => {}
                    "string" => {
                        let raw = vm.string("hello").unwrap();
                        let tag = crate::tag::make(vm, 8, raw).unwrap();
                        vm.set(optional, "#some", tag).unwrap();
                    }
                    "int" => {
                        let tag = crate::tag::make(vm, 3, I(42)).unwrap();
                        vm.set(optional, "#some", tag).unwrap();
                    }
                    "compound" => {
                        let tag = real_single_compound(vm);
                        vm.set(optional, "#some", tag).unwrap();
                    }
                    _ => panic!("unknown optional tag label {label}"),
                }
                optional
            }
            _ => panic!("unknown real vector kind {kind}"),
        }
    }

    fn component_nbt(vm: &Vm, value: Value) -> Value {
        let value = if vm.kind(value).ok() == Some("java/util/Optional") {
            vm.obj(value)
                .ok()
                .and_then(|obj| obj.get("#some"))
                .unwrap_or(Null)
        } else {
            value
        };
        vm.obj(value)
            .ok()
            .and_then(|obj| obj.get("#raw"))
            .unwrap_or(Null)
    }

    fn nbt_equal(vm: &Vm, a: Value, b: Value) -> bool {
        let (Ok(ka), Ok(kb)) = (crate::tag::kind(vm, a), crate::tag::kind(vm, b)) else {
            return false;
        };
        if ka != kb {
            return false;
        }
        match ka {
            0 => true,
            1..=6 => crate::tag::raw(vm, a).ok() == crate::tag::raw(vm, b).ok(),
            7 | 11 | 12 => {
                let (Ok(ra), Ok(rb)) = (crate::tag::raw(vm, a), crate::tag::raw(vm, b)) else {
                    return false;
                };
                let (Ok(oa), Ok(ob)) = (vm.obj(ra), vm.obj(rb)) else {
                    return false;
                };
                oa.elements == ob.elements
            }
            8 => {
                let (Ok(ra), Ok(rb)) = (crate::tag::raw(vm, a), crate::tag::raw(vm, b)) else {
                    return false;
                };
                vm.text(ra).ok() == vm.text(rb).ok()
            }
            9 => {
                let (Ok(ra), Ok(rb)) = (crate::tag::raw(vm, a), crate::tag::raw(vm, b)) else {
                    return false;
                };
                let (Ok(oa), Ok(ob)) = (vm.obj(ra), vm.obj(rb)) else {
                    return false;
                };
                oa.elements.len() == ob.elements.len()
                    && oa
                        .elements
                        .iter()
                        .zip(&ob.elements)
                        .all(|(x, y)| nbt_equal(vm, *x, *y))
            }
            10 => {
                let (Ok(ea), Ok(eb)) = (crate::tag::entries(vm, a), crate::tag::entries(vm, b))
                else {
                    return false;
                };
                let ea = ea
                    .map(|(key, value)| (key.to_owned(), value))
                    .collect::<Vec<_>>();
                let eb = eb
                    .map(|(key, value)| (key.to_owned(), value))
                    .collect::<Vec<_>>();
                ea.len() == eb.len()
                    && ea.iter().all(|(key, value)| {
                        eb.iter()
                            .find(|(other, _)| other == key)
                            .is_some_and(|(_, other)| nbt_equal(vm, *value, *other))
                    })
            }
            _ => false,
        }
    }

    #[test]
    fn wire_matches_real_minecraft_26_3_server_vectors() {
        const FIXTURE: &str = include_str!("../tests/fixtures/minecraft_26_3_wire_vectors.txt");
        let mut vm = Vm::new(Default::default(), Default::default());
        let mut h = Host::default();
        let mut checked = 0;
        for line in FIXTURE.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut parts = line.split('|');
            let kind = parts.next().unwrap();
            let label = parts.next().unwrap();
            let hex = parts.next().unwrap();
            assert!(parts.next().is_none(), "malformed vector {line}");
            let expected = hex_bytes(hex);
            let codec = vm.intern(STREAM, kind).unwrap();
            let decoded = decode(&mut vm, &mut h, codec, &expected, &())
                .unwrap_or_else(|error| panic!("{kind}|{label} decode: {error}"));
            let value = real_value(&mut vm, kind, label);
            let encoded = encode(&mut vm, &mut h, codec, value, &())
                .unwrap_or_else(|error| panic!("{kind}|{label} encode: {error}"));
            let unordered_compound = matches!(
                (kind, label),
                (
                    "COMPOUND_TAG" | "TAG" | "OPTIONAL_COMPOUND_TAG",
                    "complex" | "compound"
                ) | (
                    "COMPONENT",
                    "translatable_args"
                        | "translatable_component_args"
                        | "translatable_primitives"
                        | "translatable_fallback"
                        | "selector_separator"
                        | "nbt_entity"
                        | "nbt_block"
                        | "nbt_storage"
                        | "nbt_interpret"
                        | "nbt_plain"
                        | "nbt_separator"
                        | "siblings"
                        | "styled"
                        | "object_atlas_custom"
                        | "object_atlas_fallback"
                        | "object_player_nohat"
                        | "object_player_fallback"
                )
            );
            if unordered_compound {
                let ours = decode(&mut vm, &mut h, codec, &encoded, &())
                    .unwrap_or_else(|error| panic!("{kind}|{label} re-decode: {error}"));
                let (real, ours) = match kind {
                    "OPTIONAL_COMPOUND_TAG" => (
                        vm.obj(decoded).unwrap().get("#some").unwrap(),
                        vm.obj(ours).unwrap().get("#some").unwrap(),
                    ),
                    "COMPONENT" | "OPTIONAL_COMPONENT" => (
                        component_nbt(&vm, decoded),
                        component_nbt(&vm, ours),
                    ),
                    _ => (decoded, ours),
                };
                assert!(
                    nbt_equal(&vm, real, ours),
                    "{kind}|{label} semantic NBT mismatch"
                );
            } else {
                assert_eq!(encoded, expected, "{kind}|{label} encode bytes");
                let again = encode(&mut vm, &mut h, codec, decoded, &())
                    .unwrap_or_else(|error| panic!("{kind}|{label} re-encode: {error}"));
                assert_eq!(again, expected, "{kind}|{label} decode bytes");
            }
            match kind {
                "OPTIONAL_VAR_INT" => {
                    let expected_value = if matches!(label, "empty" | "-1") {
                        None
                    } else {
                        Some(I(label.parse::<i32>().unwrap()))
                    };
                    assert_eq!(
                        vm.obj(decoded).unwrap().get("#value"),
                        expected_value,
                        "{kind}|{label} decoded value"
                    );
                }
                "RGB_COLOR" => {
                    let rgb = label.parse::<u32>().unwrap();
                    assert_eq!(
                        vm.obj(decoded).unwrap().get("#value"),
                        Some(I((0xff00_0000 | rgb) as i32)),
                        "{kind}|{label} decoded value"
                    );
                }
                "ROTATION_BYTE" => {
                    let expected_value = expected[0] as i8 as f32 * 360.0 / 256.0;
                    assert_eq!(
                        vm.obj(decoded).unwrap().get("#value"),
                        Some(F(expected_value)),
                        "{kind}|{label} decoded value"
                    );
                }
                "BIT_SET" => {
                    let mut bits = Vec::new();
                    for (index, byte) in expected[1..].iter().enumerate() {
                        for bit in 0..8 {
                            if byte & (1 << bit) != 0 {
                                bits.push(I((index * 8 + bit) as i32));
                            }
                        }
                    }
                    assert_eq!(
                        vm.obj(decoded).unwrap().elements,
                        bits,
                        "{kind}|{label} decoded bits"
                    );
                }
                "COMPONENT" => {
                    let text = match label {
                        "empty" => "",
                        "emoji" => "😀",
                        "hi" => "hi",
                        "hello" => "hello",
                        "translatable" => "block.minecraft.stone",
                        "translatable_args" | "translatable_component_args" => "chat.type.text",
                        "translatable_primitives" => "x",
                        "translatable_fallback" => "key",
                        "keybind" => "key.jump",
                        "score" => "@p",
                        "score_literal" => "Steve",
                        "selector" | "selector_separator" => "@p",
                        "nbt_entity" | "nbt_block" | "nbt_storage" | "nbt_interpret"
                        | "nbt_plain" | "nbt_separator" => "foo",
                        "siblings" => "ab",
                        "styled" => "hi",
                        "object_atlas" => "[stone]",
                        "object_atlas_custom" => "[diamond@items]",
                        "object_atlas_fallback" => "fb",
                        "object_player" | "object_player_nohat" => "[Steve head]",
                        "object_player_fallback" => "fb",
                        "object_player_uuid" => "[unknown player head]",
                        _ => panic!("unknown component label {label}"),
                    };
                    assert_eq!(vm.text(decoded).unwrap(), text, "{kind}|{label} text");
                    let obj = vm.obj(decoded).unwrap();
                    let field_text = |key: &str| {
                        obj.get(key).map(|value| vm.text(value).unwrap().to_owned())
                    };
                    match label {
                        "translatable" => assert_eq!(
                            field_text("#key").as_deref(),
                            Some("block.minecraft.stone")
                        ),
                        "translatable_args" | "translatable_component_args" => {
                            assert_eq!(field_text("#key").as_deref(), Some("chat.type.text"));
                            let args = vm.obj(obj.get("#args").unwrap()).unwrap().elements.clone();
                            assert_eq!(args.len(), 2);
                            assert_eq!(vm.text(args[0]).unwrap(), "Steve");
                            assert_eq!(vm.text(args[1]).unwrap(), "hello");
                        }
                        "translatable_primitives" => {
                            assert_eq!(field_text("#key").as_deref(), Some("x"));
                            let args = vm.obj(obj.get("#args").unwrap()).unwrap().elements.clone();
                            assert_eq!(args.len(), 2);
                            assert_eq!(vm.kind(args[0]).unwrap(), "java/lang/Integer");
                            assert_eq!(vm.obj(args[0]).unwrap().get("#value"), Some(I(42)));
                            assert_eq!(vm.kind(args[1]).unwrap(), "java/lang/Boolean");
                            assert_eq!(vm.obj(args[1]).unwrap().get("#value"), Some(I(1)));
                        }
                        "translatable_fallback" => {
                            assert_eq!(field_text("#key").as_deref(), Some("key"));
                            assert_eq!(field_text("#fallback").as_deref(), Some("Fallback"));
                        }
                        "keybind" => assert_eq!(field_text("#keybind").as_deref(), Some("key.jump")),
                        "score" => {
                            assert_eq!(field_text("#score_name").as_deref(), Some("@p"));
                            assert_eq!(field_text("#score_objective").as_deref(), Some("obj"));
                        }
                        "score_literal" => {
                            assert_eq!(field_text("#score_name").as_deref(), Some("Steve"));
                            assert_eq!(field_text("#score_objective").as_deref(), Some("obj"));
                        }
                        "selector" => assert_eq!(field_text("#selector").as_deref(), Some("@p")),
                        "selector_separator" => {
                            assert_eq!(field_text("#selector").as_deref(), Some("@p"));
                            assert_eq!(field_text("#separator").as_deref(), Some(", "));
                        }
                        "nbt_entity" => {
                            assert_eq!(field_text("#nbt_path").as_deref(), Some("foo"));
                            assert_eq!(field_text("#nbt_entity").as_deref(), Some("@s"));
                        }
                        "nbt_block" => {
                            assert_eq!(field_text("#nbt_path").as_deref(), Some("foo"));
                            assert_eq!(field_text("#nbt_block").as_deref(), Some("0 0 0"));
                        }
                        "nbt_storage" => {
                            assert_eq!(field_text("#nbt_path").as_deref(), Some("foo"));
                            assert_eq!(field_text("#nbt_storage").as_deref(), Some("ns:id"));
                        }
                        "nbt_interpret" => {
                            assert_eq!(obj.get("#nbt_interpret"), Some(I(1)));
                            assert_eq!(field_text("#nbt_entity").as_deref(), Some("@s"));
                        }
                        "nbt_plain" => {
                            assert_eq!(obj.get("#nbt_plain"), Some(I(1)));
                            assert_eq!(field_text("#nbt_entity").as_deref(), Some("@s"));
                        }
                        "nbt_separator" => {
                            assert_eq!(field_text("#separator").as_deref(), Some(", "));
                            assert_eq!(field_text("#nbt_entity").as_deref(), Some("@s"));
                        }
                        "siblings" => {
                            let siblings = vm.obj(obj.get("#siblings").unwrap()).unwrap().elements.clone();
                            assert_eq!(siblings.len(), 1);
                            assert_eq!(vm.text(siblings[0]).unwrap(), "b");
                        }
                        "styled" => {
                            let style = obj.get("#style").unwrap();
                            let entries = crate::tag::entries(&vm, style).unwrap().collect::<Vec<_>>();
                            let color = entries.iter().find(|(key, _)| *key == "color").unwrap().1;
                            assert_eq!(vm.text(crate::tag::raw(&vm, color).unwrap()).unwrap(), "red");
                            let bold = entries.iter().find(|(key, _)| *key == "bold").unwrap().1;
                            assert_eq!(crate::tag::raw(&vm, bold).unwrap().int().unwrap(), 1);
                        }
                        "object_atlas" | "object_atlas_custom" | "object_atlas_fallback" => {
                            assert_eq!(field_text("#object_kind").as_deref(), Some("atlas"));
                            assert_eq!(
                                field_text("#sprite").as_deref(),
                                Some(if label == "object_atlas_custom" {
                                    "minecraft:diamond"
                                } else {
                                    "minecraft:stone"
                                })
                            );
                            assert_eq!(
                                field_text("#atlas").as_deref(),
                                Some(if label == "object_atlas_custom" {
                                    "minecraft:items"
                                } else {
                                    "minecraft:blocks"
                                })
                            );
                            if label == "object_atlas_fallback" {
                                assert_eq!(field_text("#fallback").as_deref(), Some("fb"));
                            }
                        }
                        "object_player" | "object_player_nohat" | "object_player_fallback"
                        | "object_player_uuid" => {
                            assert_eq!(field_text("#object_kind").as_deref(), Some("player"));
                            assert_eq!(
                                obj.get("#hat"),
                                Some(I((label != "object_player_nohat") as i32))
                            );
                            let profile = obj.get("#player").unwrap();
                            if label == "object_player_uuid" {
                                assert_eq!(
                                    vm.text(vm.obj(profile).unwrap().get("#uuid").unwrap()).unwrap(),
                                    "123e4567-e89b-12d3-a456-426614174000"
                                );
                            } else {
                                assert_eq!(
                                    vm.text(vm.obj(profile).unwrap().get("#name").unwrap()).unwrap(),
                                    "Steve"
                                );
                            }
                            if label == "object_player_fallback" {
                                assert_eq!(field_text("#fallback").as_deref(), Some("fb"));
                            }
                        }
                        _ => {}
                    }
                }
                "OPTIONAL_COMPONENT" => {
                    let some = vm.obj(decoded).unwrap().get("#some");
                    if label == "empty" {
                        assert!(some.is_none(), "{kind}|{label} should be empty");
                    } else {
                        let component = some.unwrap();
                        let expected = if label == "translatable" {
                            "block.minecraft.stone"
                        } else {
                            "hi"
                        };
                        assert_eq!(vm.text(component).unwrap(), expected);
                        if label == "translatable" {
                            let key = vm.obj(component).unwrap().get("#key").unwrap();
                            assert_eq!(vm.text(key).unwrap(), "block.minecraft.stone");
                        }
                    }
                }
                "OPTIONAL_TAG" => {
                    let some = vm.obj(decoded).unwrap().get("#some");
                    if label == "empty" {
                        assert!(some.is_none(), "{kind}|{label} should be empty");
                    } else {
                        let expected_some = vm.obj(value).unwrap().get("#some").unwrap();
                        assert!(
                            nbt_equal(&vm, some.unwrap(), expected_some),
                            "{kind}|{label} decoded NBT mismatch"
                        );
                    }
                }
                "COMPOUND_TAG" | "TRUSTED_COMPOUND_TAG" | "TAG" | "TRUSTED_TAG" => {
                    assert!(
                        nbt_equal(&vm, decoded, value),
                        "{kind}|{label} decoded NBT mismatch"
                    );
                }
                "OPTIONAL_COMPOUND_TAG" => {
                    let some = vm.obj(decoded).unwrap().get("#some");
                    if label == "empty" {
                        assert!(some.is_none(), "{kind}|{label} should be empty");
                    } else {
                        let expected_some = vm.obj(value).unwrap().get("#some").unwrap();
                        assert!(
                            nbt_equal(&vm, some.unwrap(), expected_some),
                            "{kind}|{label} decoded NBT mismatch"
                        );
                    }
                }
                "IDENTIFIER" => {
                    assert_eq!(vm.obj(decoded).unwrap().text, label);
                }
                "UUID" => {
                    let text = vm
                        .text(vm.obj(decoded).unwrap().get("#value").unwrap())
                        .unwrap();
                    assert_eq!(text, label);
                }
                "BLOCK_POS" => {
                    let coords = label
                        .split(',')
                        .map(|part| part.parse::<i32>().unwrap())
                        .collect::<Vec<_>>();
                    let obj = vm.obj(decoded).unwrap();
                    assert_eq!(obj.get("x"), Some(I(coords[0])));
                    assert_eq!(obj.get("y"), Some(I(coords[1])));
                    assert_eq!(obj.get("z"), Some(I(coords[2])));
                }
                "VECTOR3F" => {
                    let coords = label
                        .split(',')
                        .map(|part| part.parse::<f32>().unwrap())
                        .collect::<Vec<_>>();
                    let obj = vm.obj(decoded).unwrap();
                    for (key, value) in ["x", "y", "z"].into_iter().zip(coords) {
                        assert_eq!(obj.get(key), Some(D(f64::from(value))));
                    }
                }
                "QUATERNIONF" => {
                    let coords = label
                        .split(',')
                        .map(|part| part.parse::<f32>().unwrap())
                        .collect::<Vec<_>>();
                    let obj = vm.obj(decoded).unwrap();
                    for (key, value) in ["x", "y", "z", "w"].into_iter().zip(coords) {
                        assert_eq!(obj.get(key), Some(F(value)));
                    }
                }
                "BYTE_ARRAY" => {
                    let bytes = if label == "empty" {
                        Vec::new()
                    } else {
                        hex_bytes(label)
                    };
                    let expected_values = bytes
                        .iter()
                        .map(|b| I(*b as i8 as i32))
                        .collect::<Vec<_>>();
                    assert_eq!(vm.obj(decoded).unwrap().elements, expected_values);
                }
                "LONG_ARRAY" => {
                    let expected_values = match label {
                        "empty" => Vec::new(),
                        "1,-2" => vec![J(1), J(-2)],
                        "min,max" => vec![J(i64::MIN), J(i64::MAX)],
                        _ => panic!("unknown LONG_ARRAY label {label}"),
                    };
                    assert_eq!(vm.obj(decoded).unwrap().elements, expected_values);
                }
                "BOOL" | "BYTE" | "SHORT" | "UNSIGNED_SHORT" | "INT" | "VAR_INT"
                | "LONG" | "VAR_LONG" | "FLOAT" | "DOUBLE" | "CONTAINER_ID" => {
                    let expected_value = match kind {
                        "BOOL" => I((label == "true") as i32),
                        "BYTE" | "SHORT" | "UNSIGNED_SHORT" | "INT" | "VAR_INT"
                        | "CONTAINER_ID" => I(label.parse::<i32>().unwrap()),
                        "LONG" | "VAR_LONG" => J(label.parse::<i64>().unwrap()),
                        "FLOAT" => F(label.parse::<f32>().unwrap()),
                        "DOUBLE" => D(label.parse::<f64>().unwrap()),
                        _ => unreachable!(),
                    };
                    assert_eq!(
                        vm.obj(decoded).unwrap().get("#value"),
                        Some(expected_value),
                        "{kind}|{label} decoded value"
                    );
                }
                "STRING_UTF8" | "STRING_UTF8/2" | "PLAYER_NAME" => {
                    let text = if label == "empty" { "" } else { label };
                    assert_eq!(vm.text(decoded).unwrap(), text, "{kind}|{label} text");
                }
                _ => {}
            }
            checked += 1;
        }
        assert!(checked >= 120, "only {checked} real vectors checked");
    }

    #[test]
    fn rotation_byte_aliases_match_real_vectors() {
        const FIXTURE: &str = include_str!("../tests/fixtures/minecraft_26_3_wire_vectors.txt");
        let mut vm = Vm::new(Default::default(), Default::default());
        let mut h = Host::default();
        let mut checked = 0;
        for line in FIXTURE.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut parts = line.split('|');
            let kind = parts.next().unwrap();
            if kind != "ROTATION_BYTE" {
                continue;
            }
            let label = parts.next().unwrap();
            let hex = parts.next().unwrap();
            let expected = hex_bytes(hex);
            let value = real_value(&mut vm, kind, label);
            let expected_value = F(expected[0] as i8 as f32 * 360.0 / 256.0);
            for alias in ["ROTATION_BYTE", "DEGREES", "BINARY_DEGREES"] {
                let codec = vm.intern(STREAM, alias).unwrap();
                let encoded = encode(&mut vm, &mut h, codec, value, &()).unwrap();
                assert_eq!(encoded, expected, "{alias}|{label} encode bytes");
                let decoded = decode(&mut vm, &mut h, codec, &expected, &()).unwrap();
                assert_eq!(
                    vm.obj(decoded).unwrap().get("#value"),
                    Some(expected_value),
                    "{alias}|{label} decoded value"
                );
            }
            checked += 1;
        }
        assert!(checked >= 10, "only {checked} rotation vectors checked");
    }

    #[test]
    fn optional_tag_codec_binding_matches_real_vectors() {
        let mut vm = Vm::new(Default::default(), Default::default());
        let mut h = Host::default();
        let method = Method::new(
            "net/minecraft/network/codec/ByteBufCodecs",
            "optionalTagCodec",
            "(Ljava/util/function/Supplier;)Lnet/minecraft/network/codec/StreamCodec;",
        );
        let codec = super::codec::binding(&mut vm, &method, Null, &[Null])
            .unwrap()
            .unwrap();
        assert_eq!(vm.obj(codec).unwrap().text, "OPTIONAL_TAG");
        for (label, hex) in [
            ("empty", "00"),
            ("string", "08000568656c6c6f"),
            ("int", "030000002a"),
            ("compound", "0a08000474657874000568656c6c6f00"),
        ] {
            let expected = hex_bytes(hex);
            let value = real_value(&mut vm, "OPTIONAL_TAG", label);
            let encoded = encode(&mut vm, &mut h, codec, value, &()).unwrap();
            assert_eq!(encoded, expected, "optionalTagCodec|{label} encode bytes");
            let decoded = decode(&mut vm, &mut h, codec, &expected, &()).unwrap();
            let again = encode(&mut vm, &mut h, codec, decoded, &()).unwrap();
            assert_eq!(again, expected, "optionalTagCodec|{label} decode bytes");
        }
        for (name, expected) in [("tagCodec", "TAG"), ("compoundTagCodec", "COMPOUND_TAG")] {
            let method = Method::new(
                "net/minecraft/network/codec/ByteBufCodecs",
                name,
                "(Ljava/util/function/Supplier;)Lnet/minecraft/network/codec/StreamCodec;",
            );
            let codec = super::codec::binding(&mut vm, &method, Null, &[Null])
                .unwrap()
                .unwrap();
            assert_eq!(vm.obj(codec).unwrap().text, expected);
        }
    }

    #[test]
    fn component_factory_bindings_match_real_vectors() {
        let mut vm = Vm::new(Default::default(), Default::default());
        let mut h = Host::default();
        let owner = "net/minecraft/network/chat/Component";
        let codec = vm.intern(STREAM, "COMPONENT").unwrap();
        let key = vm.string("key").unwrap();
        let fallback = vm.string("Fallback").unwrap();
        let method = Method::new(
            owner,
            "translatableWithFallback",
            "(Ljava/lang/String;Ljava/lang/String;)Lnet/minecraft/network/chat/MutableComponent;",
        );
        let component = super::game::binding(&mut h, &mut vm, &method, Null, &[key, fallback])
            .unwrap()
            .unwrap();
        let encoded = encode(&mut vm, &mut h, codec, component, &()).unwrap();
        assert_eq!(
            encoded,
            hex_bytes("0a08000866616c6c6261636b000846616c6c6261636b0800097472616e736c61746500036b657900")
        );

        let name = vm.string("key.jump").unwrap();
        let method = Method::new(
            owner,
            "keybind",
            "(Ljava/lang/String;)Lnet/minecraft/network/chat/MutableComponent;",
        );
        let component = super::game::binding(&mut h, &mut vm, &method, Null, &[name])
            .unwrap()
            .unwrap();
        let encoded = encode(&mut vm, &mut h, codec, component, &()).unwrap();
        assert_eq!(
            encoded,
            hex_bytes("0a0800076b657962696e6400086b65792e6a756d7000")
        );

        let name = vm.string("@p").unwrap();
        let objective = vm.string("obj").unwrap();
        let method = Method::new(
            owner,
            "score",
            "(Ljava/lang/String;Ljava/lang/String;)Lnet/minecraft/network/chat/MutableComponent;",
        );
        let component =
            super::game::binding(&mut h, &mut vm, &method, Null, &[name, objective])
                .unwrap()
                .unwrap();
        let encoded = encode(&mut vm, &mut h, codec, component, &()).unwrap();
        assert_eq!(
            encoded,
            hex_bytes("0a0a000573636f72650800046e616d65000240700800096f626a65637469766500036f626a0000")
        );
    }

    fn assert_component_encoded(
        vm: &mut Vm,
        h: &mut Host,
        codec: Value,
        component: Value,
        hex: &str,
        semantic: bool,
    ) {
        let expected = hex_bytes(hex);
        let encoded = encode(vm, h, codec, component, &()).unwrap();
        if semantic {
            let ours = decode(vm, h, codec, &encoded, &()).unwrap();
            let real = decode(vm, h, codec, &expected, &()).unwrap();
            assert!(
                nbt_equal(vm, component_nbt(vm, real), component_nbt(vm, ours)),
                "semantic component NBT mismatch for {hex}"
            );
        } else {
            assert_eq!(encoded, expected);
        }
    }

    #[test]
    fn object_and_factory_bindings_match_real_vectors() {
        let mut vm = Vm::new(Default::default(), Default::default());
        let mut h = Host::default();
        let codec = vm.intern(STREAM, "COMPONENT").unwrap();
        let owner = "net/minecraft/network/chat/Component";
        let atlas_owner = "net/minecraft/network/chat/contents/objects/AtlasSprite";
        let player_owner = "net/minecraft/network/chat/contents/objects/PlayerSprite";
        let profile_owner = "net/minecraft/world/item/component/ResolvableProfile";
        let compilable = "net/minecraft/util/CompilableString";
        let entity_source = "net/minecraft/network/chat/contents/data/EntityDataSource";
        let block_source = "net/minecraft/network/chat/contents/data/BlockDataSource";
        let storage_source = "net/minecraft/network/chat/contents/data/StorageDataSource";
        let nbt_path_owner = "net/minecraft/commands/arguments/NbtPathArgument$NbtPath";

        let default_atlas = super::game::field(
            &mut vm,
            &Method::new(atlas_owner, "DEFAULT_ATLAS", "Lnet/minecraft/resources/Identifier;"),
        )
        .unwrap()
        .unwrap();
        assert_eq!(vm.text(default_atlas).unwrap(), "minecraft:blocks");
        let blocks = vm
            .intern("net/minecraft/resources/Identifier", "minecraft:blocks")
            .unwrap();
        let stone = vm
            .intern("net/minecraft/resources/Identifier", "minecraft:stone")
            .unwrap();
        let atlas_init = Method::new(
            atlas_owner,
            "<init>",
            "(Lnet/minecraft/resources/Identifier;Lnet/minecraft/resources/Identifier;)V",
        );
        let atlas = vm.alloc(atlas_owner).unwrap();
        assert_eq!(
            super::game::binding(&mut h, &mut vm, &atlas_init, atlas, &[blocks, stone]).unwrap(),
            Some(Void)
        );
        let atlas_field = |vm: &mut Vm, h: &mut Host, name: &str, desc: &str| {
            super::game::binding(
                h,
                vm,
                &Method::new(atlas_owner, name, desc),
                atlas,
                &[],
            )
            .unwrap()
            .unwrap()
        };
        let got_atlas = atlas_field(&mut vm, &mut h, "atlas", "()Lnet/minecraft/resources/Identifier;");
        assert_eq!(vm.text(got_atlas).unwrap(), "minecraft:blocks");
        let got_sprite = atlas_field(&mut vm, &mut h, "sprite", "()Lnet/minecraft/resources/Identifier;");
        assert_eq!(vm.text(got_sprite).unwrap(), "minecraft:stone");
        let object_method = Method::new(
            owner,
            "object",
            "(Lnet/minecraft/network/chat/contents/objects/ObjectInfo;)Lnet/minecraft/network/chat/MutableComponent;",
        );
        let component = super::game::binding(&mut h, &mut vm, &object_method, Null, &[atlas])
            .unwrap()
            .unwrap();
        assert_eq!(vm.text(component).unwrap(), "[stone]");
        assert_component_encoded(
            &mut vm,
            &mut h,
            codec,
            component,
            "0a080006737072697465000f6d696e6563726166743a73746f6e6500",
            false,
        );

        let items = vm
            .intern("net/minecraft/resources/Identifier", "minecraft:items")
            .unwrap();
        let diamond = vm
            .intern("net/minecraft/resources/Identifier", "minecraft:diamond")
            .unwrap();
        let custom_atlas = vm.alloc(atlas_owner).unwrap();
        super::game::binding(&mut h, &mut vm, &atlas_init, custom_atlas, &[items, diamond])
            .unwrap();
        let component = super::game::binding(&mut h, &mut vm, &object_method, Null, &[custom_atlas])
            .unwrap()
            .unwrap();
        assert_eq!(vm.text(component).unwrap(), "[diamond@items]");
        assert_component_encoded(
            &mut vm,
            &mut h,
            codec,
            component,
            "0a08000561746c6173000f6d696e6563726166743a6974656d7308000673707269746500116d696e6563726166743a6469616d6f6e6400",
            true,
        );

        let fallback = vm
            .named("net/minecraft/network/chat/MutableComponent", "fb")
            .unwrap();
        let component = super::game::binding(&mut h, &mut vm, &object_method, Null, &[atlas, fallback])
            .unwrap()
            .unwrap();
        assert_eq!(vm.text(component).unwrap(), "fb");
        assert_component_encoded(
            &mut vm,
            &mut h,
            codec,
            component,
            "0a080006737072697465000f6d696e6563726166743a73746f6e6508000866616c6c6261636b0002666200",
            true,
        );

        let create_profile = |vm: &mut Vm, h: &mut Host, arg: Value, desc: &str| {
            super::game::binding(
                h,
                vm,
                &Method::new(profile_owner, "createUnresolved", desc),
                Null,
                &[arg],
            )
            .unwrap()
            .unwrap()
        };
        let steve = vm.string("Steve").unwrap();
        let profile = create_profile(
            &mut vm,
            &mut h,
            steve,
            "(Ljava/lang/String;)Lnet/minecraft/world/item/component/ResolvableProfile;",
        );
        let name = super::game::binding(
            &mut h,
            &mut vm,
            &Method::new(profile_owner, "name", "()Ljava/util/Optional;"),
            profile,
            &[],
        )
        .unwrap()
        .unwrap();
        assert_eq!(vm.obj(name).unwrap().get("#some"), Some(steve));
        let player_init = Method::new(
            player_owner,
            "<init>",
            "(Lnet/minecraft/world/item/component/ResolvableProfile;Z)V",
        );
        let player = vm.alloc(player_owner).unwrap();
        super::game::binding(&mut h, &mut vm, &player_init, player, &[profile, I(1)]).unwrap();
        assert_eq!(
            super::game::binding(
                &mut h,
                &mut vm,
                &Method::new(player_owner, "player", "()Lnet/minecraft/world/item/component/ResolvableProfile;"),
                player,
                &[],
            )
            .unwrap()
            .unwrap(),
            profile
        );
        assert_eq!(
            super::game::binding(
                &mut h,
                &mut vm,
                &Method::new(player_owner, "hat", "()Z"),
                player,
                &[],
            )
            .unwrap()
            .unwrap(),
            I(1)
        );
        let component = super::game::binding(&mut h, &mut vm, &object_method, Null, &[player])
            .unwrap()
            .unwrap();
        assert_eq!(vm.text(component).unwrap(), "[Steve head]");
        assert_component_encoded(
            &mut vm,
            &mut h,
            codec,
            component,
            "0a0a0006706c617965720800046e616d65000553746576650000",
            false,
        );

        let player = vm.alloc(player_owner).unwrap();
        super::game::binding(&mut h, &mut vm, &player_init, player, &[profile, I(0)]).unwrap();
        assert_eq!(
            super::game::binding(
                &mut h,
                &mut vm,
                &Method::new(player_owner, "hat", "()Z"),
                player,
                &[],
            )
            .unwrap()
            .unwrap(),
            I(0)
        );
        let component = super::game::binding(&mut h, &mut vm, &object_method, Null, &[player])
            .unwrap()
            .unwrap();
        assert_component_encoded(
            &mut vm,
            &mut h,
            codec,
            component,
            "0a010003686174000a0006706c617965720800046e616d65000553746576650000",
            false,
        );

        let player = vm.alloc(player_owner).unwrap();
        super::game::binding(&mut h, &mut vm, &player_init, player, &[profile, I(1)]).unwrap();
        let component = super::game::binding(&mut h, &mut vm, &object_method, Null, &[player, fallback])
            .unwrap()
            .unwrap();
        assert_eq!(vm.text(component).unwrap(), "fb");
        assert_component_encoded(
            &mut vm,
            &mut h,
            codec,
            component,
            "0a08000866616c6c6261636b000266620a0006706c617965720800046e616d65000553746576650000",
            false,
        );

        let uuid = vm
            .intern("java/util/UUID", "123e4567-e89b-12d3-a456-426614174000")
            .unwrap();
        let profile = create_profile(
            &mut vm,
            &mut h,
            uuid,
            "(Ljava/util/UUID;)Lnet/minecraft/world/item/component/ResolvableProfile;",
        );
        let player = vm.alloc(player_owner).unwrap();
        super::game::binding(&mut h, &mut vm, &player_init, player, &[profile, I(1)]).unwrap();
        let component = super::game::binding(&mut h, &mut vm, &object_method, Null, &[player])
            .unwrap()
            .unwrap();
        assert_eq!(vm.text(component).unwrap(), "[unknown player head]");
        assert_component_encoded(
            &mut vm,
            &mut h,
            codec,
            component,
            "0a0a0006706c617965720b0002696400000004123e4567e89b12d3a4564266141740000000",
            false,
        );

        let selector_codec = super::serialization::field(
            &mut vm,
            &Method::new(
                "net/minecraft/commands/arguments/selector/EntitySelector",
                "COMPILABLE_CODEC",
                "Lcom/mojang/serialization/Codec;",
            ),
        )
        .unwrap()
        .unwrap();
        let java_ops = super::serialization::field(
            &mut vm,
            &Method::new(
                "com/mojang/serialization/JavaOps",
                "INSTANCE",
                "Lcom/mojang/serialization/JavaOps;",
            ),
        )
        .unwrap()
        .unwrap();
        let parse_method = Method::new(
            "com/mojang/serialization/Codec",
            "parse",
            "(Lcom/mojang/serialization/DynamicOps;Ljava/lang/Object;)Lcom/mojang/serialization/DataResult;",
        );
        let at_p = vm.string("@p").unwrap();
        let selector = super::serialization::binding(
            &mut h,
            &mut vm,
            &parse_method,
            selector_codec,
            &[java_ops, at_p],
        )
        .unwrap()
        .unwrap();
        let selector = vm.obj(selector).unwrap().get("#value").unwrap();
        assert_eq!(vm.kind(selector).unwrap(), compilable);
        assert_eq!(vm.text(selector).unwrap(), "@p");
        let compilable_field = |vm: &mut Vm, h: &mut Host, object: Value, name: &str, desc: &str| {
            super::game::binding(
                h,
                vm,
                &Method::new(compilable, name, desc),
                object,
                &[],
            )
            .unwrap()
            .unwrap()
        };
        let source = compilable_field(&mut vm, &mut h, selector, "source", "()Ljava/lang/String;");
        assert_eq!(vm.text(source).unwrap(), "@p");
        let compiled = compilable_field(&mut vm, &mut h, selector, "compiled", "()Ljava/lang/String;");
        assert_eq!(vm.text(compiled).unwrap(), "@p");
        let printed = compilable_field(&mut vm, &mut h, selector, "toString", "()Ljava/lang/String;");
        assert_eq!(vm.text(printed).unwrap(), "@p");
        assert_eq!(
            super::game::binding(
                &mut h,
                &mut vm,
                &Method::new(compilable, "hashCode", "()I"),
                selector,
                &[],
            )
            .unwrap()
            .unwrap(),
            I(2096)
        );
        let at_p_again = vm.string("@p").unwrap();
        let other_selector = super::serialization::binding(
            &mut h,
            &mut vm,
            &parse_method,
            selector_codec,
            &[java_ops, at_p_again],
        )
        .unwrap()
        .unwrap();
        let other_selector = vm.obj(other_selector).unwrap().get("#value").unwrap();
        let at_a = vm.string("@a").unwrap();
        let different_selector = super::serialization::binding(
            &mut h,
            &mut vm,
            &parse_method,
            selector_codec,
            &[java_ops, at_a],
        )
        .unwrap()
        .unwrap();
        let different_selector = vm.obj(different_selector).unwrap().get("#value").unwrap();
        for (other, expected) in [(other_selector, 1), (different_selector, 0)] {
            assert_eq!(
                super::game::binding(
                    &mut h,
                    &mut vm,
                    &Method::new(compilable, "equals", "(Ljava/lang/Object;)Z"),
                    selector,
                    &[other],
                )
                .unwrap()
                .unwrap(),
                I(expected)
            );
        }

        let compiled_result = vm
            .alloc("com/mojang/serialization/DataResult$Success")
            .unwrap();
        vm.set(compiled_result, "#value", I(4)).unwrap();
        let compiler_state = vm.alloc("hzr/serialization/NativeFunction").unwrap();
        let const_kind = vm.string("const").unwrap();
        vm.set(compiler_state, "#kind", const_kind).unwrap();
        vm.set(compiler_state, "#value", compiled_result).unwrap();
        let compiler = super::serialization::native_function(
            &mut vm,
            "java/util/function/Function",
            "(Ljava/lang/Object;)Ljava/lang/Object;",
            compiler_state,
        )
        .unwrap();
        let compiled_codec = super::serialization::binding(
            &mut h,
            &mut vm,
            &Method::new(compilable, "codec", "(Ljava/util/function/Function;)Lcom/mojang/serialization/Codec;"),
            Null,
            &[compiler],
        )
        .unwrap()
        .unwrap();
        let abcd = vm.string("abcd").unwrap();
        let parsed = super::serialization::binding(
            &mut h,
            &mut vm,
            &parse_method,
            compiled_codec,
            &[java_ops, abcd],
        )
        .unwrap()
        .unwrap();
        let parsed = vm.obj(parsed).unwrap().get("#value").unwrap();
        let parsed_source = compilable_field(&mut vm, &mut h, parsed, "source", "()Ljava/lang/String;");
        assert_eq!(vm.text(parsed_source).unwrap(), "abcd");
        assert_eq!(
            super::game::binding(
                &mut h,
                &mut vm,
                &Method::new(compilable, "compiled", "()Ljava/lang/Integer;"),
                parsed,
                &[],
            )
            .unwrap()
            .unwrap(),
            I(4)
        );
        let parsed_printed = compilable_field(&mut vm, &mut h, parsed, "toString", "()Ljava/lang/String;");
        assert_eq!(vm.text(parsed_printed).unwrap(), "abcd");

        let empty_optional = vm.alloc("java/util/Optional").unwrap();
        let selector_method = Method::new(
            owner,
            "selector",
            "(Lnet/minecraft/util/CompilableString;Ljava/util/Optional;)Lnet/minecraft/network/chat/MutableComponent;",
        );
        let component = super::game::binding(
            &mut h,
            &mut vm,
            &selector_method,
            Null,
            &[selector, empty_optional],
        )
        .unwrap()
        .unwrap();
        assert_eq!(vm.text(component).unwrap(), "@p");
        assert_eq!(vm.obj(component).unwrap().get("#selector"), Some(selector));
        assert_component_encoded(
            &mut vm,
            &mut h,
            codec,
            component,
            "0a08000873656c6563746f720002407000",
            false,
        );

        let separator = vm
            .named("net/minecraft/network/chat/MutableComponent", ", ")
            .unwrap();
        let some_optional = vm.alloc("java/util/Optional").unwrap();
        vm.set(some_optional, "#some", separator).unwrap();
        let component = super::game::binding(
            &mut h,
            &mut vm,
            &selector_method,
            Null,
            &[selector, some_optional],
        )
        .unwrap()
        .unwrap();
        assert_eq!(vm.obj(component).unwrap().get("#separator"), Some(separator));
        assert_component_encoded(
            &mut vm,
            &mut h,
            codec,
            component,
            "0a08000873656c6563746f7200024070080009736570617261746f7200022c2000",
            false,
        );

        let path = compilable_string(&mut vm, "foo", Null).unwrap();
        let entity = vm.alloc(entity_source).unwrap();
        let at_s = compilable_string(&mut vm, "@s", Null).unwrap();
        super::game::binding(
            &mut h,
            &mut vm,
            &Method::new(entity_source, "<init>", "(Lnet/minecraft/util/CompilableString;)V"),
            entity,
            &[at_s],
        )
        .unwrap();
        let entity_selector = super::game::binding(
            &mut h,
            &mut vm,
            &Method::new(entity_source, "selector", "()Lnet/minecraft/util/CompilableString;"),
            entity,
            &[],
        )
        .unwrap()
        .unwrap();
        assert_eq!(entity_selector, at_s);
        let block = vm.alloc(block_source).unwrap();
        let coords = compilable_string(&mut vm, "0 0 0", Null).unwrap();
        super::game::binding(
            &mut h,
            &mut vm,
            &Method::new(block_source, "<init>", "(Lnet/minecraft/util/CompilableString;)V"),
            block,
            &[coords],
        )
        .unwrap();
        assert_eq!(
            super::game::binding(
                &mut h,
                &mut vm,
                &Method::new(block_source, "coordinates", "()Lnet/minecraft/util/CompilableString;"),
                block,
                &[],
            )
            .unwrap()
            .unwrap(),
            coords
        );
        let storage = vm.alloc(storage_source).unwrap();
        let storage_id = vm.intern("net/minecraft/resources/Identifier", "ns:id").unwrap();
        super::game::binding(
            &mut h,
            &mut vm,
            &Method::new(storage_source, "<init>", "(Lnet/minecraft/resources/Identifier;)V"),
            storage,
            &[storage_id],
        )
        .unwrap();
        let got_id = super::game::binding(
            &mut h,
            &mut vm,
            &Method::new(storage_source, "id", "()Lnet/minecraft/resources/Identifier;"),
            storage,
            &[],
        )
        .unwrap()
        .unwrap();
        assert_eq!(vm.text(got_id).unwrap(), "ns:id");
        let nbt_method = Method::new(
            owner,
            "nbt",
            "(Lnet/minecraft/util/CompilableString;ZZLjava/util/Optional;Lnet/minecraft/network/chat/contents/data/DataSource;)Lnet/minecraft/network/chat/MutableComponent;",
        );
        let nbt_component = |vm: &mut Vm,
                              h: &mut Host,
                              path: Value,
                              interpret: Value,
                              plain: Value,
                              separator: Value,
                              source: Value| {
            super::game::binding(
                h,
                vm,
                &nbt_method,
                Null,
                &[path, interpret, plain, separator, source],
            )
            .unwrap()
            .unwrap()
        };
        for (label, interpret, plain, separator, source, hex) in [
            (
                "nbt_entity",
                I(0),
                I(0),
                empty_optional,
                entity,
                "0a0800036e62740003666f6f080006656e746974790002407300",
            ),
            (
                "nbt_block",
                I(0),
                I(0),
                empty_optional,
                block,
                "0a0800036e62740003666f6f080005626c6f636b0005302030203000",
            ),
            (
                "nbt_storage",
                I(0),
                I(0),
                empty_optional,
                storage,
                "0a0800036e62740003666f6f08000773746f7261676500056e733a696400",
            ),
            (
                "nbt_interpret",
                I(1),
                I(0),
                empty_optional,
                entity,
                "0a0800036e62740003666f6f010009696e7465727072657401080006656e746974790002407300",
            ),
            (
                "nbt_plain",
                I(0),
                I(1),
                empty_optional,
                entity,
                "0a0800036e62740003666f6f010005706c61696e01080006656e746974790002407300",
            ),
            (
                "nbt_separator",
                I(0),
                I(0),
                some_optional,
                entity,
                "0a0800036e62740003666f6f080009736570617261746f7200022c20080006656e746974790002407300",
            ),
        ] {
            let component = nbt_component(&mut vm, &mut h, path, interpret, plain, separator, source);
            assert_eq!(vm.text(component).unwrap(), "foo", "{label} text");
            assert_component_encoded(&mut vm, &mut h, codec, component, hex, true);
        }

        let foo = vm.string("foo").unwrap();
        let nbt_path = super::game::binding(
            &mut h,
            &mut vm,
            &Method::new(
                nbt_path_owner,
                "of",
                "(Ljava/lang/String;)Lnet/minecraft/commands/arguments/NbtPathArgument$NbtPath;",
            ),
            Null,
            &[foo],
        )
        .unwrap()
        .unwrap();
        assert_eq!(vm.text(nbt_path).unwrap(), "foo");
        for name in ["asString", "toString"] {
            let text = super::game::binding(
                &mut h,
                &mut vm,
                &Method::new(nbt_path_owner, name, "()Ljava/lang/String;"),
                nbt_path,
                &[],
            )
            .unwrap()
            .unwrap();
            assert_eq!(vm.text(text).unwrap(), "foo");
        }
    }

    #[test]
    fn failed_encoding_cannot_leak_a_partially_encoded_batch() {
        let mut rt = Runtime {
            vm: Vm::new(Default::default(), Default::default()),
            host: Host::default(),
        };
        let code = rt.vm.intern(STREAM, "VAR_INT").unwrap();
        rt.host.outgoing.insert("test:send".into(), code);
        rt.host
            .game
            .sent
            .extend([("test:send".into(), I(4)), ("test:unknown".into(), I(9))]);
        assert!(rt.take_outgoing(&()).is_err());
        assert!(rt.take_outgoing(&()).unwrap().is_empty());
        rt.host.game.sent.push(("test:send".into(), I(5)));
        rt.abort_event();
        assert!(rt.take_outgoing(&()).unwrap().is_empty());
    }
}
