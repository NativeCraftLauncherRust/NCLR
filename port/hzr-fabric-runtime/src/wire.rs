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
            let count = u16::from_be_bytes(take(src)?) as usize;
            let bytes = src.split_off(..count).ok_or("truncated nbt string")?;
            let text = std::str::from_utf8(bytes).map_err(|_| "invalid nbt string")?;
            let value = vm.string(text)?;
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
                let name_len = u16::from_be_bytes(take(src)?) as usize;
                if name_len > 1024 {
                    return Err("nbt key length".into());
                }
                let name_bytes = src.split_off(..name_len).ok_or("truncated nbt key")?;
                let name = std::str::from_utf8(name_bytes).map_err(|_| "invalid nbt key")?;
                let value = nbt_read_payload(vm, h, src, child_kind, depth + 1)?;
                crate::tag::put(vm, compound, name, value)?;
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
    let name_len = u16::from_be_bytes(take(src)?) as usize;
    if name_len > 1024 {
        return Err("nbt root name length".into());
    }
    let _ = src.split_off(..name_len).ok_or("truncated nbt root name")?;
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
            let bytes = text.as_bytes();
            if bytes.len() > u16::MAX as usize {
                return Err("nbt string length".into());
            }
            out.extend((bytes.len() as u16).to_be_bytes());
            out.extend_from_slice(bytes);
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
                let key_bytes = key.as_bytes();
                if key_bytes.len() > u16::MAX as usize {
                    return Err("nbt key length".into());
                }
                out.push(child_kind);
                out.extend((key_bytes.len() as u16).to_be_bytes());
                out.extend_from_slice(key_bytes);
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
    out.extend_from_slice(&0u16.to_be_bytes());
    nbt_write_payload(vm, tag, out, 0)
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
            let entries = crate::tag::entries(vm, tag)?
                .map(|(key, value)| (key.to_owned(), value))
                .collect::<Vec<_>>();
            if let Some((_, value)) = entries.iter().find(|(key, _)| key == "text") {
                nbt_component_text(vm, *value, depth + 1)?
            } else if let Some((_, value)) = entries.iter().find(|(key, _)| key == "translate") {
                nbt_component_text(vm, *value, depth + 1)?
            } else {
                String::new()
            }
        }
        _ => String::new(),
    })
}

