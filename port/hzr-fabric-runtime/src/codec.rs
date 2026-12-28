use super::*;
const STREAM: &str = "net/minecraft/network/codec/StreamCodec";
const BYTEBUF: &str = "net/minecraft/network/codec/ByteBufCodecs";
const OP: &str = "net/minecraft/network/codec/StreamCodec$CodecOperation";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum Codec {
    Scalar(String),
    List(Box<Codec>),
    Optional(Box<Codec>),
    Record(Vec<Codec>),
    Unit,
}
impl Codec {
    pub fn read(vm: &Vm, v: Value) -> Result<Self> {
        fn walk(vm: &Vm, v: Value, depth: usize, left: &mut usize) -> Result<Codec> {
            if depth > 16 || *left == 0 {
                return Err("codec size".into());
            }
            *left -= 1;
            let obj = vm.obj(v)?;
            if obj.class != STREAM {
                return Err("expected stream codec".into());
            }
            let parts = &obj.elements;
            let mut child = |x| walk(vm, x, depth + 1, left);
            Ok(match obj.text.as_str() {
                "composite" if parts.len() % 2 == 1 => Codec::Record(
                    parts
                        .chunks_exact(2)
                        .map(|pair| child(pair[0]))
                        .collect::<Result<_>>()?,
                ),
                "map" if !parts.is_empty() => child(parts[0])?,
                "list" if !parts.is_empty() => Codec::List(Box::new(child(parts[0])?)),
                "optional" if !parts.is_empty() => Codec::Optional(Box::new(child(parts[0])?)),
                "unit" => Codec::Unit,
                s if !s.is_empty() && parts.is_empty() => Codec::Scalar(s.into()),
                _ => return Err("invalid codec".into()),
            })
        }
        walk(vm, v, 0, &mut 128)
    }
}

pub fn field(vm: &mut Vm, m: &Method) -> Result<Option<Value>> {
    if m.desc == "Lcom/mojang/serialization/MapCodec;" && m.owner.starts_with("net/minecraft/") {
        return Ok(Some(vm.intern(
            "com/mojang/serialization/MapCodec",
            &format!("{}.{}", m.owner, m.name),
        )?));
    }
    if m.desc == "Lcom/mojang/serialization/Codec;" && m.owner.starts_with("net/minecraft/") {
        return Ok(Some(vm.intern(
            "com/mojang/serialization/Codec",
            &format!("{}.{}", m.owner, m.name),
        )?));
    }
    if m.desc != "Lnet/minecraft/network/codec/StreamCodec;" {
        return Ok(None);
    }
    let tag = match (m.owner.as_str(), m.name.as_str()) {
        (BYTEBUF, s) => s,
        ("net/minecraft/core/BlockPos", "STREAM_CODEC") => "BLOCK_POS",
        ("net/minecraft/world/item/ItemStack", "OPTIONAL_STREAM_CODEC") => "OPTIONAL_ITEM_STACK",
        ("net/minecraft/world/item/ItemStack", "STREAM_CODEC") => "ITEM_STACK",
        ("net/minecraft/world/item/Item", "STREAM_CODEC") => "ITEM",
        ("net/minecraft/core/component/TypedDataComponent", "STREAM_CODEC") => "TYPED_COMPONENT",
        ("net/minecraft/resources/Identifier", "STREAM_CODEC") => "IDENTIFIER",
        (
            "net/minecraft/network/chat/ComponentSerialization",
            "STREAM_CODEC" | "TRUSTED_STREAM_CODEC" | "TRUSTED_CONTEXT_FREE_STREAM_CODEC",
        ) => "COMPONENT",
        (
            "net/minecraft/network/chat/ComponentSerialization",
            "OPTIONAL_STREAM_CODEC" | "TRUSTED_OPTIONAL_STREAM_CODEC",
        ) => "OPTIONAL_COMPONENT",
        _ if m.owner.starts_with("net/minecraft/") => {
            return Ok(Some(vm.intern(STREAM, &format!("{}.{}", m.owner, m.name))?));
        }
        _ => return Ok(None),
    };
    Ok(Some(vm.intern(STREAM, tag)?))
}
fn codec(vm: &mut Vm, name: &str, parts: &[Value]) -> Result<Value> {
    let obj = vm.sequence(STREAM, parts)?;
    vm.obj_mut(obj)?.text = name.to_owned();
    Ok(obj)
}
pub fn binding(vm: &mut Vm, m: &Method, o: Value, a: &[Value]) -> Result<Option<Value>> {
    let v = match (m.owner.as_str(), m.name.as_str(), a) {
        (STREAM, "unit", [_]) => codec(vm, "unit", a)?,
        (STREAM, "composite", args) if args.len() % 2 == 1 && args.len() <= 33 => {
            codec(vm, "composite", a)?
        }
        (STREAM, "map", [to, from]) => codec(vm, "map", &[o, *to, *from])?,
        (STREAM, "apply", [op]) if vm.kind(*op)? == OP => {
            let v = codec(vm, &vm.text(*op)?.to_owned(), &[o])?;
            if let Some(max) = vm.obj(*op)?.get("#max") {
                vm.set(v, "#max", max)?;
            }
            v
        }
        (STREAM, "cast", []) => o,
        (BYTEBUF, "list", [I(max)]) if *max > 0 => {
            let op = vm.named(OP, "list")?;
            vm.set(op, "#max", I(*max))?;
            op
        }
        (BYTEBUF, "list", []) => vm.intern(OP, "list")?,
        (BYTEBUF, "optional", [inner]) => codec(vm, "optional", &[*inner])?,
        (BYTEBUF, "stringUtf8", [I(max)]) if *max > 0 => {
            vm.intern(STREAM, &format!("STRING_UTF8/{max}"))?
        }
        (BYTEBUF, name, _) if m.desc.ends_with("Lnet/minecraft/network/codec/StreamCodec;") => {
            vm.intern(STREAM, &format!("BYTEBUF_{name}"))?
        }
        (STREAM, "of" | "ofMember", _) => codec(vm, "of", a)?,
        _ => return Ok(None),
    };
    Ok(Some(v))
}