fn nbt_component(vm: &mut Vm, tag: Value) -> Result<Value> {
    let text = nbt_component_text(vm, tag, 0)?;
    vm.named("net/minecraft/network/chat/MutableComponent", &text)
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
    if name == "OPTIONAL_NBT" || name == "OPTIONAL_COMPOUND_TAG" {
        let optional = vm.alloc("java/util/Optional")?;
        if boolean(src)? {
            let (kind, tag) = nbt_read_root(vm, h, src)?;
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
        return nbt_component(vm, tag);
    }
    if name == "OPTIONAL_COMPONENT" {
        let optional = vm.alloc("java/util/Optional")?;
        if boolean(src)? {
            let (_, tag) = nbt_read_root(vm, h, src)?;
            let component = nbt_component(vm, tag)?;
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
            i32::from_be_bytes(take(src)?)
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
        if count > 1024 {
            return Err("bit set length".into());
        }
        let mut bits = Vec::new();
        for word in 0..count {
            let value = u64::from_be_bytes(take(src)?);
            for bit in 0..64 {
                if value & (1u64 << bit) != 0 {
                    bits.push(I((word * 64 + bit) as i32));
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
    if name == "OPTIONAL_NBT" || name == "OPTIONAL_COMPOUND_TAG" || name == "OPTIONAL_COMPONENT" {
        let some = vm.obj(x)?.get("#some");
        out.push(some.is_some() as u8);
        if let Some(value) = some {
            if name == "OPTIONAL_COMPONENT" {
                let text = vm.text(value)?.to_owned();
                let raw = vm.string(&text)?;
                let tag = crate::tag::make(vm, 8, raw)?;
                nbt_write_root(vm, tag, out)?;
            } else {
                if name == "OPTIONAL_COMPOUND_TAG" && crate::tag::kind(vm, value)? != 10 {
                    return Err("expected nbt compound".into());
                }
                nbt_write_root(vm, value, out)?;
            }
        }
        return Ok(());
    }
    if name == "OPTIONAL_INT" || name == "OPTIONAL_VAR_INT" {
        let value = vm.obj(x)?.get("#value");
        match value {
            Some(value) => var(out, (value.int()? as i64 + 1) as u64),
            None => var(out, 0),
        }
        return Ok(());
    }
    if name == "COMPONENT" {
        let text = vm.text(x)?.to_owned();
        let raw = vm.string(&text)?;
        let tag = crate::tag::make(vm, 8, raw)?;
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
        let packed = (value * 256.0 / 360.0).round() as i8;
        out.push(packed as u8);
        return Ok(());
    }
    if matches!(name, "RGB_COLOR" | "CONTAINER_ID" | "SYNC_ID") {
        let value = vm.obj(x)?.get("#value").unwrap_or(x).int()?;
        if name == "RGB_COLOR" {
            out.extend(value.to_be_bytes());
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
        let words = bits.last().map_or(0, |bit| (*bit as usize) / 64 + 1);
        if words > 1024 {
            return Err("bit set length".into());
        }
        var(out, words as u64);
        for word in 0..words {
            let mut value = 0u64;
            for bit in 0..64 {
                if bits.binary_search(&((word * 64 + bit) as i32)).is_ok() {
                    value |= 1u64 << bit;
                }
            }
            out.extend_from_slice(&value.to_be_bytes());
        }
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
                vec![2, 0, 0, 0, 0, 0, 0, 0, 9, 0, 0, 0, 0, 0, 0, 0, 1],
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
        assert_eq!(bytes, [0, 0x11, 0x22, 0x33]);
        let decoded = decode(&mut vm, &mut h, codec, &bytes, &()).unwrap();
        assert_eq!(vm.obj(decoded).unwrap().get("#value"), Some(I(0x112233)));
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
            &[2, 0, 0, 0, 0, 0, 0, 0, 9, 0, 0, 0, 0, 0, 0, 0, 1],
        );
        let optional_int = vm.alloc("java/util/OptionalInt").unwrap();
        vm.set(optional_int, "#value", I(7)).unwrap();
        check_vector(&mut vm, &mut h, "OPTIONAL_INT", optional_int, &[8]);
        let empty_int = vm.alloc("java/util/OptionalInt").unwrap();
        check_vector(&mut vm, &mut h, "OPTIONAL_INT", empty_int, &[0]);
        let rotation = boxed(&mut vm, "java/lang/Float", F(90.0));
        check_vector(&mut vm, &mut h, "ROTATION_BYTE", rotation, &[64]);
        let color = boxed(&mut vm, "java/lang/Integer", I(0x112233));
        check_vector(&mut vm, &mut h, "RGB_COLOR", color, &[0, 0x11, 0x22, 0x33]);
        let long_array = vm.sequence("[J", &[J(1), J(-2)]).unwrap();
        let mut long_bytes = vec![2];
        long_bytes.extend_from_slice(&1i64.to_be_bytes());
        long_bytes.extend_from_slice(&(-2i64).to_be_bytes());
        check_vector(&mut vm, &mut h, "LONG_ARRAY", long_array, &long_bytes);

        let compound = crate::tag::make(&mut vm, 10, Null).unwrap();
        let text = vm.string("hello").unwrap();
        let tag = crate::tag::make(&mut vm, 8, text).unwrap();
        crate::tag::put(&mut vm, compound, "text", tag).unwrap();
        let compound_bytes = vec![10, 0, 0, 8, 0, 4, b't', b'e', b'x', b't', 0, 5, b'h', b'e', b'l', b'l', b'o', 0];
        check_vector(&mut vm, &mut h, "NBT_COMPOUND", compound, &compound_bytes);
        let element_text = vm.string("hello").unwrap();
        let element = crate::tag::make(&mut vm, 8, element_text).unwrap();
        check_vector(&mut vm, &mut h, "NBT_ELEMENT", element, &[8, 0, 0, 0, 5, b'h', b'e', b'l', b'l', b'o']);
        let optional = vm.alloc("java/util/Optional").unwrap();
        vm.set(optional, "#some", compound).unwrap();
        let mut optional_bytes = vec![1];
        optional_bytes.extend_from_slice(&compound_bytes);
        check_vector(&mut vm, &mut h, "OPTIONAL_NBT", optional, &optional_bytes);
        let component = vm.named("net/minecraft/network/chat/MutableComponent", "hi").unwrap();
        check_vector(&mut vm, &mut h, "COMPONENT", component, &[8, 0, 0, 0, 2, b'h', b'i']);
        let optional_component = vm.alloc("java/util/Optional").unwrap();
        vm.set(optional_component, "#some", component).unwrap();
        check_vector(&mut vm, &mut h, "OPTIONAL_COMPONENT", optional_component, &[1, 8, 0, 0, 0, 2, b'h', b'i']);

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
        assert_eq!(&bytes[1..3], &[0, 0]);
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
        assert_eq!(optional_bytes[0], 1);
        let decoded = decode(&mut vm, &mut h, optional_codec, &optional_bytes, &()).unwrap();
        assert!(vm.obj(decoded).unwrap().get("#some").is_some());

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
