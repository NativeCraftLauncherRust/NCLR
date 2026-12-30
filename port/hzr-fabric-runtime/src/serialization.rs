//! Executable Mojang Codec / DynamicOps support for mod callbacks.
use super::*;
use crate::gson::{json_value, json_vm};
use crate::tag;
use serde_json::Value as Json;

const CODEC: &str = "com/mojang/serialization/Codec";
const MAP_CODEC: &str = "com/mojang/serialization/MapCodec";
const PRIMITIVE: &str = "com/mojang/serialization/codecs/PrimitiveCodec";
const DATA_RESULT: &str = "com/mojang/serialization/DataResult";
const DATA_ERROR: &str = "com/mojang/serialization/DataResult$Error";
const DATA_SUCCESS: &str = "com/mojang/serialization/DataResult$Success";
const LIFECYCLE: &str = "com/mojang/serialization/Lifecycle";
const JSON_OPS: &str = "com/mojang/serialization/JsonOps";
const NBT_OPS: &str = "net/minecraft/nbt/NbtOps";
const JAVA_OPS: &str = "com/mojang/serialization/JavaOps";
const NULL_OPS: &str = "net/minecraft/util/NullOps";
const REGISTRY_OPS: &str = "net/minecraft/resources/RegistryOps";
const DELEGATING_OPS: &str = "net/minecraft/resources/DelegatingOps";
const MAP_LIKE: &str = "com/mojang/serialization/MapLike";
const KEYABLE: &str = "com/mojang/serialization/Keyable";
const RECORD_BUILDER: &str = "com/mojang/serialization/RecordBuilder";
const LIST_BUILDER: &str = "com/mojang/serialization/ListBuilder";
const RECORD: &str = "com/mojang/serialization/codecs/RecordCodecBuilder";
const RECORD_INSTANCE: &str = "com/mojang/serialization/codecs/RecordCodecBuilder$Instance";
const RECORD_GROUP: &str = "com/mojang/serialization/codecs/RecordCodecBuilder$Group";
const PRODUCTS: &str = "com/mojang/datafixers/Products";
const PAIR: &str = "com/mojang/datafixers/util/Pair";
const EITHER: &str = "com/mojang/datafixers/util/Either";
const DYNAMIC: &str = "com/mojang/serialization/Dynamic";
const OPTIONAL: &str = "java/util/Optional";
const COMPILABLE: &str = "net/minecraft/util/CompilableString";
const ID: &str = "net/minecraft/resources/Identifier";
const NBT_PATH: &str = "net/minecraft/commands/arguments/NbtPathArgument$NbtPath";
const UNBOUNDED_MAP_CODEC: &str = "com/mojang/serialization/codecs/UnboundedMapCodec";
const SIMPLE_MAP_CODEC: &str = "com/mojang/serialization/codecs/SimpleMapCodec";
const OPTIONAL_DYNAMIC: &str = "com/mojang/serialization/OptionalDynamic";
const DYNAMIC_LIKE: &str = "com/mojang/serialization/DynamicLike";
const NATIVE_FN: &str = "hzr/serialization/NativeFunction";
const MAX_DEPTH: u8 = 32;
const MAX_ITEMS: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum OpsKind {
    Json,
    Nbt,
    Java,
    Null,
}

#[derive(Clone, Copy, Debug)]
enum Num {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
}

impl Num {
    fn as_f64(self) -> f64 {
        match self {
            Num::Byte(v) => f64::from(v),
            Num::Short(v) => f64::from(v),
            Num::Int(v) => f64::from(v),
            Num::Long(v) => v as f64,
            Num::Float(v) => f64::from(v),
            Num::Double(v) => v,
        }
    }
    fn as_i64(self) -> Option<i64> {
        match self {
            Num::Byte(v) => Some(i64::from(v)),
            Num::Short(v) => Some(i64::from(v)),
            Num::Int(v) => Some(i64::from(v)),
            Num::Long(v) => Some(v),
            Num::Float(v) if v.fract() == 0.0 => Some(v as i64),
            Num::Double(v) if v.fract() == 0.0 => Some(v as i64),
            _ => None,
        }
    }
    fn boxed(self, vm: &mut Vm) -> Result<Value> {
        let (class, raw) = match self {
            Num::Byte(v) => ("java/lang/Byte", I(i32::from(v))),
            Num::Short(v) => ("java/lang/Short", I(i32::from(v))),
            Num::Int(v) => ("java/lang/Integer", I(v)),
            Num::Long(v) => ("java/lang/Long", J(v)),
            Num::Float(v) => ("java/lang/Float", F(v)),
            Num::Double(v) => ("java/lang/Double", D(v)),
        };
        boxed(vm, class, raw)
    }
}

#[derive(Clone, Debug)]
enum Outcome {
    Success(Value),
    Partial(Value, String),
    Error(String),
}

impl Outcome {
    fn err(message: impl Into<String>) -> Self {
        Outcome::Error(message.into())
    }
}

#[derive(Clone, Debug)]
enum MapOutcome {
    Success(Vec<(Value, Value)>),
    Partial(Vec<(Value, Value)>, String),
    Error(String),
}

impl MapOutcome {
    fn err(message: impl Into<String>) -> Self {
        MapOutcome::Error(message.into())
    }
}

fn boxed(vm: &mut Vm, class: &str, raw: Value) -> Result<Value> {
    let value = vm.alloc(class)?;
    vm.set(value, "#value", raw)?;
    Ok(value)
}

fn value_bool(vm: &Vm, value: Value) -> Result<Option<bool>> {
    match value {
        I(v) => Ok(Some(v != 0)),
        J(v) => Ok(Some(v != 0)),
        Ref(_) => {
            let class = vm.kind(value)?;
            if class == "java/lang/Boolean" {
                let Some(inner) = vm.obj(value)?.get("#value") else {
                    return Ok(None);
                };
                return value_bool(vm, inner);
            }
            Ok(None)
        }
        _ => Ok(None),
    }
}

fn value_num(vm: &Vm, value: Value) -> Result<Option<Num>> {
    match value {
        I(v) => Ok(Some(Num::Int(v))),
        J(v) => Ok(Some(Num::Long(v))),
        F(v) => Ok(Some(Num::Float(v))),
        D(v) => Ok(Some(Num::Double(v))),
        Ref(_) => {
            let class = vm.kind(value)?.to_owned();
            if class == "com/google/gson/JsonPrimitive" {
                let text = vm.text(value).unwrap_or("");
                if let Ok(v) = text.parse::<i64>() {
                    return Ok(Some(if i32::try_from(v).is_ok() {
                        Num::Int(v as i32)
                    } else {
                        Num::Long(v)
                    }));
                }
                if let Ok(v) = text.parse::<f64>() {
                    return Ok(Some(Num::Double(v)));
                }
                return Ok(None);
            }
            let Some(raw) = vm.obj(value)?.get("#value") else {
                return Ok(None);
            };
            match class.as_str() {
                "java/lang/Byte" => Ok(Some(Num::Byte(raw.int()? as i8))),
                "java/lang/Short" => Ok(Some(Num::Short(raw.int()? as i16))),
                "java/lang/Integer" => Ok(Some(Num::Int(raw.int()?))),
                "java/lang/Long" => Ok(Some(Num::Long(raw.long()?))),
                "java/lang/Float" => Ok(Some(Num::Float(raw.float()?))),
                "java/lang/Double" => Ok(Some(Num::Double(raw.double()?))),
                _ => Ok(None),
            }
        }
        _ => Ok(None),
    }
}

fn json_num(json: &Json) -> Result<Option<Num>> {
    match json {
        Json::Number(number) => {
            if let Some(value) = number.as_i64() {
                if i32::try_from(value).is_ok() {
                    Ok(Some(Num::Int(value as i32)))
                } else {
                    Ok(Some(Num::Long(value)))
                }
            } else if let Some(value) = number.as_u64() {
                if i32::try_from(value).is_ok() {
                    Ok(Some(Num::Int(value as i32)))
                } else {
                    Ok(Some(Num::Long(value as i64)))
                }
            } else {
                Ok(number.as_f64().map(Num::Double))
            }
        }
        _ => Ok(None),
    }
}

fn value_string(vm: &Vm, value: Value) -> Result<Option<String>> {
    if value == Null {
        return Ok(None);
    }
    if matches!(value, Ref(_)) && vm.kind(value)? == "java/lang/String" {
        return Ok(Some(vm.text(value)?.to_owned()));
    }
    Ok(None)
}

fn ops_info(vm: &Vm, ops: Value) -> Result<(OpsKind, bool)> {
    let mut current = ops;
    for _ in 0..8 {
        if current == Null {
            return Err("missing dynamic ops".into());
        }
        let class = vm.kind(current)?.to_owned();
        match class.as_str() {
            JSON_OPS => {
                let compressed = vm
                    .obj(current)?
                    .get("#compressed")
                    .is_some_and(|v| v.int().unwrap_or(0) != 0)
                    || vm.text(current).ok() == Some("COMPRESSED");
                return Ok((OpsKind::Json, compressed));
            }
            NBT_OPS => return Ok((OpsKind::Nbt, false)),
            JAVA_OPS => return Ok((OpsKind::Java, false)),
            NULL_OPS => return Ok((OpsKind::Null, false)),
            REGISTRY_OPS | DELEGATING_OPS => {
                let delegate = vm
                    .obj(current)?
                    .get("#delegate")
                    .ok_or("missing dynamic ops delegate")?;
                current = delegate;
            }
            _ => {
                if let Some(delegate) = vm.obj(current).ok().and_then(|o| o.get("#delegate")) {
                    current = delegate;
                } else {
                    return Err(Error::new(format!("unsupported dynamic ops {class}")));
                }
            }
        }
    }
    Err("dynamic ops wrapper depth".into())
}

fn json_ops_value(vm: &mut Vm, compressed: bool) -> Result<Value> {
    let ops = vm.intern(JSON_OPS, if compressed { "COMPRESSED" } else { "INSTANCE" })?;
    vm.set(ops, "#compressed", I(compressed as i32))?;
    Ok(ops)
}
fn nbt_ops_value(vm: &mut Vm) -> Result<Value> {
    vm.intern(NBT_OPS, "INSTANCE")
}
fn java_ops_value(vm: &mut Vm) -> Result<Value> {
    vm.intern(JAVA_OPS, "INSTANCE")
}
fn null_ops_value(vm: &mut Vm) -> Result<Value> {
    vm.intern(NULL_OPS, "INSTANCE")
}

fn ops_empty(vm: &mut Vm, ops: Value) -> Result<Value> {
    match ops_info(vm, ops)?.0 {
        OpsKind::Json => json_vm(vm, &Json::Null),
        OpsKind::Nbt => tag::make(vm, 0, Null),
        OpsKind::Java | OpsKind::Null => Ok(Null),
    }
}

fn ops_empty_map(vm: &mut Vm, ops: Value) -> Result<Value> {
    match ops_info(vm, ops)?.0 {
        OpsKind::Json => json_vm(vm, &Json::Object(serde_json::Map::new())),
        OpsKind::Nbt => tag::make(vm, 10, Null),
        OpsKind::Java => vm.sequence("java/util/LinkedHashMap", &[]),
        OpsKind::Null => Ok(Null),
    }
}

fn ops_empty_list(vm: &mut Vm, ops: Value) -> Result<Value> {
    match ops_info(vm, ops)?.0 {
        OpsKind::Json => json_vm(vm, &Json::Array(Vec::new())),
        OpsKind::Nbt => {
            let raw = vm.sequence("java/util/List", &[])?;
            tag::make(vm, 9, raw)
        }
        OpsKind::Java => vm.sequence("java/util/ArrayList", &[]),
        OpsKind::Null => Ok(Null),
    }
}

fn ops_create_string(vm: &mut Vm, ops: Value, text: &str) -> Result<Value> {
    match ops_info(vm, ops)?.0 {
        OpsKind::Json => json_vm(vm, &Json::String(text.to_owned())),
        OpsKind::Nbt => {
            let raw = vm.string(text)?;
            tag::make(vm, 8, raw)
        }
        OpsKind::Java => vm.string(text),
        OpsKind::Null => Ok(Null),
    }
}

fn ops_create_bool(vm: &mut Vm, ops: Value, value: bool) -> Result<Value> {
    match ops_info(vm, ops)?.0 {
        OpsKind::Json => json_vm(vm, &Json::Bool(value)),
        OpsKind::Nbt => tag::make(vm, 1, I(value as i32)),
        OpsKind::Java => boxed(vm, "java/lang/Boolean", I(value as i32)),
        OpsKind::Null => Ok(Null),
    }
}

fn ops_create_num(vm: &mut Vm, ops: Value, num: Num) -> Result<Value> {
    match ops_info(vm, ops)?.0 {
        OpsKind::Json => {
            let json = match num {
                Num::Byte(v) => Json::Number(serde_json::Number::from(v)),
                Num::Short(v) => Json::Number(serde_json::Number::from(v)),
                Num::Int(v) => Json::Number(serde_json::Number::from(v)),
                Num::Long(v) => Json::Number(serde_json::Number::from(v)),
                Num::Float(v) => serde_json::Number::from_f64(f64::from(v))
                    .map(Json::Number)
                    .unwrap_or(Json::Null),
                Num::Double(v) => serde_json::Number::from_f64(v)
                    .map(Json::Number)
                    .unwrap_or(Json::Null),
            };
            json_vm(vm, &json)
        }
        OpsKind::Nbt => {
            let (kind, raw) = match num {
                Num::Byte(v) => (1, I(i32::from(v))),
                Num::Short(v) => (2, I(i32::from(v))),
                Num::Int(v) => (3, I(v)),
                Num::Long(v) => (4, J(v)),
                Num::Float(v) => (5, F(v)),
                Num::Double(v) => (6, D(v)),
            };
            tag::make(vm, kind, raw)
        }
        OpsKind::Java => num.boxed(vm),
        OpsKind::Null => Ok(Null),
    }
}

fn ops_get_number(vm: &mut Vm, ops: Value, value: Value) -> Result<Option<Num>> {
    let (kind, compressed) = ops_info(vm, ops)?;
    match kind {
        OpsKind::Json => {
            if value == Null {
                return Ok(None);
            }
            let class = vm.kind(value)?;
            if !class.starts_with("com/google/gson/Json") {
                return Ok(None);
            }
            let json = json_value(vm, value)?;
            if let Some(num) = json_num(&json)? {
                return Ok(Some(num));
            }
            if compressed
                && let Json::String(text) = json
                && let Ok(value) = text.parse::<i32>()
            {
                return Ok(Some(Num::Int(value)));
            }
            Ok(None)
        }
        OpsKind::Nbt => {
            let kind = tag::kind(vm, value)?;
            Ok(match kind {
                1 => Some(Num::Byte(tag::raw(vm, value)?.int()? as i8)),
                2 => Some(Num::Short(tag::raw(vm, value)?.int()? as i16)),
                3 => Some(Num::Int(tag::raw(vm, value)?.int()?)),
                4 => Some(Num::Long(tag::raw(vm, value)?.long()?)),
                5 => Some(Num::Float(tag::raw(vm, value)?.float()?)),
                6 => Some(Num::Double(tag::raw(vm, value)?.double()?)),
                _ => None,
            })
        }
        OpsKind::Java => value_num(vm, value),
        OpsKind::Null => Ok(None),
    }
}

fn ops_get_bool(vm: &mut Vm, ops: Value, value: Value) -> Result<Option<bool>> {
    let (kind, _) = ops_info(vm, ops)?;
    match kind {
        OpsKind::Json => {
            if value == Null {
                return Ok(None);
            }
            let class = vm.kind(value)?;
            if !class.starts_with("com/google/gson/Json") {
                return Ok(None);
            }
            match json_value(vm, value)? {
                Json::Bool(value) => Ok(Some(value)),
                _ => Ok(None),
            }
        }
        OpsKind::Nbt => {
            if tag::kind(vm, value)? == 1 {
                Ok(Some(tag::raw(vm, value)?.int()? != 0))
            } else {
                Ok(None)
            }
        }
        OpsKind::Java => value_bool(vm, value),
        OpsKind::Null => Ok(None),
    }
}

fn ops_get_string(vm: &mut Vm, ops: Value, value: Value) -> Result<Option<String>> {
    let (kind, compressed) = ops_info(vm, ops)?;
    match kind {
        OpsKind::Json => {
            if value == Null {
                return Ok(None);
            }
            let class = vm.kind(value)?;
            if !class.starts_with("com/google/gson/Json") {
                return Ok(None);
            }
            match json_value(vm, value)? {
                Json::String(text) => Ok(Some(text)),
                Json::Number(number) if compressed => Ok(Some(number.to_string())),
                _ => Ok(None),
            }
        }
        OpsKind::Nbt => {
            if tag::kind(vm, value)? == 8 {
                Ok(Some(vm.text(tag::raw(vm, value)?)?.to_owned()))
            } else {
                Ok(None)
            }
        }
        OpsKind::Java => value_string(vm, value),
        OpsKind::Null => Ok(None),
    }
}

fn is_map_class(class: &str) -> bool {
    matches!(
        class,
        "java/util/Map"
            | "java/util/HashMap"
            | "java/util/LinkedHashMap"
            | "java/util/TreeMap"
            | "java/util/EnumMap"
            | "java/util/IdentityHashMap"
            | "java/util/WeakHashMap"
            | "java/util/concurrent/ConcurrentHashMap"
            | "com/google/common/collect/HashBiMap"
            | "com/google/common/collect/BiMap"
    )
}
fn is_list_class(class: &str) -> bool {
    matches!(
        class,
        "java/util/List"
            | "java/util/ArrayList"
            | "java/util/LinkedList"
            | "java/util/Set"
            | "java/util/HashSet"
            | "java/util/LinkedHashSet"
            | "java/util/Collection"
            | "java/util/Arrays$ArrayList"
            | "com/google/common/collect/ImmutableList"
            | "com/google/common/collect/ImmutableSet"
    )
}

fn ops_get_map(vm: &mut Vm, ops: Value, value: Value) -> Result<Option<Vec<(Value, Value)>>> {
    let (kind, _) = ops_info(vm, ops)?;
    match kind {
        OpsKind::Json => {
            if value == Null {
                return Ok(None);
            }
            let class = vm.kind(value)?;
            if !class.starts_with("com/google/gson/Json") {
                return Ok(None);
            }
            let Json::Object(map) = json_value(vm, value)? else {
                return Ok(None);
            };
            let mut entries = Vec::with_capacity(map.len());
            for (key, value) in map {
                let key = json_vm(vm, &Json::String(key))?;
                let value = json_vm(vm, &value)?;
                entries.push((key, value));
            }
            Ok(Some(entries))
        }
        OpsKind::Nbt => {
            if tag::kind(vm, value)? != 10 {
                return Ok(None);
            }
            let mut entries = Vec::new();
            let raw_entries = tag::entries(vm, value)?
                .map(|(key, value)| (key.to_owned(), value))
                .collect::<Vec<_>>();
            for (key, value) in raw_entries {
                let raw = vm.string(&key)?;
                let key = tag::make(vm, 8, raw)?;
                entries.push((key, value));
            }
            Ok(Some(entries))
        }
        OpsKind::Java => {
            if value == Null {
                return Ok(None);
            }
            let class = vm.kind(value)?;
            if !is_map_class(class) {
                return Ok(None);
            }
            let elements = vm.obj(value)?.elements.clone();
            let mut entries = Vec::with_capacity(elements.len() / 2);
            for pair in elements.chunks_exact(2) {
                entries.push((pair[0], pair[1]));
            }
            Ok(Some(entries))
        }
        OpsKind::Null => Ok(None),
    }
}

fn ops_get_list(vm: &mut Vm, ops: Value, value: Value) -> Result<Option<Vec<Value>>> {
    let (kind, _) = ops_info(vm, ops)?;
    match kind {
        OpsKind::Json => {
            if value == Null {
                return Ok(None);
            }
            let class = vm.kind(value)?;
            if !class.starts_with("com/google/gson/Json") {
                return Ok(None);
            }
            let Json::Array(items) = json_value(vm, value)? else {
                return Ok(None);
            };
            let mut values = Vec::with_capacity(items.len());
            for item in items {
                values.push(json_vm(vm, &item)?);
            }
            Ok(Some(values))
        }
        OpsKind::Nbt => {
            if tag::kind(vm, value)? != 9 {
                return Ok(None);
            }
            let raw = tag::raw(vm, value)?;
            Ok(Some(vm.obj(raw)?.elements.clone()))
        }
        OpsKind::Java => {
            if value == Null {
                return Ok(None);
            }
            let class = vm.kind(value)?;
            if is_list_class(class) || class.starts_with('[') {
                Ok(Some(vm.obj(value)?.elements.clone()))
            } else {
                Ok(None)
            }
        }
        OpsKind::Null => Ok(None),
    }
}

fn ops_get_field(vm: &mut Vm, ops: Value, value: Value, name: &str) -> Result<Option<Value>> {
    let Some(entries) = ops_get_map(vm, ops, value)? else {
        return Ok(None);
    };
    for (key, value) in entries {
        if ops_get_string(vm, ops, key)?.as_deref() == Some(name) {
            return Ok(Some(value));
        }
    }
    Ok(None)
}

fn ops_create_list(vm: &mut Vm, ops: Value, items: &[Value]) -> Result<Value> {
    if items.len() > MAX_ITEMS {
        return Err("list size".into());
    }
    match ops_info(vm, ops)?.0 {
        OpsKind::Json => {
            let mut json = Vec::with_capacity(items.len());
            for item in items {
                json.push(json_value(vm, *item)?);
            }
            json_vm(vm, &Json::Array(json))
        }
        OpsKind::Nbt => {
            let list = vm.sequence("java/util/List", items)?;
            tag::make(vm, 9, list)
        }
        OpsKind::Java => vm.sequence("java/util/ArrayList", items),
        OpsKind::Null => Ok(Null),
    }
}

fn ops_create_map(vm: &mut Vm, ops: Value, entries: &[(Value, Value)]) -> Result<Value> {
    if entries.len() > MAX_ITEMS {
        return Err("map size".into());
    }
    match ops_info(vm, ops)?.0 {
        OpsKind::Json => {
            let mut json = serde_json::Map::new();
            for (key, value) in entries {
                let Some(key) = ops_get_string(vm, ops, *key)? else {
                    return Err("map key must be a string".into());
                };
                json.insert(key, json_value(vm, *value)?);
            }
            json_vm(vm, &Json::Object(json))
        }
        OpsKind::Nbt => {
            let compound = tag::make(vm, 10, Null)?;
            for (key, value) in entries {
                let Some(key) = ops_get_string(vm, ops, *key)? else {
                    return Err("map key must be a string".into());
                };
                tag::put(vm, compound, &key, *value)?;
            }
            Ok(compound)
        }
        OpsKind::Java => {
            let mut elements = Vec::with_capacity(entries.len() * 2);
            for (key, value) in entries {
                elements.push(*key);
                elements.push(*value);
            }
            vm.sequence("java/util/LinkedHashMap", &elements)
        }
        OpsKind::Null => Ok(Null),
    }
}

fn ops_is_empty(vm: &mut Vm, ops: Value, value: Value) -> Result<bool> {
    Ok(match ops_info(vm, ops)?.0 {
        OpsKind::Json => {
            value != Null
                && vm.kind(value).ok().is_some_and(|c| c.starts_with("com/google/gson/Json"))
                && json_value(vm, value)? == Json::Null
        }
        OpsKind::Nbt => tag::kind(vm, value).ok() == Some(0),
        OpsKind::Java | OpsKind::Null => value == Null,
    })
}

fn ops_remove(vm: &mut Vm, ops: Value, value: Value, key: &str) -> Result<Value> {
    match ops_info(vm, ops)?.0 {
        OpsKind::Json => {
            if value == Null {
                return Ok(value);
            }
            let class = vm.kind(value)?;
            if !class.starts_with("com/google/gson/Json") {
                return Ok(value);
            }
            match json_value(vm, value)? {
                Json::Object(mut map) => {
                    map.remove(key);
                    json_vm(vm, &Json::Object(map))
                }
                _ => Ok(value),
            }
        }
        OpsKind::Nbt => {
            if tag::kind(vm, value).ok() != Some(10) {
                return Ok(value);
            }
            let compound = tag::make(vm, 10, Null)?;
            let raw_entries = tag::entries(vm, value)?
                .map(|(name, child)| (name.to_owned(), child))
                .collect::<Vec<_>>();
            for (name, child) in raw_entries {
                if name != key {
                    tag::put(vm, compound, &name, child)?;
                }
            }
            Ok(compound)
        }
        OpsKind::Java => {
            if value == Null || !is_map_class(vm.kind(value)?) {
                return Ok(value);
            }
            let elements = vm.obj(value)?.elements.clone();
            let mut kept = Vec::new();
            for pair in elements.chunks_exact(2) {
                if value_string(vm, pair[0])?.as_deref() != Some(key) {
                    kept.push(pair[0]);
                    kept.push(pair[1]);
                }
            }
            vm.sequence("java/util/LinkedHashMap", &kept)
        }
        OpsKind::Null => Ok(value),
    }
}

fn ops_merge_to_list(
    vm: &mut Vm,
    ops: Value,
    prefix: Value,
    items: &[Value],
) -> Result<Outcome> {
    if ops_is_empty(vm, ops, prefix)? {
        return Ok(Outcome::Success(ops_create_list(vm, ops, items)?));
    }
    let Some(mut existing) = ops_get_list(vm, ops, prefix)? else {
        return Ok(Outcome::Partial(prefix, "Cannot append to non-list".into()));
    };
    if existing.len() + items.len() > MAX_ITEMS {
        return Ok(Outcome::Error("list size".into()));
    }
    existing.extend_from_slice(items);
    Ok(Outcome::Success(ops_create_list(vm, ops, &existing)?))
}

fn ops_merge_to_map(
    vm: &mut Vm,
    ops: Value,
    prefix: Value,
    additions: &[(Value, Value)],
) -> Result<Outcome> {
    let mut entries = if ops_is_empty(vm, ops, prefix)? {
        Vec::new()
    } else if let Some(existing) = ops_get_map(vm, ops, prefix)? {
        existing
    } else {
        return Ok(Outcome::Partial(prefix, "Cannot merge into non-map".into()));
    };
    for (key, value) in additions {
        let Some(name) = ops_get_string(vm, ops, *key)? else {
            return Ok(Outcome::Error("map key must be a string".into()));
        };
        if let Some(pos) = entries
            .iter()
            .position(|(existing, _)| ops_get_string(vm, ops, *existing).ok().flatten().as_deref() == Some(name.as_str()))
        {
            entries[pos].1 = *value;
        } else {
            if entries.len() >= MAX_ITEMS {
                return Ok(Outcome::Error("map size".into()));
            }
            entries.push((*key, *value));
        }
    }
    Ok(Outcome::Success(ops_create_map(vm, ops, &entries)?))
}

fn ops_convert(
    h: &mut Host,
    vm: &mut Vm,
    from: Value,
    to: Value,
    value: Value,
    depth: u8,
) -> Result<Value> {
    if depth > MAX_DEPTH {
        return Err("ops conversion depth".into());
    }
    let from_info = ops_info(vm, from)?;
    let to_info = ops_info(vm, to)?;
    if from_info.0 == OpsKind::Null || to_info.0 == OpsKind::Null {
        return Ok(ops_empty(vm, to)?);
    }
    if ops_is_empty(vm, from, value)? {
        return ops_empty(vm, to);
    }
    if let Some(text) = ops_get_string(vm, from, value)? {
        return ops_create_string(vm, to, &text);
    }
    if let Some(flag) = ops_get_bool(vm, from, value)? {
        return ops_create_bool(vm, to, flag);
    }
    if let Some(num) = ops_get_number(vm, from, value)? {
        return ops_create_num(vm, to, num);
    }
    if let Some(entries) = ops_get_map(vm, from, value)? {
        let mut converted = Vec::with_capacity(entries.len());
        for (key, child) in entries {
            let key = ops_convert(h, vm, from, to, key, depth + 1)?;
            let child = ops_convert(h, vm, from, to, child, depth + 1)?;
            converted.push((key, child));
        }
        return ops_create_map(vm, to, &converted);
    }
    if let Some(items) = ops_get_list(vm, from, value)? {
        let mut converted = Vec::with_capacity(items.len());
        for item in items {
            converted.push(ops_convert(h, vm, from, to, item, depth + 1)?);
        }
        return ops_create_list(vm, to, &converted);
    }
    Err("cannot convert dynamic value".into())
}

fn is_codec_class(class: &str) -> bool {
    matches!(class, CODEC | PRIMITIVE | UNBOUNDED_MAP_CODEC)
}

fn is_supplier_value(vm: &Vm, value: Value) -> bool {
    vm.obj(value)
        .ok()
        .and_then(|obj| obj.lambda.clone())
        .is_some_and(|lambda| lambda.instantiated.starts_with("()"))
}

fn call_supplier(h: &mut Host, vm: &mut Vm, value: Value) -> Result<Value> {
    vm.apply(h, value, &[])
}

pub(super) fn native_function(
    vm: &mut Vm,
    iface: &str,
    sam: &str,
    state: Value,
) -> Result<Value> {
    let (name, target_desc) = if iface.ends_with("Supplier") {
        ("get", sam.replacen('(', "(Lhzr/serialization/NativeFunction;", 1))
    } else if iface.ends_with("Consumer") {
        ("accept", sam.replacen('(', "(Lhzr/serialization/NativeFunction;", 1))
    } else {
        ("apply", sam.replacen('(', "(Lhzr/serialization/NativeFunction;", 1))
    };
    let object = vm.sequence(iface, &[state])?;
    vm.obj_mut(object)?.lambda = Some(hzr_java_runtime::Lambda {
        name: name.into(),
        kind: 6,
        target: Method::new(NATIVE_FN, "apply", &target_desc),
        sam: sam.into(),
        instantiated: sam.into(),
    });
    Ok(object)
}

fn decode_any(
    h: &mut Host,
    vm: &mut Vm,
    decoder: Value,
    ops: Value,
    input: Value,
) -> Result<Value> {
    if decoder == Null {
        return data_error(vm, "null decoder");
    }
    let class = vm.kind(decoder)?.to_owned();
    if is_codec_class(&class) {
        let outcome = decode_codec(h, vm, decoder, ops, input, 0)?;
        return outcome_to_result(vm, outcome);
    }
    if class == MAP_CODEC {
        let entries = if vm.kind(input).ok() == Some(MAP_LIKE) {
            map_like_entries(vm, input)?
        } else {
            ops_get_map(vm, ops, input)?.unwrap_or_default()
        };
        let outcome = map_decode(h, vm, decoder, ops, &entries, 0)?;
        return outcome_to_result(vm, outcome);
    }
    if vm.obj(decoder).ok().and_then(|obj| obj.lambda.clone()).is_some() {
        return vm.call(
            h,
            decoder,
            &Method::new(
                "com/mojang/serialization/Decoder",
                "decode",
                "(Lcom/mojang/serialization/DynamicOps;Ljava/lang/Object;)Lcom/mojang/serialization/DataResult;",
            ),
            &[ops, input],
        );
    }
    vm.call(
        h,
        decoder,
        &Method::new(
            "com/mojang/serialization/Decoder",
            "decode",
            "(Lcom/mojang/serialization/DynamicOps;Ljava/lang/Object;)Lcom/mojang/serialization/DataResult;",
        ),
        &[ops, input],
    )
}

fn encode_any(
    h: &mut Host,
    vm: &mut Vm,
    encoder: Value,
    ops: Value,
    value: Value,
) -> Result<Value> {
    if encoder == Null {
        return data_error(vm, "null encoder");
    }
    let class = vm.kind(encoder)?.to_owned();
    if is_codec_class(&class) {
        let outcome = encode_codec(h, vm, encoder, ops, value, 0)?;
        return outcome_to_result(vm, outcome);
    }
    if class == MAP_CODEC {
        return match map_encode(h, vm, encoder, ops, value, 0)? {
            MapOutcome::Success(entries) => {
                let map = ops_create_map(vm, ops, &entries)?;
                data_success(vm, map)
            }
            MapOutcome::Partial(entries, message) => {
                let map = ops_create_map(vm, ops, &entries)?;
                data_partial(vm, map, &message)
            }
            MapOutcome::Error(message) => data_error(vm, &message),
        };
    }
    let prefix = ops_empty(vm, ops)?;
    vm.call(
        h,
        encoder,
        &Method::new(
            "com/mojang/serialization/Encoder",
            "encode",
            "(Ljava/lang/Object;Lcom/mojang/serialization/DynamicOps;Ljava/lang/Object;)Lcom/mojang/serialization/DataResult;",
        ),
        &[value, ops, prefix],
    )
}

fn native_function_binding(
    h: &mut Host,
    vm: &mut Vm,
    m: &Method,
    a: &[Value],
) -> Result<Option<Value>> {
    if m.owner != NATIVE_FN || m.name != "apply" || a.is_empty() {
        return Ok(None);
    }
    let state = a[0];
    let args = &a[1..];
    let kind = vm
        .obj(state)?
        .get("#kind")
        .and_then(|value| vm.text(value).ok())
        .unwrap_or("")
        .to_owned();
    let value = match kind.as_str() {
        "const" => vm.obj(state)?.get("#value").unwrap_or(Null),
        "withEncoder" => {
            let ops = vm.obj(state)?.get("#ops").unwrap_or(Null);
            let encoder = vm.obj(state)?.get("#encoder").unwrap_or(Null);
            let input = args.first().copied().unwrap_or(Null);
            encode_any(h, vm, encoder, ops, input)?
        }
        "withDecoder" => {
            let ops = vm.obj(state)?.get("#ops").unwrap_or(Null);
            let decoder = vm.obj(state)?.get("#decoder").unwrap_or(Null);
            let input = args.first().copied().unwrap_or(Null);
            let result = decode_any(h, vm, decoder, ops, input)?;
            match result_to_outcome(h, vm, result)? {
                Outcome::Success(value) => {
                    let pair = if pair_parts(vm, value)?.is_some() {
                        value
                    } else {
                        let leftover = ops_empty(vm, ops)?;
                        pair_new(vm, value, leftover)?
                    };
                    data_success(vm, pair)?
                }
                Outcome::Partial(value, message) => {
                    let pair = if pair_parts(vm, value)?.is_some() {
                        value
                    } else {
                        let leftover = ops_empty(vm, ops)?;
                        pair_new(vm, value, leftover)?
                    };
                    data_partial(vm, pair, &message)?
                }
                Outcome::Error(message) => data_error(vm, &message)?,
            }
        }
        "withParser" => {
            let ops = vm.obj(state)?.get("#ops").unwrap_or(Null);
            let decoder = vm.obj(state)?.get("#decoder").unwrap_or(Null);
            let input = args.first().copied().unwrap_or(Null);
            let result = decode_any(h, vm, decoder, ops, input)?;
            match result_to_outcome(h, vm, result)? {
                Outcome::Success(value) => {
                    let parsed = pair_parts(vm, value)?.map(|(first, _)| first).unwrap_or(value);
                    data_success(vm, parsed)?
                }
                Outcome::Partial(value, message) => {
                    let parsed = pair_parts(vm, value)?.map(|(first, _)| first).unwrap_or(value);
                    data_partial(vm, parsed, &message)?
                }
                Outcome::Error(message) => data_error(vm, &message)?,
            }
        }
        "partialGet" => {
            let function = vm.obj(state)?.get("#function").unwrap_or(Null);
            let message = vm.obj(state)?.get("#message").unwrap_or(Null);
            let key = args.first().copied().unwrap_or(Null);
            let value = vm.apply(h, function, &[key])?;
            if value == Null {
                let text = error_text(h, vm, message)?;
                data_error(vm, &text)?
            } else {
                data_success(vm, value)?
            }
        }
        "checkRange" => {
            let min = vm.obj(state)?.get("#min").unwrap_or(Null);
            let max = vm.obj(state)?.get("#max").unwrap_or(Null);
            let value = args.first().copied().unwrap_or(Null);
            let (Some(num), Some(min), Some(max)) = (
                value_num(vm, value)?,
                value_num(vm, min)?,
                value_num(vm, max)?,
            ) else {
                return Err("checkRange requires numbers".into());
            };
            if num.as_f64() < min.as_f64() || num.as_f64() > max.as_f64() {
                data_error(vm, "Value out of range")?
            } else {
                data_success(vm, value)?
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(value))
}

fn data_success(vm: &mut Vm, value: Value) -> Result<Value> {
    let result = vm.alloc(DATA_SUCCESS)?;
    vm.set(result, "#value", value)?;
    Ok(result)
}
fn data_partial(vm: &mut Vm, value: Value, message: &str) -> Result<Value> {
    let result = vm.alloc(DATA_ERROR)?;
    vm.set(result, "#value", value)?;
    let error = vm.string(message)?;
    vm.set(result, "#error", error)?;
    vm.set(result, "#partial", I(1))?;
    Ok(result)
}
fn data_error(vm: &mut Vm, message: &str) -> Result<Value> {
    let result = vm.alloc(DATA_ERROR)?;
    let error = vm.string(message)?;
    vm.set(result, "#error", error)?;
    Ok(result)
}
fn data_error_value(vm: &mut Vm, message: Value) -> Result<Value> {
    let result = vm.alloc(DATA_ERROR)?;
    vm.set(result, "#error", message)?;
    Ok(result)
}
fn is_data_result_class(class: &str) -> bool {
    matches!(class, DATA_RESULT | DATA_SUCCESS | DATA_ERROR)
}
fn error_text(h: &mut Host, vm: &mut Vm, error: Value) -> Result<String> {
    if error == Null {
        return Ok("codec error".into());
    }
    if vm.kind(error).ok() == Some("java/lang/String") {
        return Ok(vm.text(error)?.to_owned());
    }
    if vm
        .obj(error)
        .ok()
        .and_then(|obj| obj.lambda.clone())
        .is_some()
    {
        let value = vm.apply(h, error, &[])?;
        return error_text(h, vm, value);
    }
    if let Some(message) = vm.obj(error).ok().and_then(|obj| obj.get("#message")) {
        return error_text(h, vm, message);
    }
    Ok(vm.text(error).unwrap_or("codec error").to_owned())
}
fn outcome_to_result(vm: &mut Vm, outcome: Outcome) -> Result<Value> {
    match outcome {
        Outcome::Success(value) => data_success(vm, value),
        Outcome::Partial(value, message) => data_partial(vm, value, &message),
        Outcome::Error(message) => data_error(vm, &message),
    }
}
fn result_to_outcome(h: &mut Host, vm: &mut Vm, result: Value) -> Result<Outcome> {
    if result == Null {
        return Ok(Outcome::Error("null data result".into()));
    }
    let class = vm.kind(result)?;
    if !matches!(class, DATA_RESULT | DATA_ERROR | DATA_SUCCESS) {
        return Err(Error::new(format!("expected data result, got {class}")));
    }
    let obj = vm.obj(result)?;
    let value = obj.get("#value");
    if let Some(error) = obj.get("#error") {
        let message = error_text(h, vm, error)?;
        if let Some(value) = value {
            return Ok(Outcome::Partial(value, message));
        }
        return Ok(Outcome::Error(message));
    }
    if let Some(value) = value {
        return Ok(Outcome::Success(value));
    }
    Ok(Outcome::Error("empty data result".into()))
}

fn codec_new(vm: &mut Vm, class: &str, kind: &str, args: Vec<Value>) -> Result<Value> {
    let object = vm.sequence(class, &args)?;
    vm.obj_mut(object)?.text = kind.to_owned();
    Ok(object)
}

fn codec_new_parent(
    vm: &mut Vm,
    class: &str,
    kind: &str,
    parent: Value,
    args: Vec<Value>,
) -> Result<Value> {
    let object = codec_new(vm, class, kind, args)?;
    vm.set(object, "#parent", parent)?;
    Ok(object)
}

struct Meta {
    class: String,
    kind: String,
    args: Vec<Value>,
    parent: Option<Value>,
}

fn codec_meta(vm: &Vm, codec: Value) -> Result<Meta> {
    let obj = vm.obj(codec)?;
    let class = obj.class.clone();
    let mut kind = obj.text.clone();
    if let Some(value) = obj.get("#kind") {
        kind = vm.text(value)?.to_owned();
    }
    let mut args = obj.elements.clone();
    let parent = obj.get("#parent").or_else(|| obj.get("#map_codec"));
    if kind.is_empty() {
        if let Some(compiler) = obj.get("#compiler") {
            kind = "compilable".into();
            if args.is_empty() {
                args.push(compiler);
            }
        } else if obj.get("#string_only").is_some() {
            kind = "compilable_identity".into();
        }
    }
    Ok(Meta {
        class,
        kind,
        args,
        parent,
    })
}

fn parent_of(meta: &Meta) -> Result<Value> {
    meta.parent.ok_or_else(|| Error::new(format!("{} codec missing parent", meta.kind)))
}

fn arg(meta: &Meta, index: usize) -> Result<Value> {
    meta.args
        .get(index)
        .copied()
        .ok_or_else(|| Error::new(format!("{} codec missing argument {}", meta.kind, index)))
}

fn primitive_name(meta: &Meta) -> Option<&str> {
    let name = meta.kind.as_str();
    if matches!(
        name,
        "BOOL"
            | "BYTE"
            | "SHORT"
            | "INT"
            | "LONG"
            | "FLOAT"
            | "DOUBLE"
            | "STRING"
            | "BYTE_BUFFER"
            | "INT_STREAM"
            | "LONG_STREAM"
    ) && (meta.class == PRIMITIVE || (meta.class == CODEC && meta.args.is_empty()))
    {
        Some(name)
    } else {
        None
    }
}

fn byte_buffer_from_bytes(vm: &mut Vm, bytes: Vec<u8>) -> Result<Value> {
    let capacity = bytes.len();
    vm.reserve(capacity)?;
    let order = vm.intern("java/nio/ByteOrder", "BIG_ENDIAN")?;
    let value = vm.alloc("java/nio/ByteBuffer")?;
    let obj = vm.obj_mut(value)?;
    obj.bytes = bytes;
    obj.fields.insert("#position".into(), I(0));
    obj.fields.insert("#limit".into(), I(capacity as i32));
    obj.fields.insert("#capacity".into(), I(capacity as i32));
    obj.fields.insert("#mark".into(), I(-1));
    obj.fields.insert("#readonly".into(), I(0));
    obj.fields.insert("#order".into(), order);
    Ok(value)
}

fn bytes_from_value(vm: &mut Vm, value: Value) -> Result<Vec<u8>> {
    if value == Null {
        return Err("expected byte buffer".into());
    }
    let class = vm.kind(value)?;
    if class == "java/nio/ByteBuffer" {
        let obj = vm.obj(value)?;
        let limit = obj
            .get("#limit")
            .map(|v| v.int().unwrap_or(obj.bytes.len() as i32).max(0) as usize)
            .unwrap_or(obj.bytes.len());
        return Ok(obj.bytes[..limit.min(obj.bytes.len())].to_vec());
    }
    if class == "[B" || is_list_class(class) {
        let mut bytes = Vec::new();
        for item in vm.obj(value)?.elements.clone() {
            let Some(num) = value_num(vm, item)? else {
                return Err("expected byte".into());
            };
            let byte = num.as_i64().ok_or("expected byte")?;
            if !(-128..=255).contains(&byte) {
                return Err("byte range".into());
            }
            bytes.push(byte as u8);
        }
        return Ok(bytes);
    }
    Err("expected byte buffer".into())
}

fn ops_get_bytes(vm: &mut Vm, ops: Value, value: Value) -> Result<Option<Vec<u8>>> {
    match ops_info(vm, ops)?.0 {
        OpsKind::Json => {
            let Some(items) = ops_get_list(vm, ops, value)? else {
                return Ok(None);
            };
            let mut bytes = Vec::with_capacity(items.len());
            for item in items {
                let Some(num) = ops_get_number(vm, ops, item)? else {
                    return Ok(None);
                };
                let Some(value) = num.as_i64() else {
                    return Ok(None);
                };
                if !(-128..=255).contains(&value) {
                    return Ok(None);
                }
                bytes.push(value as u8);
            }
            Ok(Some(bytes))
        }
        OpsKind::Nbt => {
            if tag::kind(vm, value)? != 7 {
                return Ok(None);
            }
            let raw = tag::raw(vm, value)?;
            let mut bytes = Vec::new();
            for item in vm.obj(raw)?.elements.clone() {
                bytes.push(item.int()? as u8);
            }
            Ok(Some(bytes))
        }
        OpsKind::Java => {
            if value == Null {
                return Ok(None);
            }
            if vm.kind(value)? == "java/nio/ByteBuffer" {
                return Ok(Some(bytes_from_value(vm, value)?));
            }
            let Some(items) = ops_get_list(vm, ops, value)? else {
                return Ok(None);
            };
            let mut bytes = Vec::with_capacity(items.len());
            for item in items {
                let Some(num) = value_num(vm, item)? else {
                    return Ok(None);
                };
                let Some(value) = num.as_i64() else {
                    return Ok(None);
                };
                bytes.push(value as u8);
            }
            Ok(Some(bytes))
        }
        OpsKind::Null => Ok(None),
    }
}

fn ops_create_bytes(vm: &mut Vm, ops: Value, bytes: &[u8]) -> Result<Value> {
    match ops_info(vm, ops)?.0 {
        OpsKind::Json => {
            let mut items = Vec::with_capacity(bytes.len());
            for byte in bytes {
                items.push(json_vm(vm, &Json::Number(serde_json::Number::from(*byte)))?);
            }
            ops_create_list(vm, ops, &items)
        }
        OpsKind::Nbt => {
            let items = bytes
                .iter()
                .map(|byte| I(i32::from(*byte as i8)))
                .collect::<Vec<_>>();
            let raw = vm.sequence("[B", &items)?;
            tag::make(vm, 7, raw)
        }
        OpsKind::Java => byte_buffer_from_bytes(vm, bytes.to_vec()),
        OpsKind::Null => Ok(Null),
    }
}

fn ops_get_int_stream(vm: &mut Vm, ops: Value, value: Value) -> Result<Option<Vec<i32>>> {
    match ops_info(vm, ops)?.0 {
        OpsKind::Nbt => {
            if tag::kind(vm, value)? != 11 {
                return Ok(None);
            }
            let raw = tag::raw(vm, value)?;
            let mut values = Vec::new();
            for item in vm.obj(raw)?.elements.clone() {
                values.push(item.int()?);
            }
            Ok(Some(values))
        }
        OpsKind::Java => {
            if value == Null {
                return Ok(None);
            }
            let class = vm.kind(value)?;
            if class != "it/unimi/dsi/fastutil/ints/IntList"
                && class != "it/unimi/dsi/fastutil/ints/IntArrayList"
            {
                return Ok(None);
            }
            let mut values = Vec::new();
            for item in vm.obj(value)?.elements.clone() {
                values.push(item.int()?);
            }
            Ok(Some(values))
        }
        _ => {
            let Some(items) = ops_get_list(vm, ops, value)? else {
                return Ok(None);
            };
            let mut values = Vec::with_capacity(items.len());
            for item in items {
                let Some(num) = ops_get_number(vm, ops, item)? else {
                    return Ok(None);
                };
                let Some(value) = num.as_i64() else {
                    return Ok(None);
                };
                if i32::try_from(value).is_err() {
                    return Ok(None);
                }
                values.push(value as i32);
            }
            Ok(Some(values))
        }
    }
}

fn ops_get_long_stream(vm: &mut Vm, ops: Value, value: Value) -> Result<Option<Vec<i64>>> {
    match ops_info(vm, ops)?.0 {
        OpsKind::Nbt => {
            if tag::kind(vm, value)? != 12 {
                return Ok(None);
            }
            let raw = tag::raw(vm, value)?;
            let mut values = Vec::new();
            for item in vm.obj(raw)?.elements.clone() {
                values.push(item.long()?);
            }
            Ok(Some(values))
        }
        OpsKind::Java => {
            if value == Null {
                return Ok(None);
            }
            let class = vm.kind(value)?;
            if class != "it/unimi/dsi/fastutil/longs/LongList"
                && class != "it/unimi/dsi/fastutil/longs/LongArrayList"
            {
                return Ok(None);
            }
            let mut values = Vec::new();
            for item in vm.obj(value)?.elements.clone() {
                values.push(item.long()?);
            }
            Ok(Some(values))
        }
        _ => {
            let Some(items) = ops_get_list(vm, ops, value)? else {
                return Ok(None);
            };
            let mut values = Vec::with_capacity(items.len());
            for item in items {
                let Some(num) = ops_get_number(vm, ops, item)? else {
                    return Ok(None);
                };
                let Some(value) = num.as_i64() else {
                    return Ok(None);
                };
                values.push(value);
            }
            Ok(Some(values))
        }
    }
}

fn ops_create_int_stream(vm: &mut Vm, ops: Value, values: &[i32]) -> Result<Value> {
    match ops_info(vm, ops)?.0 {
        OpsKind::Nbt => {
            let items = values.iter().map(|value| I(*value)).collect::<Vec<_>>();
            let raw = vm.sequence("[I", &items)?;
            tag::make(vm, 11, raw)
        }
        OpsKind::Java => {
            let items = values.iter().map(|value| I(*value)).collect::<Vec<_>>();
            vm.sequence("it/unimi/dsi/fastutil/ints/IntArrayList", &items)
        }
        _ => {
            let mut items = Vec::with_capacity(values.len());
            for value in values {
                items.push(ops_create_num(vm, ops, Num::Int(*value))?);
            }
            ops_create_list(vm, ops, &items)
        }
    }
}

fn ops_create_long_stream(vm: &mut Vm, ops: Value, values: &[i64]) -> Result<Value> {
    match ops_info(vm, ops)?.0 {
        OpsKind::Nbt => {
            let items = values.iter().map(|value| J(*value)).collect::<Vec<_>>();
            let raw = vm.sequence("[J", &items)?;
            tag::make(vm, 12, raw)
        }
        OpsKind::Java => {
            let items = values.iter().map(|value| J(*value)).collect::<Vec<_>>();
            vm.sequence("it/unimi/dsi/fastutil/longs/LongArrayList", &items)
        }
        _ => {
            let mut items = Vec::with_capacity(values.len());
            for value in values {
                items.push(ops_create_num(vm, ops, Num::Long(*value))?);
            }
            ops_create_list(vm, ops, &items)
        }
    }
}

fn decode_primitive(
    vm: &mut Vm,
    ops: Value,
    name: &str,
    input: Value,
) -> Result<Outcome> {
    let outcome = match name {
        "BOOL" => match ops_get_bool(vm, ops, input)? {
            Some(value) => Outcome::Success(boxed(vm, "java/lang/Boolean", I(value as i32))?),
            None => Outcome::err("Expected boolean"),
        },
        "BYTE" => match ops_get_number(vm, ops, input)?.and_then(Num::as_i64) {
            Some(value) if (-128..=127).contains(&value) => {
                Outcome::Success(boxed(vm, "java/lang/Byte", I(value as i32))?)
            }
            Some(_) => Outcome::err("Byte out of range"),
            None => Outcome::err("Expected byte"),
        },
        "SHORT" => match ops_get_number(vm, ops, input)?.and_then(Num::as_i64) {
            Some(value) if (-32768..=32767).contains(&value) => {
                Outcome::Success(boxed(vm, "java/lang/Short", I(value as i32))?)
            }
            Some(_) => Outcome::err("Short out of range"),
            None => Outcome::err("Expected short"),
        },
        "INT" => match ops_get_number(vm, ops, input)?.and_then(Num::as_i64) {
            Some(value) if i32::try_from(value).is_ok() => {
                Outcome::Success(boxed(vm, "java/lang/Integer", I(value as i32))?)
            }
            Some(_) => Outcome::err("Int out of range"),
            None => Outcome::err("Expected int"),
        },
        "LONG" => match ops_get_number(vm, ops, input)?.and_then(Num::as_i64) {
            Some(value) => Outcome::Success(boxed(vm, "java/lang/Long", J(value))?),
            None => Outcome::err("Expected long"),
        },
        "FLOAT" => match ops_get_number(vm, ops, input)? {
            Some(value) => Outcome::Success(boxed(vm, "java/lang/Float", F(value.as_f64() as f32))?),
            None => Outcome::err("Expected float"),
        },
        "DOUBLE" => match ops_get_number(vm, ops, input)? {
            Some(value) => Outcome::Success(boxed(vm, "java/lang/Double", D(value.as_f64()))?),
            None => Outcome::err("Expected double"),
        },
        "STRING" => match ops_get_string(vm, ops, input)? {
            Some(value) => Outcome::Success(vm.string(&value)?),
            None => Outcome::err("Expected string"),
        },
        "BYTE_BUFFER" => match ops_get_bytes(vm, ops, input)? {
            Some(bytes) => Outcome::Success(byte_buffer_from_bytes(vm, bytes)?),
            None => Outcome::err("Expected byte buffer"),
        },
        "INT_STREAM" => match ops_get_int_stream(vm, ops, input)? {
            Some(values) => {
                let items = values.iter().map(|value| I(*value)).collect::<Vec<_>>();
                Outcome::Success(vm.sequence("java/util/stream/IntStream", &items)?)
            }
            None => Outcome::err("Expected int stream"),
        },
        "LONG_STREAM" => match ops_get_long_stream(vm, ops, input)? {
            Some(values) => {
                let items = values.iter().map(|value| J(*value)).collect::<Vec<_>>();
                Outcome::Success(vm.sequence("java/util/stream/LongStream", &items)?)
            }
            None => Outcome::err("Expected long stream"),
        },
        _ => Outcome::err("Unsupported primitive codec"),
    };
    Ok(outcome)
}

fn encode_primitive(
    vm: &mut Vm,
    ops: Value,
    name: &str,
    value: Value,
) -> Result<Outcome> {
    let outcome = match name {
        "BOOL" => match value_bool(vm, value)? {
            Some(value) => Outcome::Success(ops_create_bool(vm, ops, value)?),
            None => Outcome::err("Expected boolean"),
        },
        "BYTE" => match value_num(vm, value)? {
            Some(num) => {
                let Some(raw) = num.as_i64() else {
                    return Ok(Outcome::err("Expected byte"));
                };
                if !(-128..=127).contains(&raw) {
                    return Ok(Outcome::err("Byte out of range"));
                }
                Outcome::Success(ops_create_num(vm, ops, Num::Byte(raw as i8))?)
            }
            None => Outcome::err("Expected byte"),
        },
        "SHORT" => match value_num(vm, value)? {
            Some(num) => {
                let Some(raw) = num.as_i64() else {
                    return Ok(Outcome::err("Expected short"));
                };
                if !(-32768..=32767).contains(&raw) {
                    return Ok(Outcome::err("Short out of range"));
                }
                Outcome::Success(ops_create_num(vm, ops, Num::Short(raw as i16))?)
            }
            None => Outcome::err("Expected short"),
        },
        "INT" => match value_num(vm, value)? {
            Some(num) => {
                let Some(raw) = num.as_i64() else {
                    return Ok(Outcome::err("Expected int"));
                };
                if i32::try_from(raw).is_err() {
                    return Ok(Outcome::err("Int out of range"));
                }
                Outcome::Success(ops_create_num(vm, ops, Num::Int(raw as i32))?)
            }
            None => Outcome::err("Expected int"),
        },
        "LONG" => match value_num(vm, value)? {
            Some(num) => {
                let Some(raw) = num.as_i64() else {
                    return Ok(Outcome::err("Expected long"));
                };
                Outcome::Success(ops_create_num(vm, ops, Num::Long(raw))?)
            }
            None => Outcome::err("Expected long"),
        },
        "FLOAT" => match value_num(vm, value)? {
            Some(num) => Outcome::Success(ops_create_num(vm, ops, Num::Float(num.as_f64() as f32))?),
            None => Outcome::err("Expected float"),
        },
        "DOUBLE" => match value_num(vm, value)? {
            Some(num) => Outcome::Success(ops_create_num(vm, ops, Num::Double(num.as_f64()))?),
            None => Outcome::err("Expected double"),
        },
        "STRING" => match value_string(vm, value)? {
            Some(text) => Outcome::Success(ops_create_string(vm, ops, &text)?),
            None => Outcome::err("Expected string"),
        },
        "BYTE_BUFFER" => match bytes_from_value(vm, value) {
            Ok(bytes) => Outcome::Success(ops_create_bytes(vm, ops, &bytes)?),
            Err(_) => Outcome::err("Expected byte buffer"),
        },
        "INT_STREAM" => {
            let items = if vm.kind(value).ok() == Some("java/util/stream/IntStream")
                || is_list_class(vm.kind(value).unwrap_or(""))
                || vm.kind(value).is_ok_and(|c| c.starts_with('['))
            {
                let mut values = Vec::new();
                let mut valid = true;
                for item in vm.obj(value)?.elements.clone() {
                    match value_num(vm, item)?.and_then(Num::as_i64) {
                        Some(v) if i32::try_from(v).is_ok() => values.push(v as i32),
                        _ => {
                            valid = false;
                            break;
                        }
                    }
                }
                if valid { Some(values) } else { None }
            } else {
                None
            };
            match items {
                Some(values) => Outcome::Success(ops_create_int_stream(vm, ops, &values)?),
                None => Outcome::err("Expected int stream"),
            }
        }
        "LONG_STREAM" => {
            let items = if vm.kind(value).ok() == Some("java/util/stream/LongStream")
                || is_list_class(vm.kind(value).unwrap_or(""))
                || vm.kind(value).is_ok_and(|c| c.starts_with('['))
            {
                let mut values = Vec::new();
                let mut valid = true;
                for item in vm.obj(value)?.elements.clone() {
                    match value_num(vm, item)?.and_then(Num::as_i64) {
                        Some(v) => values.push(v),
                        _ => {
                            valid = false;
                            break;
                        }
                    }
                }
                if valid { Some(values) } else { None }
            } else {
                None
            };
            match items {
                Some(values) => Outcome::Success(ops_create_long_stream(vm, ops, &values)?),
                None => Outcome::err("Expected long stream"),
            }
        }
        _ => Outcome::err("Unsupported primitive codec"),
    };
    Ok(outcome)
}

fn apply_value_outcome(
    h: &mut Host,
    vm: &mut Vm,
    outcome: Outcome,
    function: Value,
) -> Result<Outcome> {
    Ok(match outcome {
        Outcome::Success(value) => Outcome::Success(vm.apply(h, function, &[value])?),
        Outcome::Partial(value, message) => {
            Outcome::Partial(vm.apply(h, function, &[value])?, message)
        }
        Outcome::Error(message) => Outcome::Error(message),
    })
}

fn apply_data_outcome(
    h: &mut Host,
    vm: &mut Vm,
    outcome: Outcome,
    function: Value,
) -> Result<Outcome> {
    match outcome {
        Outcome::Success(value) => {
            let result = vm.apply(h, function, &[value])?;
            result_to_outcome(h, vm, result)
        }
        Outcome::Partial(value, message) => {
            let result = vm.apply(h, function, &[value])?;
            match result_to_outcome(h, vm, result)? {
                Outcome::Success(value) => Ok(Outcome::Partial(value, message)),
                Outcome::Error(error) => Ok(Outcome::Error(format!("{message}; {error}"))),
                Outcome::Partial(value, error) => {
                    Ok(Outcome::Partial(value, format!("{message}; {error}")))
                }
            }
        }
        Outcome::Error(message) => Ok(Outcome::Error(message)),
    }
}

fn encode_outcome(
    h: &mut Host,
    vm: &mut Vm,
    outcome: Outcome,
    codec: Value,
    ops: Value,
    depth: u8,
) -> Result<Outcome> {
    match outcome {
        Outcome::Success(value) => encode_codec(h, vm, codec, ops, value, depth + 1),
        Outcome::Partial(value, message) => {
            match encode_codec(h, vm, codec, ops, value, depth + 1)? {
                Outcome::Success(value) => Ok(Outcome::Partial(value, message)),
                Outcome::Error(error) => Ok(Outcome::Error(format!("{message}; {error}"))),
                Outcome::Partial(value, error) => {
                    Ok(Outcome::Partial(value, format!("{message}; {error}")))
                }
            }
        }
        Outcome::Error(message) => Ok(Outcome::Error(message)),
    }
}

fn values_equal(vm: &Vm, left: Value, right: Value) -> bool {
    if left == right {
        return true;
    }
    match (left, right) {
        (I(a), I(b)) => a == b,
        (J(a), J(b)) => a == b,
        (F(a), F(b)) => a.to_bits() == b.to_bits(),
        (D(a), D(b)) => a.to_bits() == b.to_bits(),
        (Ref(_), Ref(_)) => {
            let (Ok(lc), Ok(rc)) = (vm.kind(left), vm.kind(right)) else {
                return false;
            };
            if lc != rc {
                return false;
            }
            if matches!(lc, "java/lang/String" | "net/minecraft/resources/Identifier") {
                return vm.text(left).ok() == vm.text(right).ok();
            }
            if matches!(
                lc,
                "java/lang/Boolean"
                    | "java/lang/Byte"
                    | "java/lang/Short"
                    | "java/lang/Integer"
                    | "java/lang/Long"
                    | "java/lang/Float"
                    | "java/lang/Double"
            ) {
                return match (vm.obj(left).ok().and_then(|o| o.get("#value")), vm.obj(right).ok().and_then(|o| o.get("#value"))) {
                    (Some(a), Some(b)) => values_equal(vm, a, b),
                    _ => false,
                };
            }
            if lc == PAIR {
                let (Ok(lo), Ok(ro)) = (vm.obj(left), vm.obj(right)) else {
                    return false;
                };
                return match (
                    lo.get("#first"),
                    lo.get("#second"),
                    ro.get("#first"),
                    ro.get("#second"),
                ) {
                    (Some(lf), Some(ls), Some(rf), Some(rs)) => {
                        values_equal(vm, lf, rf) && values_equal(vm, ls, rs)
                    }
                    _ => false,
                };
            }
            if lc == EITHER {
                return match (
                    vm.obj(left).ok().and_then(|o| o.get("#left")),
                    vm.obj(right).ok().and_then(|o| o.get("#left")),
                ) {
                    (Some(a), Some(b)) => values_equal(vm, a, b),
                    (None, None) => match (
                        vm.obj(left).ok().and_then(|o| o.get("#right")),
                        vm.obj(right).ok().and_then(|o| o.get("#right")),
                    ) {
                        (Some(a), Some(b)) => values_equal(vm, a, b),
                        _ => false,
                    },
                    _ => false,
                };
            }
            vm.text(left).ok() == vm.text(right).ok()
                && vm.text(left).ok().is_some_and(|text| !text.is_empty())
        }
        _ => false,
    }
}

fn value_list(vm: &Vm, value: Value) -> Result<Option<Vec<Value>>> {
    if value == Null {
        return Ok(None);
    }
    let class = vm.kind(value)?;
    if is_list_class(class) || class.starts_with('[') || class == "java/util/stream/Stream" {
        Ok(Some(vm.obj(value)?.elements.clone()))
    } else {
        Ok(None)
    }
}

fn value_map(vm: &Vm, value: Value) -> Result<Option<Vec<(Value, Value)>>> {
    if value == Null {
        return Ok(None);
    }
    let class = vm.kind(value)?;
    if class == MAP_LIKE {
        let entries = vm
            .obj(value)?
            .get("#entries")
            .map(|entries| vm.obj(entries).map(|o| o.elements.clone()))
            .transpose()?
            .unwrap_or_default();
        let mut result = Vec::new();
        for pair in entries.chunks_exact(2) {
            result.push((pair[0], pair[1]));
        }
        return Ok(Some(result));
    }
    if is_map_class(class) {
        let elements = vm.obj(value)?.elements.clone();
        let mut entries = Vec::new();
        for pair in elements.chunks_exact(2) {
            entries.push((pair[0], pair[1]));
        }
        return Ok(Some(entries));
    }
    Ok(None)
}

fn entries_get(vm: &mut Vm, ops: Value, entries: &[(Value, Value)], name: &str) -> Result<Option<Value>> {
    for (key, value) in entries {
        if ops_get_string(vm, ops, *key)?.as_deref() == Some(name) {
            return Ok(Some(*value));
        }
    }
    Ok(None)
}

fn optional_new(vm: &mut Vm, value: Option<Value>) -> Result<Value> {
    let optional = vm.alloc(OPTIONAL)?;
    if let Some(value) = value {
        vm.set(optional, "#some", value)?;
    }
    Ok(optional)
}

fn is_lifecycle(vm: &Vm, value: Value) -> bool {
    vm.kind(value).ok() == Some(LIFECYCLE)
}

fn field_key_names(vm: &mut Vm, field: Value) -> Result<Vec<String>> {
    let (map_codec, _getter, constant) = field_parts(vm, field)?;
    if constant.is_some() || map_codec == Null {
        return Ok(Vec::new());
    }
    codec_keys(vm, map_codec)
}

fn codec_keys(vm: &mut Vm, codec: Value) -> Result<Vec<String>> {
    let meta = codec_meta(vm, codec)?;
    let mut keys = Vec::new();
    match meta.kind.as_str() {
        "fieldOf" => {
            if let Some(name) = meta.args.first().copied() {
                let name = vm.text(name)?.to_owned();
                keys.push(name.clone());
                keys.push(name);
            }
        }
        "optionalFieldOf" | "lenientOptionalFieldOf" => {
            if let Some(name) = meta.args.first().copied() {
                keys.push(vm.text(name)?.to_owned());
            }
        }
        "dependent" => {
            if let Some(parent) = meta.parent {
                keys.extend(codec_keys(vm, parent)?);
            }
            if let Some(initial) = meta.args.first().copied() {
                keys.extend(codec_keys(vm, initial)?);
            }
        }
        "partialDispatch" => {
            if let Some(parent) = meta.parent {
                keys.extend(codec_keys(vm, parent)?);
            }
            keys.push("value".into());
        }
        "mapPair" | "mapEither" => {
            for index in 0..2 {
                if let Some(child) = meta.args.get(index).copied() {
                    keys.extend(codec_keys(vm, child)?);
                }
            }
        }
        "record" => {
            let fields = meta.args[..meta.args.len().saturating_sub(1)].to_vec();
            for field in fields {
                keys.extend(field_key_names(vm, field)?);
            }
        }
        "field" | "forGetter" => {
            if let Some(parent) = meta.parent {
                keys.extend(codec_keys(vm, parent)?);
            }
        }
        "xmap" | "flatXmap" | "validate" | "map" | "flatMap" | "codec" | "orElse"
        | "orElseGet" | "withAlternative" | "alternative" | "dispatch" | "dispatchStable"
        | "dispatchMap" => {
            if let Some(parent) = meta.parent {
                keys.extend(codec_keys(vm, parent)?);
            } else if let Some(first) = meta.args.first().copied() {
                keys.extend(codec_keys(vm, first)?);
            }
        }
        _ => {}
    }
    Ok(keys)
}

fn decode_codec(
    h: &mut Host,
    vm: &mut Vm,
    codec: Value,
    ops: Value,
    input: Value,
    depth: u8,
) -> Result<Outcome> {
    if depth > MAX_DEPTH {
        return Ok(Outcome::err("codec depth"));
    }
    let meta = codec_meta(vm, codec)?;
    if let Some(name) = primitive_name(&meta) {
        return decode_primitive(vm, ops, name, input);
    }
    let outcome = match meta.kind.as_str() {
        "xmap" => {
            let parent = parent_of(&meta)?;
            let first = arg(&meta, 0)?;
            let decoded = decode_codec(h, vm, parent, ops, input, depth + 1)?;
            apply_value_outcome(h, vm, decoded, first)?
        }
        "map" => {
            let parent = parent_of(&meta)?;
            let first = arg(&meta, 0)?;
            let decoded = decode_codec(h, vm, parent, ops, input, depth + 1)?;
            apply_value_outcome(h, vm, decoded, first)?
        }
        "comapFlatMap" | "flatXmap" => {
            let parent = parent_of(&meta)?;
            let first = arg(&meta, 0)?;
            let decoded = decode_codec(h, vm, parent, ops, input, depth + 1)?;
            apply_data_outcome(h, vm, decoded, first)?
        }
        "flatComapMap" => {
            let parent = parent_of(&meta)?;
            let first = arg(&meta, 0)?;
            let decoded = decode_codec(h, vm, parent, ops, input, depth + 1)?;
            apply_value_outcome(h, vm, decoded, first)?
        }
        "flatMap" => {
            let parent = parent_of(&meta)?;
            let first = arg(&meta, 0)?;
            let decoded = decode_codec(h, vm, parent, ops, input, depth + 1)?;
            apply_data_outcome(h, vm, decoded, first)?
        }
        "validate" => {
            let parent = parent_of(&meta)?;
            let validator = arg(&meta, 0)?;
            let decoded = decode_codec(h, vm, parent, ops, input, depth + 1)?;
            apply_data_outcome(h, vm, decoded, validator)?
        }
        "listOf" | "list" => {
            let (inner, min, max) = list_bounds(vm, &meta)?;
            match ops_get_list(vm, ops, input)? {
                None => Outcome::err("Expected list"),
                Some(items) => {
                    let len = items.len();
                    if len < min || len > max {
                        Outcome::err(format!("List size {len} outside [{min}, {max}]"))
                    } else {
                        let mut values = Vec::with_capacity(len);
                        let mut error = None;
                        for item in items {
                            match decode_codec(h, vm, inner, ops, item, depth + 1)? {
                                Outcome::Success(value) | Outcome::Partial(value, _) => {
                                    values.push(value);
                                }
                                Outcome::Error(message) => {
                                    error = Some(message);
                                    break;
                                }
                            }
                        }
                        match error {
                            Some(message) => Outcome::Error(message),
                            None => Outcome::Success(vm.sequence("java/util/ArrayList", &values)?),
                        }
                    }
                }
            }
        }
        "promotePartial" => {
            let parent = parent_of(&meta)?;
            let consumer = arg(&meta, 0)?;
            match decode_codec(h, vm, parent, ops, input, depth + 1)? {
                Outcome::Partial(value, message) => {
                    let text = vm.string(&message)?;
                    vm.apply(h, consumer, &[text])?;
                    Outcome::Success(value)
                }
                other => other,
            }
        }
        "mapResult" => {
            let parent = parent_of(&meta)?;
            let function = arg(&meta, 0)?;
            let decoded = decode_codec(h, vm, parent, ops, input, depth + 1)?;
            let result = outcome_to_result(vm, decoded)?;
            let mapped = vm.call(
                h,
                function,
                &Method::new(
                    "com/mojang/serialization/Codec$ResultFunction",
                    "apply",
                    "(Lcom/mojang/serialization/DynamicOps;Ljava/lang/Object;Lcom/mojang/serialization/DataResult;)Lcom/mojang/serialization/DataResult;",
                ),
                &[ops, input, result],
            )?;
            result_to_outcome(h, vm, mapped)?
        }
        "of" => {
            let decoder = arg(&meta, 1)?;
            let result = decode_any(h, vm, decoder, ops, input)?;
            result_to_outcome(h, vm, result)?
        }
        "unboundedMap" | "simpleMap" => {
            let key_codec = arg(&meta, 0)?;
            let value_codec = arg(&meta, 1)?;
            let Some(entries) = ops_get_map(vm, ops, input)? else {
                return Ok(Outcome::err("Expected map"));
            };
            let mut values = Vec::with_capacity(entries.len() * 2);
            let mut error = None;
            for (key, value) in entries {
                match decode_codec(h, vm, key_codec, ops, key, depth + 1)? {
                    Outcome::Success(key) | Outcome::Partial(key, _) => {
                        match decode_codec(h, vm, value_codec, ops, value, depth + 1)? {
                            Outcome::Success(value) | Outcome::Partial(value, _) => {
                                values.push(key);
                                values.push(value);
                            }
                            Outcome::Error(message) => {
                                error = Some(message);
                                break;
                            }
                        }
                    }
                    Outcome::Error(message) => {
                        error = Some(message);
                        break;
                    }
                }
            }
            match error {
                Some(message) => Outcome::Error(message),
                None => Outcome::Success(vm.sequence("java/util/LinkedHashMap", &values)?),
            }
        }
        "dispatchedMap" => {
            let key_codec = arg(&meta, 0)?;
            let value_function = arg(&meta, 1)?;
            let Some(entries) = ops_get_map(vm, ops, input)? else {
                return Ok(Outcome::err("Expected map"));
            };
            let mut values = Vec::with_capacity(entries.len() * 2);
            let mut error = None;
            for (key, value) in entries {
                let decoded_key = match decode_codec(h, vm, key_codec, ops, key, depth + 1)? {
                    Outcome::Success(key) | Outcome::Partial(key, _) => key,
                    Outcome::Error(message) => {
                        error = Some(message);
                        break;
                    }
                };
                let sub = vm.apply(h, value_function, &[decoded_key])?;
                match decode_codec(h, vm, sub, ops, value, depth + 1)? {
                    Outcome::Success(value) | Outcome::Partial(value, _) => {
                        values.push(decoded_key);
                        values.push(value);
                    }
                    Outcome::Error(message) => {
                        error = Some(message);
                        break;
                    }
                }
            }
            match error {
                Some(message) => Outcome::Error(message),
                None => Outcome::Success(vm.sequence("java/util/LinkedHashMap", &values)?),
            }
        }
        "compoundList" => {
            let key_codec = arg(&meta, 0)?;
            let value_codec = arg(&meta, 1)?;
            let Some(items) = ops_get_list(vm, ops, input)? else {
                return Ok(Outcome::err("Expected list"));
            };
            let mut pairs = Vec::new();
            let mut error = None;
            'outer: for item in items {
                let Some(entries) = ops_get_map(vm, ops, item)? else {
                    error = Some("Expected map".to_owned());
                    break;
                };
                for (key, value) in entries {
                    let key = match decode_codec(h, vm, key_codec, ops, key, depth + 1)? {
                        Outcome::Success(key) | Outcome::Partial(key, _) => key,
                        Outcome::Error(message) => {
                            error = Some(message);
                            break 'outer;
                        }
                    };
                    let value = match decode_codec(h, vm, value_codec, ops, value, depth + 1)? {
                        Outcome::Success(value) | Outcome::Partial(value, _) => value,
                        Outcome::Error(message) => {
                            error = Some(message);
                            break 'outer;
                        }
                    };
                    pairs.push(pair_new(vm, key, value)?);
                }
            }
            match error {
                Some(message) => Outcome::Error(message),
                None => Outcome::Success(vm.sequence("java/util/ArrayList", &pairs)?),
            }
        }
        "fieldOf" => {
            let parent = parent_of(&meta)?;
            let name = vm.text(arg(&meta, 0)?)?.to_owned();
            match ops_get_field(vm, ops, input, &name)? {
                Some(value) => decode_codec(h, vm, parent, ops, value, depth + 1)?,
                None => Outcome::err(format!("No key {name} in map")),
            }
        }
        "optionalFieldOf" | "lenientOptionalFieldOf" => {
            let parent = parent_of(&meta)?;
            let name = vm.text(arg(&meta, 0)?)?.to_owned();
            let (optional_mode, default) = optional_field_parts(vm, &meta)?;
            let lenient = meta.kind == "lenientOptionalFieldOf";
            match ops_get_field(vm, ops, input, &name)? {
                Some(value) => match decode_codec(h, vm, parent, ops, value, depth + 1)? {
                    Outcome::Success(value) | Outcome::Partial(value, _) => {
                        if optional_mode {
                            Outcome::Success(optional_new(vm, Some(value))?)
                        } else {
                            Outcome::Success(value)
                        }
                    }
                    Outcome::Error(message) => {
                        if lenient {
                            if optional_mode {
                                Outcome::Success(optional_new(vm, None)?)
                            } else {
                                Outcome::Success(default.unwrap_or(Null))
                            }
                        } else {
                            Outcome::Error(message)
                        }
                    }
                },
                None => {
                    if optional_mode {
                        Outcome::Success(optional_new(vm, None)?)
                    } else {
                        Outcome::Success(default.unwrap_or(Null))
                    }
                }
            }
        }
        "codec" => {
            let parent = parent_of(&meta)?;
            let Some(entries) = ops_get_map(vm, ops, input)? else {
                return Ok(Outcome::err("Expected map"));
            };
            map_decode(h, vm, parent, ops, &entries, depth + 1)?
        }
        "unit" => {
            let value = unit_value(h, vm, &meta)?;
            Outcome::Success(value)
        }
        "pair" => {
            let left = arg(&meta, 0)?;
            let right = arg(&meta, 1)?;
            let left_meta = codec_meta(vm, left)?;
            let left_primitive = primitive_name(&left_meta).is_some();
            match decode_codec(h, vm, left, ops, input, depth + 1)? {
                Outcome::Success(first) | Outcome::Partial(first, _) => {
                    let leftover = if left_primitive {
                        ops_empty(vm, ops)?
                    } else {
                        input
                    };
                    match decode_codec(h, vm, right, ops, leftover, depth + 1)? {
                        Outcome::Success(second) | Outcome::Partial(second, _) => {
                            Outcome::Success(pair_new(vm, first, second)?)
                        }
                        Outcome::Error(error) => Outcome::Error(error),
                    }
                }
                Outcome::Error(error) => Outcome::Error(error),
            }
        }
        "either" => {
            let left = arg(&meta, 0)?;
            let right = arg(&meta, 1)?;
            let first = decode_codec(h, vm, left, ops, input, depth + 1)?;
            match first {
                Outcome::Success(value) | Outcome::Partial(value, _) => {
                    Outcome::Success(either_left(vm, value)?)
                }
                Outcome::Error(left_error) => {
                    match decode_codec(h, vm, right, ops, input, depth + 1)? {
                        Outcome::Success(value) | Outcome::Partial(value, _) => {
                            Outcome::Success(either_right(vm, value)?)
                        }
                        Outcome::Error(right_error) => {
                            Outcome::Error(format!("{left_error}; {right_error}"))
                        }
                    }
                }
            }
        }
        "xor" => {
            let left = arg(&meta, 0)?;
            let right = arg(&meta, 1)?;
            let first = decode_codec(h, vm, left, ops, input, depth + 1)?;
            let second = decode_codec(h, vm, right, ops, input, depth + 1)?;
            match (first, second) {
                (Outcome::Success(left_value) | Outcome::Partial(left_value, _),
                 Outcome::Success(_) | Outcome::Partial(_, _)) => {
                    Outcome::Error(format!("both codecs succeeded: {}", vm.display(left_value)?))
                }
                (Outcome::Success(value) | Outcome::Partial(value, _), Outcome::Error(_)) => {
                    Outcome::Success(either_left(vm, value)?)
                }
                (Outcome::Error(_), Outcome::Success(value) | Outcome::Partial(value, _)) => {
                    Outcome::Success(either_right(vm, value)?)
                }
                (Outcome::Error(left_error), Outcome::Error(right_error)) => {
                    Outcome::Error(format!("{left_error}; {right_error}"))
                }
            }
        }
        "withAlternative" | "alternative" => {
            let (first, second, mapper) = alternative_parts(vm, &meta)?;
            match decode_codec(h, vm, first, ops, input, depth + 1)? {
                Outcome::Success(value) | Outcome::Partial(value, _) => Outcome::Success(value),
                Outcome::Error(first_error) => {
                    match decode_codec(h, vm, second, ops, input, depth + 1)? {
                        Outcome::Success(value) | Outcome::Partial(value, _) => {
                            if let Some(mapper) = mapper {
                                apply_value_outcome(h, vm, Outcome::Success(value), mapper)?
                            } else {
                                Outcome::Success(value)
                            }
                        }
                        Outcome::Error(second_error) => {
                            Outcome::Error(format!("{first_error}; {second_error}"))
                        }
                    }
                }
            }
        }
        "intRange" | "floatRange" | "doubleRange" => {
            decode_range(vm, ops, &meta, input)?
        }
        "string" | "sizeLimitedString" => decode_string_range(vm, ops, &meta, input)?,
        "orElse" | "orElseGet" => {
            let parent = parent_of(&meta)?;
            let decoded = decode_codec(h, vm, parent, ops, input, depth + 1)?;
            match decoded {
                Outcome::Success(value) | Outcome::Partial(value, _) => Outcome::Success(value),
                Outcome::Error(_) => {
                    let (default, supplier) = or_else_parts(vm, &meta)?;
                    if supplier {
                        Outcome::Success(vm.apply(h, default, &[])?)
                    } else {
                        Outcome::Success(default)
                    }
                }
            }
        }
        "compilable" => decode_compilable(h, vm, &meta, ops, input)?,
        "compilable_identity" => decode_compilable_identity(vm, ops, input)?,
        "lazy" | "recursive" => {
            let resolved = resolve_lazy(h, vm, codec, &meta)?;
            decode_codec(h, vm, resolved, ops, input, depth + 1)?
        }
        "stringResolver" => decode_string_resolver(h, vm, &meta, ops, input)?,
        "passthrough" => {
            let dynamic = vm.alloc(DYNAMIC)?;
            vm.set(dynamic, "#ops", ops)?;
            vm.set(dynamic, "#value", input)?;
            Outcome::Success(dynamic)
        }
        "dispatch" | "dispatchStable" | "dispatchMap" => {
            decode_dispatch(h, vm, &meta, ops, input, depth + 1)?
        }
        "partialDispatch" => {
            decode_dispatch_partial(h, vm, &meta, ops, input, depth + 1)?
        }
        "dependent" => {
            let parent = parent_of(&meta)?;
            let Some(entries) = ops_get_map(vm, ops, input)? else {
                return Ok(Outcome::err("Expected map"));
            };
            let value = match map_decode(h, vm, parent, ops, &entries, depth + 1)? {
                Outcome::Success(value) | Outcome::Partial(value, _) => value,
                Outcome::Error(message) => return Ok(Outcome::Error(message)),
            };
            let splitter = arg(&meta, 1)?;
            let combiner = arg(&meta, 2)?;
            let pair = vm.apply(h, splitter, &[value])?;
            let Some((_, second_codec)) = pair_parts(vm, pair)? else {
                return Ok(Outcome::err("Expected dependent pair"));
            };
            let dependent_value = match map_decode(h, vm, second_codec, ops, &entries, depth + 1)? {
                Outcome::Success(value) | Outcome::Partial(value, _) => value,
                Outcome::Error(message) => return Ok(Outcome::Error(message)),
            };
            Outcome::Success(vm.apply(h, combiner, &[value, dependent_value])?)
        }
        "create" | "mapCodec" => {
            let factory = arg(&meta, 0)?;
            let instance = vm.alloc(RECORD_INSTANCE)?;
            let app = vm.apply(h, factory, &[instance])?;
            let resolved = record_build_map_codec(vm, app)?;
            decode_codec(h, vm, resolved, ops, input, depth + 1)?
        }
        "record" => {
            let fields = &meta.args[..meta.args.len().saturating_sub(1)];
            let constructor = meta.args.last().copied().unwrap_or(Null);
            match decode_record_fields(h, vm, fields, ops, input, depth + 1)? {
                Outcome::Success(values) => {
                    if constructor == Null {
                        Outcome::Success(values)
                    } else {
                        let args = vm.obj(values).map(|o| o.elements.clone()).unwrap_or_default();
                        Outcome::Success(vm.apply(h, constructor, &args)?)
                    }
                }
                other => other,
            }
        }
        "map_codec" => {
            let parent = parent_of(&meta)?;
            let Some(entries) = ops_get_map(vm, ops, input)? else {
                return Ok(Outcome::err("Expected map"));
            };
            map_decode(h, vm, parent, ops, &entries, depth + 1)?
        }
        "Identifier.CODEC" | "net/minecraft/resources/Identifier.CODEC" => {
            match ops_get_string(vm, ops, input)? {
                Some(value) => Outcome::Success(vm.intern(ID, &value)?),
                None => Outcome::err("Expected identifier"),
            }
        }
        "net/minecraft/commands/arguments/NbtPathArgument$NbtPath.CODEC" => {
            match ops_get_string(vm, ops, input)? {
                Some(value) => {
                    let path = vm.named(NBT_PATH, &value)?;
                    Outcome::Success(path)
                }
                None => Outcome::err("Expected NBT path"),
            }
        }
        "net/minecraft/network/chat/ComponentSerialization.CODEC" => {
            let text = match json_or_string_value(vm, ops, input)? {
                Some(text) => text,
                None => return Ok(Outcome::err("Expected component")),
            };
            Outcome::Success(vm.named("net/minecraft/network/chat/MutableComponent", &text)?)
        }
        _ => {
            let kind = meta.kind.clone();
            return Err(Error::new(format!("unsupported codec {kind}")));
        }
    };
    Ok(outcome)
}

fn json_or_string_value(vm: &mut Vm, ops: Value, input: Value) -> Result<Option<String>> {
    if let Some(text) = ops_get_string(vm, ops, input)? {
        return Ok(Some(text));
    }
    if ops_info(vm, ops)?.0 == OpsKind::Json {
        let json = json_value(vm, input)?;
        return Ok(Some(match json {
            Json::String(text) => text,
            _ => json
                .get("text")
                .and_then(|value| value.as_str())
                .map(str::to_owned)
                .unwrap_or_else(|| json.to_string()),
        }));
    }
    Ok(None)
}

fn decode_compilable(
    h: &mut Host,
    vm: &mut Vm,
    meta: &Meta,
    ops: Value,
    input: Value,
) -> Result<Outcome> {
    let compiler = meta
        .args
        .first()
        .copied()
        .or(meta.parent)
        .ok_or("compilable codec missing compiler")?;
    let Some(source) = ops_get_string(vm, ops, input)? else {
        return Ok(Outcome::err("Expected string"));
    };
    let source_value = vm.string(&source)?;
    let result = vm.apply(h, compiler, &[source_value])?;
    match result_to_outcome(h, vm, result)? {
        Outcome::Success(compiled) => {
            let object = vm.named(COMPILABLE, &source)?;
            vm.set(object, "#source", source_value)?;
            vm.set(object, "#compiled", compiled)?;
            Ok(Outcome::Success(object))
        }
        Outcome::Partial(compiled, message) => {
            let object = vm.named(COMPILABLE, &source)?;
            vm.set(object, "#source", source_value)?;
            vm.set(object, "#compiled", compiled)?;
            Ok(Outcome::Partial(object, message))
        }
        Outcome::Error(message) => Ok(Outcome::Error(message)),
    }
}

fn decode_compilable_identity(vm: &mut Vm, ops: Value, input: Value) -> Result<Outcome> {
    let Some(source) = ops_get_string(vm, ops, input)? else {
        return Ok(Outcome::err("Expected string"));
    };
    let object = vm.named(COMPILABLE, &source)?;
    let source_value = vm.string(&source)?;
    vm.set(object, "#source", source_value)?;
    vm.set(object, "#compiled", source_value)?;
    Ok(Outcome::Success(object))
}

fn decode_string_resolver(
    h: &mut Host,
    vm: &mut Vm,
    meta: &Meta,
    ops: Value,
    input: Value,
) -> Result<Outcome> {
    let from = arg(meta, 1)?;
    let Some(source) = ops_get_string(vm, ops, input)? else {
        return Ok(Outcome::err("Expected string"));
    };
    let source_value = vm.string(&source)?;
    Ok(Outcome::Success(vm.apply(h, from, &[source_value])?))
}

fn decode_range(vm: &mut Vm, ops: Value, meta: &Meta, input: Value) -> Result<Outcome> {
    let min = value_num(vm, arg(meta, 0)?)?.ok_or("range min")?;
    let max = value_num(vm, arg(meta, 1)?)?.ok_or("range max")?;
    let Some(value) = ops_get_number(vm, ops, input)? else {
        return Ok(Outcome::err("Expected number"));
    };
    let value_f = value.as_f64();
    if value_f < min.as_f64() || value_f > max.as_f64() {
        return Ok(Outcome::err("Number out of range"));
    }
    let result = match meta.kind.as_str() {
        "intRange" => {
            let Some(value) = value.as_i64().and_then(|v| i32::try_from(v).ok()) else {
                return Ok(Outcome::err("Expected int"));
            };
            boxed(vm, "java/lang/Integer", I(value))?
        }
        "floatRange" => boxed(vm, "java/lang/Float", F(value_f as f32))?,
        _ => boxed(vm, "java/lang/Double", D(value_f))?,
    };
    Ok(Outcome::Success(result))
}

fn decode_string_range(vm: &mut Vm, ops: Value, meta: &Meta, input: Value) -> Result<Outcome> {
    let (min, max) = if meta.kind == "sizeLimitedString" {
        (0, value_num(vm, arg(meta, 0)?)?.and_then(Num::as_i64).unwrap_or(0))
    } else {
        (
            value_num(vm, arg(meta, 0)?)?.and_then(Num::as_i64).unwrap_or(0),
            value_num(vm, arg(meta, 1)?)?.and_then(Num::as_i64).unwrap_or(i64::MAX),
        )
    };
    let Some(value) = ops_get_string(vm, ops, input)? else {
        return Ok(Outcome::err("Expected string"));
    };
    let length = value.chars().count() as i64;
    if length < min || length > max {
        return Ok(Outcome::err("String length out of range"));
    }
    Ok(Outcome::Success(vm.string(&value)?))
}

fn encode_codec(
    h: &mut Host,
    vm: &mut Vm,
    codec: Value,
    ops: Value,
    value: Value,
    depth: u8,
) -> Result<Outcome> {
    if depth > MAX_DEPTH {
        return Ok(Outcome::err("codec depth"));
    }
    let meta = codec_meta(vm, codec)?;
    if let Some(name) = primitive_name(&meta) {
        return encode_primitive(vm, ops, name, value);
    }
    let outcome = match meta.kind.as_str() {
        "xmap" => {
            let parent = parent_of(&meta)?;
            let inverse = arg(&meta, 1)?;
            let mapped = vm.apply(h, inverse, &[value])?;
            encode_codec(h, vm, parent, ops, mapped, depth + 1)?
        }
        "map" => {
            let parent = parent_of(&meta)?;
            if let Some(inverse) = meta.args.get(1).copied() {
                let mapped = vm.apply(h, inverse, &[value])?;
                encode_codec(h, vm, parent, ops, mapped, depth + 1)?
            } else {
                Outcome::err("Codec.map has no encoder")
            }
        }
        "comapFlatMap" => {
            let parent = parent_of(&meta)?;
            let inverse = arg(&meta, 1)?;
            let mapped = vm.apply(h, inverse, &[value])?;
            encode_codec(h, vm, parent, ops, mapped, depth + 1)?
        }
        "flatXmap" => {
            let parent = parent_of(&meta)?;
            let inverse = arg(&meta, 1)?;
            let result = vm.apply(h, inverse, &[value])?;
            let outcome = result_to_outcome(h, vm, result)?;
            encode_outcome(h, vm, outcome, parent, ops, depth)?
        }
        "flatComapMap" => {
            let parent = parent_of(&meta)?;
            let inverse = arg(&meta, 1)?;
            let result = vm.apply(h, inverse, &[value])?;
            let outcome = result_to_outcome(h, vm, result)?;
            encode_outcome(h, vm, outcome, parent, ops, depth)?
        }
        "flatMap" => {
            let parent = parent_of(&meta)?;
            if let Some(inverse) = meta.args.get(1).copied() {
                let result = vm.apply(h, inverse, &[value])?;
                let outcome = result_to_outcome(h, vm, result)?;
                encode_outcome(h, vm, outcome, parent, ops, depth)?
            } else {
                Outcome::err("Codec.flatMap has no encoder")
            }
        }
        "validate" => {
            let parent = parent_of(&meta)?;
            let validator = arg(&meta, 0)?;
            let result = vm.apply(h, validator, &[value])?;
            match result_to_outcome(h, vm, result)? {
                Outcome::Success(value) => encode_codec(h, vm, parent, ops, value, depth + 1)?,
                Outcome::Partial(value, message) => {
                    match encode_codec(h, vm, parent, ops, value, depth + 1)? {
                        Outcome::Success(value) => Outcome::Partial(value, message),
                        other => other,
                    }
                }
                Outcome::Error(message) => Outcome::Error(message),
            }
        }
        "listOf" | "list" => {
            let (inner, min, max) = list_bounds(vm, &meta)?;
            match value_list(vm, value)? {
                None => Outcome::err("Expected list"),
                Some(items) => {
                    let len = items.len();
                    if len < min || len > max {
                        Outcome::err(format!("List size {len} outside [{min}, {max}]"))
                    } else {
                        let mut encoded = Vec::with_capacity(len);
                        let mut error = None;
                        for item in items {
                            match encode_codec(h, vm, inner, ops, item, depth + 1)? {
                                Outcome::Success(value) | Outcome::Partial(value, _) => {
                                    encoded.push(value);
                                }
                                Outcome::Error(message) => {
                                    error = Some(message);
                                    break;
                                }
                            }
                        }
                        match error {
                            Some(message) => Outcome::Error(message),
                            None => Outcome::Success(ops_create_list(vm, ops, &encoded)?),
                        }
                    }
                }
            }
        }
        "codec" => {
            let parent = parent_of(&meta)?;
            match map_encode(h, vm, parent, ops, value, depth + 1)? {
                MapOutcome::Success(entries) => {
                    Outcome::Success(ops_create_map(vm, ops, &entries)?)
                }
                MapOutcome::Partial(entries, message) => {
                    Outcome::Partial(ops_create_map(vm, ops, &entries)?, message)
                }
                MapOutcome::Error(message) => Outcome::Error(message),
            }
        }
        "unit" => Outcome::Success(ops_create_map(vm, ops, &[])?),
        "pair" => {
            let left = arg(&meta, 0)?;
            let right = arg(&meta, 1)?;
            let Some((first, second)) = pair_parts(vm, value)? else {
                return Ok(Outcome::err("Expected pair"));
            };
            let right_outcome = encode_codec(h, vm, right, ops, second, depth + 1)?;
            match right_outcome {
                Outcome::Success(prefix) | Outcome::Partial(prefix, _) => {
                    let left_meta = codec_meta(vm, left)?;
                    if primitive_name(&left_meta).is_some()
                        && !ops_is_empty(vm, ops, prefix)?
                    {
                        Outcome::err("cannot merge into non-primitive")
                    } else {
                        encode_codec(h, vm, left, ops, first, depth + 1)?
                    }
                }
                Outcome::Error(error) => Outcome::Error(error),
            }
        }
        "either" | "xor" => {
            let left = arg(&meta, 0)?;
            let right = arg(&meta, 1)?;
            if let Some(value) = either_left_value(vm, value) {
                encode_codec(h, vm, left, ops, value, depth + 1)?
            } else if let Some(value) = either_right_value(vm, value) {
                encode_codec(h, vm, right, ops, value, depth + 1)?
            } else {
                Outcome::err("Expected Either")
            }
        }
        "withAlternative" | "alternative" => {
            let (first, _, _) = alternative_parts(vm, &meta)?;
            encode_codec(h, vm, first, ops, value, depth + 1)?
        }
        "promotePartial" => {
            let parent = parent_of(&meta)?;
            encode_codec(h, vm, parent, ops, value, depth + 1)?
        }
        "mapResult" => {
            let parent = parent_of(&meta)?;
            let function = arg(&meta, 0)?;
            let encoded = encode_codec(h, vm, parent, ops, value, depth + 1)?;
            let result = outcome_to_result(vm, encoded)?;
            let mapped = vm.call(
                h,
                function,
                &Method::new(
                    "com/mojang/serialization/Codec$ResultFunction",
                    "coApply",
                    "(Lcom/mojang/serialization/DynamicOps;Ljava/lang/Object;Lcom/mojang/serialization/DataResult;)Lcom/mojang/serialization/DataResult;",
                ),
                &[ops, value, result],
            )?;
            result_to_outcome(h, vm, mapped)?
        }
        "of" => {
            let encoder = arg(&meta, 0)?;
            let result = encode_any(h, vm, encoder, ops, value)?;
            result_to_outcome(h, vm, result)?
        }
        "unboundedMap" | "simpleMap" => {
            let key_codec = arg(&meta, 0)?;
            let value_codec = arg(&meta, 1)?;
            let Some(entries) = value_map(vm, value)? else {
                return Ok(Outcome::err("Expected map"));
            };
            let mut encoded = Vec::with_capacity(entries.len());
            for (key, value) in entries {
                let key = match encode_codec(h, vm, key_codec, ops, key, depth + 1)? {
                    Outcome::Success(key) | Outcome::Partial(key, _) => key,
                    Outcome::Error(message) => return Ok(Outcome::Error(message)),
                };
                let value = match encode_codec(h, vm, value_codec, ops, value, depth + 1)? {
                    Outcome::Success(value) | Outcome::Partial(value, _) => value,
                    Outcome::Error(message) => return Ok(Outcome::Error(message)),
                };
                encoded.push((key, value));
            }
            Outcome::Success(ops_create_map(vm, ops, &encoded)?)
        }
        "dispatchedMap" => {
            let key_codec = arg(&meta, 0)?;
            let value_function = arg(&meta, 1)?;
            let Some(entries) = value_map(vm, value)? else {
                return Ok(Outcome::err("Expected map"));
            };
            let mut encoded = Vec::with_capacity(entries.len());
            for (key, value) in entries {
                let encoded_key = match encode_codec(h, vm, key_codec, ops, key, depth + 1)? {
                    Outcome::Success(key) | Outcome::Partial(key, _) => key,
                    Outcome::Error(message) => return Ok(Outcome::Error(message)),
                };
                let sub = vm.apply(h, value_function, &[key])?;
                let encoded_value = match encode_codec(h, vm, sub, ops, value, depth + 1)? {
                    Outcome::Success(value) | Outcome::Partial(value, _) => value,
                    Outcome::Error(message) => return Ok(Outcome::Error(message)),
                };
                encoded.push((encoded_key, encoded_value));
            }
            Outcome::Success(ops_create_map(vm, ops, &encoded)?)
        }
        "compoundList" => {
            let key_codec = arg(&meta, 0)?;
            let value_codec = arg(&meta, 1)?;
            let Some(items) = value_list(vm, value)? else {
                return Ok(Outcome::err("Expected list"));
            };
            let mut entries = Vec::with_capacity(items.len());
            for item in items {
                let Some((key, value)) = pair_parts(vm, item)? else {
                    return Ok(Outcome::err("Expected pair list"));
                };
                let key = match encode_codec(h, vm, key_codec, ops, key, depth + 1)? {
                    Outcome::Success(key) | Outcome::Partial(key, _) => key,
                    Outcome::Error(message) => return Ok(Outcome::Error(message)),
                };
                let value = match encode_codec(h, vm, value_codec, ops, value, depth + 1)? {
                    Outcome::Success(value) | Outcome::Partial(value, _) => value,
                    Outcome::Error(message) => return Ok(Outcome::Error(message)),
                };
                entries.push((key, value));
            }
            Outcome::Success(ops_create_map(vm, ops, &entries)?)
        }
        "intRange" | "floatRange" | "doubleRange" => encode_range(vm, ops, &meta, value)?,
        "string" | "sizeLimitedString" => encode_string_range(vm, ops, &meta, value)?,
        "orElse" | "orElseGet" => {
            let parent = parent_of(&meta)?;
            encode_codec(h, vm, parent, ops, value, depth + 1)?
        }
        "compilable" | "compilable_identity" => {
            let Some(source) = compilable_source(vm, value)? else {
                return Ok(Outcome::err("Expected CompilableString"));
            };
            Outcome::Success(ops_create_string(vm, ops, &source)?)
        }
        "lazy" | "recursive" => {
            let resolved = resolve_lazy(h, vm, codec, &meta)?;
            encode_codec(h, vm, resolved, ops, value, depth + 1)?
        }
        "stringResolver" => {
            let to = arg(&meta, 0)?;
            let text = vm.apply(h, to, &[value])?;
            let Some(text) = value_string(vm, text)? else {
                return Ok(Outcome::err("string resolver returned non-string"));
            };
            Outcome::Success(ops_create_string(vm, ops, &text)?)
        }
        "passthrough" => {
            let value = if vm.kind(value).ok() == Some(DYNAMIC) {
                vm.obj(value)?.get("#value").unwrap_or(Null)
            } else {
                value
            };
            Outcome::Success(value)
        }
        "dispatch" | "dispatchStable" | "dispatchMap" => {
            encode_dispatch(h, vm, &meta, ops, value, depth + 1)?
        }
        "partialDispatch" => {
            encode_dispatch_partial(h, vm, &meta, ops, value, depth + 1)?
        }
        "dependent" => {
            let parent = parent_of(&meta)?;
            let mut entries = match map_encode(h, vm, parent, ops, value, depth + 1)? {
                MapOutcome::Success(entries) => entries,
                MapOutcome::Partial(entries, message) => {
                    return Ok(Outcome::Partial(ops_create_map(vm, ops, &entries)?, message));
                }
                MapOutcome::Error(message) => return Ok(Outcome::Error(message)),
            };
            let splitter = arg(&meta, 1)?;
            let pair = vm.apply(h, splitter, &[value])?;
            let Some((dependent_value, second_codec)) = pair_parts(vm, pair)? else {
                return Ok(Outcome::err("Expected dependent pair"));
            };
            match map_encode(h, vm, second_codec, ops, dependent_value, depth + 1)? {
                MapOutcome::Success(more) => entries.extend(more),
                MapOutcome::Partial(more, message) => {
                    entries.extend(more);
                    return Ok(Outcome::Partial(ops_create_map(vm, ops, &entries)?, message));
                }
                MapOutcome::Error(message) => return Ok(Outcome::Error(message)),
            }
            Outcome::Success(ops_create_map(vm, ops, &entries)?)
        }
        "Identifier.CODEC" | "net/minecraft/resources/Identifier.CODEC" => {
            let Some(text) = value_string(vm, value)? else {
                return Ok(Outcome::err("Expected Identifier"));
            };
            Outcome::Success(ops_create_string(vm, ops, &text)?)
        }
        "net/minecraft/commands/arguments/NbtPathArgument$NbtPath.CODEC" => {
            let text = vm.text(value)?.to_owned();
            Outcome::Success(ops_create_string(vm, ops, &text)?)
        }
        "net/minecraft/network/chat/ComponentSerialization.CODEC" => {
            let text = vm.text(value)?.to_owned();
            let json = Json::Object(
                [("text".to_owned(), Json::String(text))]
                    .into_iter()
                    .collect(),
            );
            Outcome::Success(json_vm(vm, &json)?)
        }
        _ => {
            let kind = meta.kind.clone();
            return Err(Error::new(format!("unsupported codec {kind}")));
        }
    };
    Ok(outcome)
}

fn encode_range(vm: &mut Vm, ops: Value, meta: &Meta, value: Value) -> Result<Outcome> {
    let min = value_num(vm, arg(meta, 0)?)?.ok_or("range min")?;
    let max = value_num(vm, arg(meta, 1)?)?.ok_or("range max")?;
    let Some(num) = value_num(vm, value)? else {
        return Ok(Outcome::err("Expected number"));
    };
    let value_f = num.as_f64();
    if value_f < min.as_f64() || value_f > max.as_f64() {
        return Ok(Outcome::err("Number out of range"));
    }
    let num = match meta.kind.as_str() {
        "intRange" => Num::Int(num.as_i64().and_then(|v| i32::try_from(v).ok()).unwrap_or(0)),
        "floatRange" => Num::Float(value_f as f32),
        _ => Num::Double(value_f),
    };
    Ok(Outcome::Success(ops_create_num(vm, ops, num)?))
}

fn encode_string_range(vm: &mut Vm, ops: Value, meta: &Meta, value: Value) -> Result<Outcome> {
    let (min, max) = if meta.kind == "sizeLimitedString" {
        (0, value_num(vm, arg(meta, 0)?)?.and_then(Num::as_i64).unwrap_or(0))
    } else {
        (
            value_num(vm, arg(meta, 0)?)?.and_then(Num::as_i64).unwrap_or(0),
            value_num(vm, arg(meta, 1)?)?.and_then(Num::as_i64).unwrap_or(i64::MAX),
        )
    };
    let Some(value) = value_string(vm, value)? else {
        return Ok(Outcome::err("Expected string"));
    };
    let length = value.chars().count() as i64;
    if length < min || length > max {
        return Ok(Outcome::err("String length out of range"));
    }
    Ok(Outcome::Success(ops_create_string(vm, ops, &value)?))
}

fn compilable_source(vm: &Vm, value: Value) -> Result<Option<String>> {
    if vm.kind(value).ok() == Some(COMPILABLE) {
        if let Some(source) = vm.obj(value)?.get("#source") {
            return Ok(Some(vm.text(source)?.to_owned()));
        }
        return Ok(Some(vm.text(value)?.to_owned()));
    }
    value_string(vm, value)
}

fn list_bounds(vm: &Vm, meta: &Meta) -> Result<(Value, usize, usize)> {
    if let Some(parent) = meta.parent {
        let min = meta
            .args
            .first()
            .copied()
            .and_then(|v| value_num(vm, v).ok().flatten())
            .and_then(Num::as_i64)
            .unwrap_or(0)
            .max(0) as usize;
        let max = meta
            .args
            .get(1)
            .copied()
            .and_then(|v| value_num(vm, v).ok().flatten())
            .and_then(Num::as_i64)
            .unwrap_or(i64::MAX)
            .max(min as i64) as usize;
        Ok((parent, min, max))
    } else {
        let inner = arg(meta, 0)?;
        let min = meta
            .args
            .get(1)
            .copied()
            .and_then(|v| value_num(vm, v).ok().flatten())
            .and_then(Num::as_i64)
            .unwrap_or(0)
            .max(0) as usize;
        let max = meta
            .args
            .get(2)
            .copied()
            .and_then(|v| value_num(vm, v).ok().flatten())
            .and_then(Num::as_i64)
            .unwrap_or(i64::MAX)
            .max(min as i64) as usize;
        Ok((inner, min, max))
    }
}

fn optional_field_parts(vm: &Vm, meta: &Meta) -> Result<(bool, Option<Value>)> {
    if meta.args.len() <= 1 {
        return Ok((true, None));
    }
    let mut default = None;
    for value in &meta.args[1..] {
        if !is_lifecycle(vm, *value) {
            default = Some(*value);
            break;
        }
    }
    Ok((default.is_none(), default))
}

fn unit_value(h: &mut Host, vm: &mut Vm, meta: &Meta) -> Result<Value> {
    if let Some(value) = meta.args.first().copied() {
        if vm
            .obj(value)
            .ok()
            .and_then(|obj| obj.lambda.clone())
            .is_some_and(|lambda| lambda.instantiated.starts_with("()"))
        {
            return vm.apply(h, value, &[]);
        }
        return Ok(value);
    }
    if let Some(parent) = meta.parent {
        return unit_value(
            h,
            vm,
            &Meta {
                class: meta.class.clone(),
                kind: meta.kind.clone(),
                args: vec![parent],
                parent: None,
            },
        );
    }
    Ok(Null)
}

fn pair_new(vm: &mut Vm, first: Value, second: Value) -> Result<Value> {
    let pair = vm.alloc(PAIR)?;
    vm.set(pair, "#first", first)?;
    vm.set(pair, "#second", second)?;
    Ok(pair)
}

fn pair_parts(vm: &Vm, value: Value) -> Result<Option<(Value, Value)>> {
    if vm.kind(value).ok() != Some(PAIR) {
        return Ok(None);
    }
    let obj = vm.obj(value)?;
    let (Some(first), Some(second)) = (obj.get("#first"), obj.get("#second")) else {
        return Ok(None);
    };
    Ok(Some((first, second)))
}

fn either_left(vm: &mut Vm, value: Value) -> Result<Value> {
    let either = vm.alloc(EITHER)?;
    vm.set(either, "#left", value)?;
    Ok(either)
}
fn either_right(vm: &mut Vm, value: Value) -> Result<Value> {
    let either = vm.alloc(EITHER)?;
    vm.set(either, "#right", value)?;
    Ok(either)
}
fn either_left_value(vm: &Vm, value: Value) -> Option<Value> {
    if vm.kind(value).ok() != Some(EITHER) {
        return None;
    }
    vm.obj(value).ok().and_then(|obj| obj.get("#left"))
}
fn either_right_value(vm: &Vm, value: Value) -> Option<Value> {
    if vm.kind(value).ok() != Some(EITHER) {
        return None;
    }
    vm.obj(value).ok().and_then(|obj| obj.get("#right"))
}

fn alternative_parts(vm: &Vm, meta: &Meta) -> Result<(Value, Value, Option<Value>)> {
    if let Some(parent) = meta.parent {
        let other = arg(meta, 0)?;
        let mapper = meta.args.get(1).copied();
        Ok((parent, other, mapper))
    } else {
        let first = arg(meta, 0)?;
        let second = arg(meta, 1)?;
        let mapper = meta.args.get(2).copied();
        let _ = vm;
        Ok((first, second, mapper))
    }
}

fn or_else_parts(vm: &mut Vm, meta: &Meta) -> Result<(Value, bool)> {
    let value = if meta.args.len() >= 2 {
        arg(meta, 1)?
    } else {
        arg(meta, 0)?
    };
    let supplier = vm
        .obj(value)
        .ok()
        .and_then(|obj| obj.lambda.clone())
        .is_some_and(|lambda| lambda.instantiated.starts_with("()"));
    Ok((value, supplier))
}

fn resolve_lazy(h: &mut Host, vm: &mut Vm, codec: Value, meta: &Meta) -> Result<Value> {
    if let Some(resolved) = vm.obj(codec)?.get("#resolved") {
        if resolved != Null {
            return Ok(resolved);
        }
    }
    let resolved = match meta.kind.as_str() {
        "lazy" => {
            let supplier = arg(meta, 0)?;
            vm.apply(h, supplier, &[])?
        }
        "recursive" => {
            let function = arg(meta, 1)?;
            let argument = if meta.class == MAP_CODEC {
                codec_new_parent(vm, CODEC, "codec", codec, Vec::new())?
            } else {
                codec
            };
            vm.apply(h, function, &[argument])?
        }
        _ => return Err("invalid lazy codec".into()),
    };
    vm.set(codec, "#resolved", resolved)?;
    Ok(resolved)
}


fn map_codec_new(vm: &mut Vm, kind: &str, args: Vec<Value>) -> Result<Value> {
    codec_new(vm, MAP_CODEC, kind, args)
}

fn map_codec_new_parent(vm: &mut Vm, kind: &str, parent: Value, args: Vec<Value>) -> Result<Value> {
    codec_new_parent(vm, MAP_CODEC, kind, parent, args)
}

fn map_decode(
    h: &mut Host,
    vm: &mut Vm,
    codec: Value,
    ops: Value,
    entries: &[(Value, Value)],
    depth: u8,
) -> Result<Outcome> {
    if depth > MAX_DEPTH {
        return Ok(Outcome::err("map codec depth"));
    }
    let meta = codec_meta(vm, codec)?;
    let outcome = match meta.kind.as_str() {
        "fieldOf" => {
            let parent = parent_of(&meta)?;
            let name = vm.text(arg(&meta, 0)?)?.to_owned();
            match entries_get(vm, ops, entries, &name)? {
                Some(value) => decode_parent(h, vm, parent, ops, value, depth + 1)?,
                None => Outcome::err(format!("No key {name} in map")),
            }
        }
        "optionalFieldOf" | "lenientOptionalFieldOf" => {
            let parent = parent_of(&meta)?;
            let name = vm.text(arg(&meta, 0)?)?.to_owned();
            let (optional_mode, default) = optional_field_parts(vm, &meta)?;
            let lenient = meta.kind == "lenientOptionalFieldOf";
            match entries_get(vm, ops, entries, &name)? {
                Some(value) => match decode_parent(h, vm, parent, ops, value, depth + 1)? {
                    Outcome::Success(value) | Outcome::Partial(value, _) => {
                        if optional_mode {
                            Outcome::Success(optional_new(vm, Some(value))?)
                        } else {
                            Outcome::Success(value)
                        }
                    }
                    Outcome::Error(message) => {
                        if lenient {
                            if optional_mode {
                                Outcome::Success(optional_new(vm, None)?)
                            } else {
                                Outcome::Success(default.unwrap_or(Null))
                            }
                        } else {
                            Outcome::Error(message)
                        }
                    }
                },
                None => {
                    if optional_mode {
                        Outcome::Success(optional_new(vm, None)?)
                    } else {
                        Outcome::Success(default.unwrap_or(Null))
                    }
                }
            }
        }
        "mapPair" => {
            let left = arg(&meta, 0)?;
            let right = arg(&meta, 1)?;
            let left = map_decode(h, vm, left, ops, entries, depth + 1)?;
            let right = map_decode(h, vm, right, ops, entries, depth + 1)?;
            match (left, right) {
                (Outcome::Success(left), Outcome::Success(right)) => {
                    Outcome::Success(pair_new(vm, left, right)?)
                }
                (Outcome::Error(e), _) | (_, Outcome::Error(e)) => Outcome::Error(e),
                (Outcome::Partial(_, e), _) | (_, Outcome::Partial(_, e)) => Outcome::Error(e),
            }
        }
        "mapEither" => {
            let left = arg(&meta, 0)?;
            let right = arg(&meta, 1)?;
            match map_decode(h, vm, left, ops, entries, depth + 1)? {
                Outcome::Success(value) | Outcome::Partial(value, _) => {
                    Outcome::Success(either_left(vm, value)?)
                }
                Outcome::Error(left_error) => match map_decode(h, vm, right, ops, entries, depth + 1)? {
                    Outcome::Success(value) | Outcome::Partial(value, _) => {
                        Outcome::Success(either_right(vm, value)?)
                    }
                    Outcome::Error(right_error) => {
                        Outcome::Error(format!("{left_error}; {right_error}"))
                    }
                },
            }
        }
        "xmap" => {
            let parent = parent_of(&meta)?;
            let first = arg(&meta, 0)?;
            let decoded = map_decode(h, vm, parent, ops, entries, depth + 1)?;
            apply_value_outcome(h, vm, decoded, first)?
        }
        "map" => {
            let parent = parent_of(&meta)?;
            let first = arg(&meta, 0)?;
            let decoded = map_decode(h, vm, parent, ops, entries, depth + 1)?;
            apply_value_outcome(h, vm, decoded, first)?
        }
        "flatXmap" | "flatMap" => {
            let parent = parent_of(&meta)?;
            let first = arg(&meta, 0)?;
            let decoded = map_decode(h, vm, parent, ops, entries, depth + 1)?;
            apply_data_outcome(h, vm, decoded, first)?
        }
        "validate" => {
            let parent = parent_of(&meta)?;
            let validator = arg(&meta, 0)?;
            let decoded = map_decode(h, vm, parent, ops, entries, depth + 1)?;
            apply_data_outcome(h, vm, decoded, validator)?
        }
        "record" => {
            let fields = &meta.args[..meta.args.len().saturating_sub(1)];
            let constructor = meta.args.last().copied().unwrap_or(Null);
            let mut values = Vec::with_capacity(fields.len());
            let mut error = None;
            for field in fields {
                match decode_field(h, vm, *field, ops, entries, depth + 1)? {
                    Outcome::Success(value) | Outcome::Partial(value, _) => values.push(value),
                    Outcome::Error(message) => {
                        error = Some(message);
                        break;
                    }
                }
            }
            match error {
                Some(message) => Outcome::Error(message),
                None => {
                    if constructor == Null {
                        if values.len() == 1 {
                            Outcome::Success(values[0])
                        } else {
                            Outcome::Success(vm.sequence("java/util/ArrayList", &values)?)
                        }
                    } else {
                        Outcome::Success(vm.apply(h, constructor, &values)?)
                    }
                }
            }
        }
        "promotePartial" => {
            let parent = parent_of(&meta)?;
            let consumer = arg(&meta, 0)?;
            match map_decode(h, vm, parent, ops, entries, depth + 1)? {
                Outcome::Partial(value, message) => {
                    let text = vm.string(&message)?;
                    vm.apply(h, consumer, &[text])?;
                    Outcome::Success(value)
                }
                other => other,
            }
        }
        "mapResult" => {
            let parent = parent_of(&meta)?;
            let function = arg(&meta, 0)?;
            let decoded = map_decode(h, vm, parent, ops, entries, depth + 1)?;
            let result = outcome_to_result(vm, decoded)?;
            let map_like = map_like_new(vm, ops, entries.to_vec())?;
            let mapped = vm.call(
                h,
                function,
                &Method::new(
                    "com/mojang/serialization/MapCodec$ResultFunction",
                    "apply",
                    "(Lcom/mojang/serialization/DynamicOps;Lcom/mojang/serialization/MapLike;Lcom/mojang/serialization/DataResult;)Lcom/mojang/serialization/DataResult;",
                ),
                &[ops, map_like, result],
            )?;
            result_to_outcome(h, vm, mapped)?
        }
        "of" => {
            let decoder = arg(&meta, 1)?;
            if vm.kind(decoder).ok() == Some(MAP_CODEC) {
                map_decode(h, vm, decoder, ops, entries, depth + 1)?
            } else {
                let map_like = map_like_new(vm, ops, entries.to_vec())?;
                let result = vm.call(
                    h,
                    decoder,
                    &Method::new(
                        "com/mojang/serialization/MapDecoder",
                        "decode",
                        "(Lcom/mojang/serialization/DynamicOps;Lcom/mojang/serialization/MapLike;)Lcom/mojang/serialization/DataResult;",
                    ),
                    &[ops, map_like],
                )?;
                result_to_outcome(h, vm, result)?
            }
        }
        "assumeMap" => {
            let parent = parent_of(&meta)?;
            let map = ops_create_map(vm, ops, entries)?;
            decode_codec(h, vm, parent, ops, map, depth + 1)?
        }
        "field" | "forGetter" => {
            let parent = parent_of(&meta)?;
            if let Some(getter) = meta.args.first().copied().filter(|v| *v != Null) {
                let _ = getter;
            }
            map_decode(h, vm, parent, ops, entries, depth + 1)?
        }
        "point" | "stable" | "deprecated" => {
            Outcome::Success(arg(&meta, 0)?)
        }
        "unit" => Outcome::Success(unit_value(h, vm, &meta)?),
        "codec" => {
            let parent = parent_of(&meta)?;
            let map = ops_create_map(vm, ops, entries)?;
            decode_codec(h, vm, parent, ops, map, depth + 1)?
        }
        "withAlternative" | "alternative" => {
            let (first, second, mapper) = alternative_parts(vm, &meta)?;
            match map_decode(h, vm, first, ops, entries, depth + 1)? {
                Outcome::Success(value) | Outcome::Partial(value, _) => Outcome::Success(value),
                Outcome::Error(first_error) => match map_decode(h, vm, second, ops, entries, depth + 1)? {
                    Outcome::Success(value) | Outcome::Partial(value, _) => {
                        if let Some(mapper) = mapper {
                            apply_value_outcome(h, vm, Outcome::Success(value), mapper)?
                        } else {
                            Outcome::Success(value)
                        }
                    }
                    Outcome::Error(second_error) => Outcome::Error(format!("{first_error}; {second_error}")),
                },
            }
        }
        "orElse" | "orElseGet" => {
            let parent = parent_of(&meta)?;
            match map_decode(h, vm, parent, ops, entries, depth + 1)? {
                Outcome::Success(value) | Outcome::Partial(value, _) => Outcome::Success(value),
                Outcome::Error(_) => {
                    let (default, supplier) = or_else_parts(vm, &meta)?;
                    if supplier {
                        Outcome::Success(vm.apply(h, default, &[])?)
                    } else {
                        Outcome::Success(default)
                    }
                }
            }
        }
        "dispatchMap" | "dispatch" => {
            let parent = parent_of(&meta)?;
            let type_getter = arg(&meta, 0)?;
            let codec_getter = arg(&meta, 1)?;
            let type_value = match map_decode(h, vm, parent, ops, entries, depth + 1)? {
                Outcome::Success(value) | Outcome::Partial(value, _) => value,
                Outcome::Error(message) => return Ok(Outcome::Error(message)),
            };
            let _ = type_getter;
            let sub = vm.apply(h, codec_getter, &[type_value])?;
            map_decode(h, vm, sub, ops, entries, depth + 1)?
        }
        "partialDispatch" => {
            let parent = parent_of(&meta)?;
            let type_getter = arg(&meta, 0)?;
            let codec_getter = arg(&meta, 1)?;
            let type_value = match map_decode(h, vm, parent, ops, entries, depth + 1)? {
                Outcome::Success(value) | Outcome::Partial(value, _) => value,
                Outcome::Error(message) => return Ok(Outcome::Error(message)),
            };
            let type_result = vm.apply(h, type_getter, &[type_value])?;
            let type_value = match result_to_outcome(h, vm, type_result)? {
                Outcome::Success(value) | Outcome::Partial(value, _) => value,
                Outcome::Error(message) => return Ok(Outcome::Error(message)),
            };
            let sub_result = vm.apply(h, codec_getter, &[type_value])?;
            let sub = match result_to_outcome(h, vm, sub_result)? {
                Outcome::Success(value) | Outcome::Partial(value, _) => value,
                Outcome::Error(message) => return Ok(Outcome::Error(message)),
            };
            map_decode(h, vm, sub, ops, entries, depth + 1)?
        }
        "dependent" => {
            let parent = parent_of(&meta)?;
            let value = match map_decode(h, vm, parent, ops, entries, depth + 1)? {
                Outcome::Success(value) | Outcome::Partial(value, _) => value,
                Outcome::Error(message) => return Ok(Outcome::Error(message)),
            };
            let splitter = arg(&meta, 1)?;
            let combiner = arg(&meta, 2)?;
            let pair = vm.apply(h, splitter, &[value])?;
            let Some((_, second_codec)) = pair_parts(vm, pair)? else {
                return Ok(Outcome::err("Expected dependent pair"));
            };
            let dependent_value = match map_decode(h, vm, second_codec, ops, entries, depth + 1)? {
                Outcome::Success(value) | Outcome::Partial(value, _) => value,
                Outcome::Error(message) => return Ok(Outcome::Error(message)),
            };
            Outcome::Success(vm.apply(h, combiner, &[value, dependent_value])?)
        }
        "unboundedMap" | "simpleMap" => {
            let key_codec = arg(&meta, 0)?;
            let value_codec = arg(&meta, 1)?;
            let mut values = Vec::with_capacity(entries.len());
            for (key, value) in entries {
                let decoded_key = match decode_codec(h, vm, key_codec, ops, *key, depth + 1)? {
                    Outcome::Success(value) | Outcome::Partial(value, _) => value,
                    Outcome::Error(message) => return Ok(Outcome::Error(message)),
                };
                let decoded_value = match decode_codec(h, vm, value_codec, ops, *value, depth + 1)? {
                    Outcome::Success(value) | Outcome::Partial(value, _) => value,
                    Outcome::Error(message) => return Ok(Outcome::Error(message)),
                };
                values.push((decoded_key, decoded_value));
            }
            Outcome::Success(ops_create_map(vm, ops, &values)?)
        }
        "map_codec" => {
            let parent = parent_of(&meta)?;
            map_decode(h, vm, parent, ops, entries, depth + 1)?
        }
        "create" | "mapCodec" => {
            let factory = arg(&meta, 0)?;
            let instance = vm.alloc(RECORD_INSTANCE)?;
            let app = vm.apply(h, factory, &[instance])?;
            let resolved = record_build_map_codec(vm, app)?;
            map_decode(h, vm, resolved, ops, entries, depth + 1)?
        }
        "lazy" | "recursive" => {
            let resolved = resolve_lazy(h, vm, codec, &meta)?;
            map_decode(h, vm, resolved, ops, entries, depth + 1)?
        }
        _ => {
            let kind = meta.kind.clone();
            return Err(Error::new(format!("unsupported map codec {kind}")));
        }
    };
    Ok(outcome)
}

fn map_encode(
    h: &mut Host,
    vm: &mut Vm,
    codec: Value,
    ops: Value,
    value: Value,
    depth: u8,
) -> Result<MapOutcome> {
    if depth > MAX_DEPTH {
        return Ok(MapOutcome::err("map codec depth"));
    }
    let meta = codec_meta(vm, codec)?;
    let outcome = match meta.kind.as_str() {
        "fieldOf" => {
            let parent = parent_of(&meta)?;
            let name = arg(&meta, 0)?;
            match encode_parent(h, vm, parent, ops, value, depth + 1)? {
                Outcome::Success(encoded) => {
                    let key = ops_create_string(vm, ops, &vm.text(name)?.to_owned())?;
                    MapOutcome::Success(vec![(key, encoded)])
                }
                Outcome::Partial(encoded, message) => {
                    let key = ops_create_string(vm, ops, &vm.text(name)?.to_owned())?;
                    MapOutcome::Partial(vec![(key, encoded)], message)
                }
                Outcome::Error(message) => MapOutcome::Error(message),
            }
        }
        "optionalFieldOf" | "lenientOptionalFieldOf" => {
            let parent = parent_of(&meta)?;
            let name = arg(&meta, 0)?;
            let (optional_mode, default) = optional_field_parts(vm, &meta)?;
            let encoded_value = if optional_mode {
                if vm.kind(value).ok() == Some(OPTIONAL) {
                    vm.obj(value)?.get("#some")
                } else if value == Null {
                    None
                } else {
                    return Ok(MapOutcome::err("Expected Optional"));
                }
            } else if default.is_some_and(|default| values_equal(vm, value, default)) {
                None
            } else {
                Some(value)
            };
            match encoded_value {
                None => MapOutcome::Success(Vec::new()),
                Some(value) => match encode_parent(h, vm, parent, ops, value, depth + 1)? {
                    Outcome::Success(encoded) => {
                        let key = ops_create_string(vm, ops, &vm.text(name)?.to_owned())?;
                        MapOutcome::Success(vec![(key, encoded)])
                    }
                    Outcome::Partial(encoded, message) => {
                        let key = ops_create_string(vm, ops, &vm.text(name)?.to_owned())?;
                        MapOutcome::Partial(vec![(key, encoded)], message)
                    }
                    Outcome::Error(message) => MapOutcome::Error(message),
                },
            }
        }
        "mapPair" => {
            let left = arg(&meta, 0)?;
            let right = arg(&meta, 1)?;
            let Some((first, second)) = pair_parts(vm, value)? else {
                return Ok(MapOutcome::err("Expected pair"));
            };
            let mut entries = match map_encode(h, vm, right, ops, second, depth + 1)? {
                MapOutcome::Success(entries) => entries,
                MapOutcome::Partial(entries, message) => return Ok(MapOutcome::Partial(entries, message)),
                MapOutcome::Error(message) => return Ok(MapOutcome::Error(message)),
            };
            match map_encode(h, vm, left, ops, first, depth + 1)? {
                MapOutcome::Success(left) => entries.extend(left),
                MapOutcome::Partial(left, message) => {
                    entries.extend(left);
                    return Ok(MapOutcome::Partial(entries, message));
                }
                MapOutcome::Error(message) => return Ok(MapOutcome::Error(message)),
            }
            MapOutcome::Success(entries)
        }
        "mapEither" => {
            let left = arg(&meta, 0)?;
            let right = arg(&meta, 1)?;
            if let Some(value) = either_left_value(vm, value) {
                map_encode(h, vm, left, ops, value, depth + 1)?
            } else if let Some(value) = either_right_value(vm, value) {
                map_encode(h, vm, right, ops, value, depth + 1)?
            } else {
                MapOutcome::err("Expected Either")
            }
        }
        "xmap" => {
            let parent = parent_of(&meta)?;
            let inverse = arg(&meta, 1)?;
            let mapped = vm.apply(h, inverse, &[value])?;
            map_encode(h, vm, parent, ops, mapped, depth + 1)?
        }
        "map" => {
            let parent = parent_of(&meta)?;
            if let Some(inverse) = meta.args.get(1).copied() {
                let mapped = vm.apply(h, inverse, &[value])?;
                map_encode(h, vm, parent, ops, mapped, depth + 1)?
            } else {
                MapOutcome::err("MapCodec.map has no encoder")
            }
        }
        "flatXmap" | "flatMap" => {
            let parent = parent_of(&meta)?;
            let inverse = arg(&meta, 1)?;
            let result = vm.apply(h, inverse, &[value])?;
            let mapped = result_to_outcome(h, vm, result)?;
            match mapped {
                Outcome::Success(value) => map_encode(h, vm, parent, ops, value, depth + 1)?,
                Outcome::Partial(value, message) => {
                    match map_encode(h, vm, parent, ops, value, depth + 1)? {
                        MapOutcome::Success(entries) | MapOutcome::Partial(entries, _) => {
                            MapOutcome::Partial(entries, message)
                        }
                        MapOutcome::Error(error) => MapOutcome::Error(error),
                    }
                }
                Outcome::Error(message) => MapOutcome::Error(message),
            }
        }
        "validate" => {
            let parent = parent_of(&meta)?;
            let validator = arg(&meta, 0)?;
            let result = vm.apply(h, validator, &[value])?;
            match result_to_outcome(h, vm, result)? {
                Outcome::Success(value) => map_encode(h, vm, parent, ops, value, depth + 1)?,
                Outcome::Partial(value, message) => {
                    match map_encode(h, vm, parent, ops, value, depth + 1)? {
                        MapOutcome::Success(entries) | MapOutcome::Partial(entries, _) => {
                            MapOutcome::Partial(entries, message)
                        }
                        MapOutcome::Error(error) => MapOutcome::Error(error),
                    }
                }
                Outcome::Error(message) => MapOutcome::Error(message),
            }
        }
        "record" => {
            let fields = &meta.args[..meta.args.len().saturating_sub(1)];
            let constructor = meta.args.last().copied().unwrap_or(Null);
            if constructor == Null && fields.len() == 1 {
                encode_field(h, vm, fields[0], ops, value, depth + 1)?
            } else {
                let mut entries = Vec::new();
                for field in fields {
                    match encode_field(h, vm, *field, ops, value, depth + 1)? {
                        MapOutcome::Success(more) => entries.extend(more),
                        MapOutcome::Partial(more, message) => {
                            entries.extend(more);
                            return Ok(MapOutcome::Partial(entries, message));
                        }
                        MapOutcome::Error(message) => return Ok(MapOutcome::Error(message)),
                    }
                }
                MapOutcome::Success(entries)
            }
        }
        "field" | "forGetter" => {
            let parent = parent_of(&meta)?;
            let value = if let Some(getter) = meta.args.first().copied().filter(|v| *v != Null) {
                vm.apply(h, getter, &[value])?
            } else {
                value
            };
            map_encode(h, vm, parent, ops, value, depth + 1)?
        }
        "point" | "stable" | "deprecated" | "unit" => MapOutcome::Success(Vec::new()),
        "codec" => {
            let parent = parent_of(&meta)?;
            match encode_codec(h, vm, parent, ops, value, depth + 1)? {
                Outcome::Success(value) | Outcome::Partial(value, _) => {
                    match ops_get_map(vm, ops, value)? {
                        Some(entries) => MapOutcome::Success(entries),
                        None => MapOutcome::err("Expected map"),
                    }
                }
                Outcome::Error(message) => MapOutcome::Error(message),
            }
        }
        "promotePartial" => {
            let parent = parent_of(&meta)?;
            map_encode(h, vm, parent, ops, value, depth + 1)?
        }
        "mapResult" => {
            let parent = parent_of(&meta)?;
            let function = arg(&meta, 0)?;
            let entries = match map_encode(h, vm, parent, ops, value, depth + 1)? {
                MapOutcome::Success(entries) | MapOutcome::Partial(entries, _) => entries,
                MapOutcome::Error(message) => return Ok(MapOutcome::Error(message)),
            };
            let builder = builder_new(vm, RECORD_BUILDER, ops)?;
            for (key, entry) in &entries {
                builder_push(vm, builder, &[*key, *entry])?;
            }
            let returned = vm.call(
                h,
                function,
                &Method::new(
                    "com/mojang/serialization/MapCodec$ResultFunction",
                    "coApply",
                    "(Lcom/mojang/serialization/DynamicOps;Ljava/lang/Object;Lcom/mojang/serialization/RecordBuilder;)Lcom/mojang/serialization/RecordBuilder;",
                ),
                &[ops, value, builder],
            )?;
            let prefix = ops_empty(vm, ops)?;
            let result = builder_build(h, vm, returned, prefix, false)?;
            match result_to_outcome(h, vm, result)? {
                Outcome::Success(map) | Outcome::Partial(map, _) => {
                    let entries = ops_get_map(vm, ops, map)?.unwrap_or_default();
                    MapOutcome::Success(entries)
                }
                Outcome::Error(message) => MapOutcome::Error(message),
            }
        }
        "of" => {
            let encoder = arg(&meta, 0)?;
            if vm.kind(encoder).ok() == Some(MAP_CODEC) {
                map_encode(h, vm, encoder, ops, value, depth + 1)?
            } else {
                let builder = builder_new(vm, RECORD_BUILDER, ops)?;
                let returned = vm.call(
                    h,
                    encoder,
                    &Method::new(
                        "com/mojang/serialization/MapEncoder",
                        "encode",
                        "(Ljava/lang/Object;Lcom/mojang/serialization/DynamicOps;Lcom/mojang/serialization/RecordBuilder;)Lcom/mojang/serialization/RecordBuilder;",
                    ),
                    &[value, ops, builder],
                )?;
                let prefix = ops_empty(vm, ops)?;
                let result = builder_build(h, vm, returned, prefix, false)?;
                match result_to_outcome(h, vm, result)? {
                    Outcome::Success(map) | Outcome::Partial(map, _) => {
                        let entries = ops_get_map(vm, ops, map)?.unwrap_or_default();
                        MapOutcome::Success(entries)
                    }
                    Outcome::Error(message) => MapOutcome::Error(message),
                }
            }
        }
        "assumeMap" => {
            let parent = parent_of(&meta)?;
            let encoded = encode_codec(h, vm, parent, ops, value, depth + 1)?;
            match encoded {
                Outcome::Success(value) | Outcome::Partial(value, _) => {
                    match ops_get_map(vm, ops, value)? {
                        Some(entries) => MapOutcome::Success(entries),
                        None => MapOutcome::err("Expected map"),
                    }
                }
                Outcome::Error(message) => MapOutcome::Error(message),
            }
        }
        "withAlternative" | "alternative" => {
            let (first, _, _) = alternative_parts(vm, &meta)?;
            map_encode(h, vm, first, ops, value, depth + 1)?
        }
        "orElse" | "orElseGet" => {
            let parent = parent_of(&meta)?;
            map_encode(h, vm, parent, ops, value, depth + 1)?
        }
        "dispatchMap" | "dispatch" => {
            let parent = parent_of(&meta)?;
            let type_getter = arg(&meta, 0)?;
            let codec_getter = arg(&meta, 1)?;
            let type_value = vm.apply(h, type_getter, &[value])?;
            let sub = vm.apply(h, codec_getter, &[type_value])?;
            let mut entries = match map_encode(h, vm, sub, ops, value, depth + 1)? {
                MapOutcome::Success(entries) => entries,
                MapOutcome::Partial(entries, message) => return Ok(MapOutcome::Partial(entries, message)),
                MapOutcome::Error(message) => return Ok(MapOutcome::Error(message)),
            };
            match map_encode(h, vm, parent, ops, type_value, depth + 1)? {
                MapOutcome::Success(more) => entries.extend(more),
                MapOutcome::Partial(more, message) => {
                    entries.extend(more);
                    return Ok(MapOutcome::Partial(entries, message));
                }
                MapOutcome::Error(message) => return Ok(MapOutcome::Error(message)),
            }
            MapOutcome::Success(entries)
        }
        "partialDispatch" => {
            let parent = parent_of(&meta)?;
            let type_getter = arg(&meta, 0)?;
            let codec_getter = arg(&meta, 1)?;
            let type_result = vm.apply(h, type_getter, &[value])?;
            let type_value = match result_to_outcome(h, vm, type_result)? {
                Outcome::Success(value) | Outcome::Partial(value, _) => value,
                Outcome::Error(message) => return Ok(MapOutcome::Error(message)),
            };
            let sub_result = vm.apply(h, codec_getter, &[type_value])?;
            let sub = match result_to_outcome(h, vm, sub_result)? {
                Outcome::Success(value) | Outcome::Partial(value, _) => value,
                Outcome::Error(message) => return Ok(MapOutcome::Error(message)),
            };
            let mut entries = match map_encode(h, vm, sub, ops, value, depth + 1)? {
                MapOutcome::Success(entries) => entries,
                MapOutcome::Partial(entries, message) => return Ok(MapOutcome::Partial(entries, message)),
                MapOutcome::Error(message) => return Ok(MapOutcome::Error(message)),
            };
            match map_encode(h, vm, parent, ops, type_value, depth + 1)? {
                MapOutcome::Success(more) => entries.extend(more),
                MapOutcome::Partial(more, message) => {
                    entries.extend(more);
                    return Ok(MapOutcome::Partial(entries, message));
                }
                MapOutcome::Error(message) => return Ok(MapOutcome::Error(message)),
            }
            MapOutcome::Success(entries)
        }
        "dependent" => {
            let parent = parent_of(&meta)?;
            let mut entries = match map_encode(h, vm, parent, ops, value, depth + 1)? {
                MapOutcome::Success(entries) => entries,
                MapOutcome::Partial(entries, message) => return Ok(MapOutcome::Partial(entries, message)),
                MapOutcome::Error(message) => return Ok(MapOutcome::Error(message)),
            };
            let splitter = arg(&meta, 1)?;
            let pair = vm.apply(h, splitter, &[value])?;
            let Some((dependent_value, second_codec)) = pair_parts(vm, pair)? else {
                return Ok(MapOutcome::err("Expected dependent pair"));
            };
            match map_encode(h, vm, second_codec, ops, dependent_value, depth + 1)? {
                MapOutcome::Success(more) => entries.extend(more),
                MapOutcome::Partial(more, message) => {
                    entries.extend(more);
                    return Ok(MapOutcome::Partial(entries, message));
                }
                MapOutcome::Error(message) => return Ok(MapOutcome::Error(message)),
            }
            MapOutcome::Success(entries)
        }
        "unboundedMap" | "simpleMap" => {
            let key_codec = arg(&meta, 0)?;
            let value_codec = arg(&meta, 1)?;
            let Some(entries) = value_map(vm, value)? else {
                return Ok(MapOutcome::err("Expected map"));
            };
            let mut encoded = Vec::with_capacity(entries.len());
            for (key, value) in entries {
                let key = match encode_codec(h, vm, key_codec, ops, key, depth + 1)? {
                    Outcome::Success(value) | Outcome::Partial(value, _) => value,
                    Outcome::Error(message) => return Ok(MapOutcome::Error(message)),
                };
                let value = match encode_codec(h, vm, value_codec, ops, value, depth + 1)? {
                    Outcome::Success(value) | Outcome::Partial(value, _) => value,
                    Outcome::Error(message) => return Ok(MapOutcome::Error(message)),
                };
                encoded.push((key, value));
            }
            MapOutcome::Success(encoded)
        }
        "map_codec" => {
            let parent = parent_of(&meta)?;
            map_encode(h, vm, parent, ops, value, depth + 1)?
        }
        "create" | "mapCodec" => {
            let factory = arg(&meta, 0)?;
            let instance = vm.alloc(RECORD_INSTANCE)?;
            let app = vm.apply(h, factory, &[instance])?;
            let resolved = record_build_map_codec(vm, app)?;
            map_encode(h, vm, resolved, ops, value, depth + 1)?
        }
        "lazy" | "recursive" => {
            let resolved = resolve_lazy(h, vm, codec, &meta)?;
            map_encode(h, vm, resolved, ops, value, depth + 1)?
        }
        _ => {
            let kind = meta.kind.clone();
            return Err(Error::new(format!("unsupported map codec {kind}")));
        }
    };
    Ok(outcome)
}

fn decode_parent(
    h: &mut Host,
    vm: &mut Vm,
    parent: Value,
    ops: Value,
    value: Value,
    depth: u8,
) -> Result<Outcome> {
    if vm.kind(parent).ok() == Some(MAP_CODEC) {
        let Some(entries) = ops_get_map(vm, ops, value)? else {
            return Ok(Outcome::err("Expected map"));
        };
        map_decode(h, vm, parent, ops, &entries, depth)
    } else {
        decode_codec(h, vm, parent, ops, value, depth)
    }
}

fn encode_parent(
    h: &mut Host,
    vm: &mut Vm,
    parent: Value,
    ops: Value,
    value: Value,
    depth: u8,
) -> Result<Outcome> {
    if vm.kind(parent).ok() == Some(MAP_CODEC) {
        match map_encode(h, vm, parent, ops, value, depth)? {
            MapOutcome::Success(entries) => Ok(Outcome::Success(ops_create_map(vm, ops, &entries)?)),
            MapOutcome::Partial(entries, message) => {
                Ok(Outcome::Partial(ops_create_map(vm, ops, &entries)?, message))
            }
            MapOutcome::Error(message) => Ok(Outcome::Error(message)),
        }
    } else {
        encode_codec(h, vm, parent, ops, value, depth)
    }
}

fn field_parts(vm: &Vm, field: Value) -> Result<(Value, Option<Value>, Option<Value>)> {
    let meta = codec_meta(vm, field)?;
    if meta.class == RECORD || meta.class == MAP_CODEC || meta.class == CODEC {
        match meta.kind.as_str() {
            "field" | "forGetter" => {
                let parent = parent_of(&meta)?;
                let getter = meta.args.first().copied().filter(|value| *value != Null);
                return Ok((parent, getter, None));
            }
            "point" | "stable" | "deprecated" => {
                return Ok((Null, None, Some(arg(&meta, 0)?)));
            }
            _ => {}
        }
    }
    Ok((field, None, None))
}

fn decode_field(
    h: &mut Host,
    vm: &mut Vm,
    field: Value,
    ops: Value,
    entries: &[(Value, Value)],
    depth: u8,
) -> Result<Outcome> {
    let (map_codec, _getter, constant) = field_parts(vm, field)?;
    if let Some(constant) = constant {
        return Ok(Outcome::Success(constant));
    }
    if map_codec == Null {
        return Ok(Outcome::Success(Null));
    }
    map_decode(h, vm, map_codec, ops, entries, depth)
}

fn encode_field(
    h: &mut Host,
    vm: &mut Vm,
    field: Value,
    ops: Value,
    record: Value,
    depth: u8,
) -> Result<MapOutcome> {
    let (map_codec, getter, constant) = field_parts(vm, field)?;
    if constant.is_some() || map_codec == Null {
        return Ok(MapOutcome::Success(Vec::new()));
    }
    let value = if let Some(getter) = getter {
        vm.apply(h, getter, &[record])?
    } else {
        record
    };
    map_encode(h, vm, map_codec, ops, value, depth)
}

fn decode_record_fields(
    h: &mut Host,
    vm: &mut Vm,
    fields: &[Value],
    ops: Value,
    input: Value,
    depth: u8,
) -> Result<Outcome> {
    let Some(entries) = ops_get_map(vm, ops, input)? else {
        return Ok(Outcome::err("Expected map"));
    };
    let mut values = Vec::with_capacity(fields.len());
    for field in fields {
        match decode_field(h, vm, *field, ops, &entries, depth)? {
            Outcome::Success(value) | Outcome::Partial(value, _) => values.push(value),
            Outcome::Error(message) => return Ok(Outcome::Error(message)),
        }
    }
    Ok(Outcome::Success(vm.sequence("java/util/ArrayList", &values)?))
}

fn record_build_map_codec(vm: &mut Vm, app: Value) -> Result<Value> {
    let meta = codec_meta(vm, app)?;
    if meta.class == MAP_CODEC {
        return Ok(app);
    }
    match meta.kind.as_str() {
        "record" => Ok(app),
        "app" => {
            let args = meta.args.clone();
            if args.is_empty() {
                return Err("record app has no constructor".into());
            }
            let object = vm.sequence(MAP_CODEC, &args)?;
            vm.obj_mut(object)?.text = "record".into();
            Ok(object)
        }
        "field" | "forGetter" | "point" | "stable" | "deprecated" => {
            let fields = vm.sequence("[Ljava/lang/Object;", &[app])?;
            let object = vm.sequence(MAP_CODEC, &[fields, Null])?;
            vm.obj_mut(object)?.text = "record".into();
            Ok(object)
        }
        _ => Ok(app),
    }
}

fn record_app_from(vm: &mut Vm, fields: Vec<Value>, constructor: Value) -> Result<Value> {
    let mut args = fields;
    args.push(constructor);
    codec_new(vm, RECORD, "app", args)
}

fn products_class(name: &str) -> Option<usize> {
    let rest = name.strip_prefix("com/mojang/datafixers/Products$P")?;
    rest.parse::<usize>().ok()
}

fn products_fields(vm: &Vm, value: Value) -> Result<Vec<Value>> {
    let class = vm.kind(value)?;
    if products_class(class).is_some() || class == "com/mojang/serialization/codecs/RecordCodecBuilder$Group" {
        Ok(vm.obj(value)?.elements.clone())
    } else {
        Ok(vec![value])
    }
}

fn products_apply(
    h: &mut Host,
    vm: &mut Vm,
    fields: &[Value],
    constructor: Value,
) -> Result<Value> {
    let mut normalized = Vec::with_capacity(fields.len());
    for field in fields {
        let meta = codec_meta(vm, *field)?;
        if meta.class == PRODUCTS || meta.kind == "group" || products_class(&meta.class).is_some() {
            normalized.extend(products_fields(vm, *field)?);
        } else {
            normalized.push(*field);
        }
    }
    let _ = h;
    record_app_from(vm, normalized, constructor)
}

fn decode_dispatch(
    h: &mut Host,
    vm: &mut Vm,
    meta: &Meta,
    ops: Value,
    input: Value,
    depth: u8,
) -> Result<Outcome> {
    let parent = parent_of(meta)?;
    let Some(entries) = ops_get_map(vm, ops, input)? else {
        return Ok(Outcome::err("Expected map"));
    };
    let type_value = match map_decode(h, vm, parent, ops, &entries, depth)? {
        Outcome::Success(value) | Outcome::Partial(value, _) => value,
        Outcome::Error(message) => return Ok(Outcome::Error(message)),
    };
    let codec_getter = arg(meta, 1)?;
    let sub = vm.apply(h, codec_getter, &[type_value])?;
    map_decode(h, vm, sub, ops, &entries, depth + 1)
}

fn encode_dispatch(
    h: &mut Host,
    vm: &mut Vm,
    meta: &Meta,
    ops: Value,
    value: Value,
    depth: u8,
) -> Result<Outcome> {
    let parent = parent_of(meta)?;
    let type_getter = arg(meta, 0)?;
    let codec_getter = arg(meta, 1)?;
    let type_value = vm.apply(h, type_getter, &[value])?;
    let sub = vm.apply(h, codec_getter, &[type_value])?;
    let mut entries = match map_encode(h, vm, sub, ops, value, depth + 1)? {
        MapOutcome::Success(entries) => entries,
        MapOutcome::Partial(entries, message) => {
            return Ok(Outcome::Partial(ops_create_map(vm, ops, &entries)?, message));
        }
        MapOutcome::Error(message) => return Ok(Outcome::Error(message)),
    };
    match map_encode(h, vm, parent, ops, type_value, depth)? {
        MapOutcome::Success(more) => entries.extend(more),
        MapOutcome::Partial(more, message) => {
            entries.extend(more);
            return Ok(Outcome::Partial(ops_create_map(vm, ops, &entries)?, message));
        }
        MapOutcome::Error(message) => return Ok(Outcome::Error(message)),
    }
    Ok(Outcome::Success(ops_create_map(vm, ops, &entries)?))
}

fn decode_dispatch_partial(
    h: &mut Host,
    vm: &mut Vm,
    meta: &Meta,
    ops: Value,
    input: Value,
    depth: u8,
) -> Result<Outcome> {
    let parent = parent_of(meta)?;
    let Some(entries) = ops_get_map(vm, ops, input)? else {
        return Ok(Outcome::err("Expected map"));
    };
    let type_value = match map_decode(h, vm, parent, ops, &entries, depth)? {
        Outcome::Success(value) | Outcome::Partial(value, _) => value,
        Outcome::Error(message) => return Ok(Outcome::Error(message)),
    };
    let type_getter = arg(meta, 0)?;
    let codec_getter = arg(meta, 1)?;
    let type_result = vm.apply(h, type_getter, &[type_value])?;
    let type_value = match result_to_outcome(h, vm, type_result)? {
        Outcome::Success(value) | Outcome::Partial(value, _) => value,
        Outcome::Error(message) => return Ok(Outcome::Error(message)),
    };
    let sub_result = vm.apply(h, codec_getter, &[type_value])?;
    let sub = match result_to_outcome(h, vm, sub_result)? {
        Outcome::Success(value) | Outcome::Partial(value, _) => value,
        Outcome::Error(message) => return Ok(Outcome::Error(message)),
    };
    map_decode(h, vm, sub, ops, &entries, depth + 1)
}

fn encode_dispatch_partial(
    h: &mut Host,
    vm: &mut Vm,
    meta: &Meta,
    ops: Value,
    value: Value,
    depth: u8,
) -> Result<Outcome> {
    let parent = parent_of(meta)?;
    let type_getter = arg(meta, 0)?;
    let codec_getter = arg(meta, 1)?;
    let type_result = vm.apply(h, type_getter, &[value])?;
    let type_value = match result_to_outcome(h, vm, type_result)? {
        Outcome::Success(value) | Outcome::Partial(value, _) => value,
        Outcome::Error(message) => return Ok(Outcome::Error(message)),
    };
    let sub_result = vm.apply(h, codec_getter, &[type_value])?;
    let sub = match result_to_outcome(h, vm, sub_result)? {
        Outcome::Success(value) | Outcome::Partial(value, _) => value,
        Outcome::Error(message) => return Ok(Outcome::Error(message)),
    };
    let mut entries = match map_encode(h, vm, sub, ops, value, depth + 1)? {
        MapOutcome::Success(entries) => entries,
        MapOutcome::Partial(entries, message) => {
            return Ok(Outcome::Partial(ops_create_map(vm, ops, &entries)?, message));
        }
        MapOutcome::Error(message) => return Ok(Outcome::Error(message)),
    };
    match map_encode(h, vm, parent, ops, type_value, depth)? {
        MapOutcome::Success(more) => entries.extend(more),
        MapOutcome::Partial(more, message) => {
            entries.extend(more);
            return Ok(Outcome::Partial(ops_create_map(vm, ops, &entries)?, message));
        }
        MapOutcome::Error(message) => return Ok(Outcome::Error(message)),
    }
    Ok(Outcome::Success(ops_create_map(vm, ops, &entries)?))
}

pub(super) fn field(vm: &mut Vm, m: &Method) -> Result<Option<Value>> {
    let c = m.owner.as_str();
    let n = m.name.as_str();
    let value = match (c, n) {
        (CODEC, "BOOL" | "BYTE" | "SHORT" | "INT" | "LONG" | "FLOAT" | "DOUBLE" | "STRING"
            | "BYTE_BUFFER" | "INT_STREAM" | "LONG_STREAM")
            if m.desc.ends_with("/PrimitiveCodec;") =>
        {
            vm.intern(PRIMITIVE, n)?
        }
        (CODEC, "PASSTHROUGH") => codec_new(vm, CODEC, "passthrough", Vec::new())?,
        (CODEC, "EMPTY") => {
            let unit = vm.intern("com/mojang/datafixers/util/Unit", "INSTANCE")?;
            map_codec_new(vm, "unit", vec![unit])?
        }
        (JSON_OPS, "INSTANCE") => json_ops_value(vm, false)?,
        (JSON_OPS, "COMPRESSED") => json_ops_value(vm, true)?,
        (NBT_OPS, "INSTANCE") => nbt_ops_value(vm)?,
        (JAVA_OPS, "INSTANCE") => java_ops_value(vm)?,
        (NULL_OPS, "INSTANCE") => null_ops_value(vm)?,
        (MAP_LIKE, "EMPTY") => map_like_new(vm, Null, Vec::new())?,
        (
            "net/minecraft/commands/arguments/selector/EntitySelector",
            "COMPILABLE_CODEC",
        ) => codec_new(vm, CODEC, "compilable_identity", Vec::new())?,
        _ => return Ok(None),
    };
    Ok(Some(value))
}

fn keyable_keys(h: &mut Host, vm: &mut Vm, keyable: Value, ops: Value) -> Result<Value> {
    if vm.kind(keyable).ok() == Some(KEYABLE)
        && let Some(supplier) = vm.obj(keyable)?.get("#supplier")
    {
        let stream = vm.apply(h, supplier, &[])?;
        let items = value_list(vm, stream)?.unwrap_or_default();
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            if let Some(text) = value_string(vm, item)? {
                out.push(ops_create_string(vm, ops, &text)?);
            } else {
                out.push(item);
            }
        }
        return vm.sequence("java/util/stream/Stream", &out);
    }
    vm.call(
        h,
        keyable,
        &Method::new(
            KEYABLE,
            "keys",
            "(Lcom/mojang/serialization/DynamicOps;)Ljava/util/stream/Stream;",
        ),
        &[ops],
    )
}

fn map_like_new(vm: &mut Vm, ops: Value, entries: Vec<(Value, Value)>) -> Result<Value> {
    let object = vm.alloc(MAP_LIKE)?;
    vm.set(object, "#ops", ops)?;
    let mut elements = Vec::with_capacity(entries.len() * 2);
    for (key, value) in entries {
        elements.push(key);
        elements.push(value);
    }
    let list = vm.sequence("java/util/ArrayList", &elements)?;
    vm.set(object, "#entries", list)?;
    Ok(object)
}

fn map_like_entries(vm: &Vm, value: Value) -> Result<Vec<(Value, Value)>> {
    let Some(list) = vm.obj(value)?.get("#entries") else {
        return Ok(Vec::new());
    };
    let elements = vm.obj(list)?.elements.clone();
    let mut entries = Vec::new();
    for pair in elements.chunks_exact(2) {
        entries.push((pair[0], pair[1]));
    }
    Ok(entries)
}

fn map_like_get(
    vm: &mut Vm,
    ops: Value,
    value: Value,
    key: Value,
) -> Result<Value> {
    let name = if let Some(text) = value_string(vm, key)? {
        text
    } else if let Some(text) = ops_get_string(vm, ops, key)? {
        text
    } else {
        return Ok(Null);
    };
    for (entry_key, entry_value) in map_like_entries(vm, value)? {
        if ops_get_string(vm, ops, entry_key)?.as_deref() == Some(name.as_str()) {
            return Ok(entry_value);
        }
    }
    Ok(Null)
}

fn map_like_stream(vm: &mut Vm, ops: Value, value: Value) -> Result<Value> {
    let mut pairs = Vec::new();
    for (key, value) in map_like_entries(vm, value)? {
        let _ = ops;
        pairs.push(pair_new(vm, key, value)?);
    }
    vm.sequence("java/util/stream/Stream", &pairs)
}

fn builder_new(vm: &mut Vm, class: &str, ops: Value) -> Result<Value> {
    let builder = vm.alloc(class)?;
    vm.set(builder, "#ops", ops)?;
    let entries = vm.sequence("java/util/ArrayList", &[])?;
    vm.set(builder, "#entries", entries)?;
    Ok(builder)
}

fn builder_entries(vm: &Vm, builder: Value) -> Result<Vec<Value>> {
    let Some(list) = vm.obj(builder)?.get("#entries") else {
        return Ok(Vec::new());
    };
    Ok(vm.obj(list)?.elements.clone())
}

fn builder_push(vm: &mut Vm, builder: Value, values: &[Value]) -> Result<()> {
    let list = vm
        .obj(builder)?
        .get("#entries")
        .ok_or("builder missing entries")?;
    let mut elements = vm.obj(list)?.elements.clone();
    elements.extend_from_slice(values);
    if elements.len() > MAX_ITEMS * 2 {
        return Err("builder limit".into());
    }
    vm.obj_mut(list)?.elements = elements;
    Ok(())
}

fn builder_error(vm: &mut Vm, builder: Value, message: &str) -> Result<()> {
    let key = "#errors";
    let mut errors = vm
        .obj(builder)?
        .get(key)
        .map(|list| vm.obj(list).map(|o| o.elements.clone()))
        .transpose()?
        .unwrap_or_default();
    let text = vm.string(message)?;
    errors.push(text);
    let list = vm.sequence("java/util/ArrayList", &errors)?;
    vm.set(builder, key, list)?;
    Ok(())
}

fn builder_errors(h: &mut Host, vm: &mut Vm, builder: Value) -> Result<Vec<String>> {
    let Some(list) = vm.obj(builder)?.get("#errors") else {
        return Ok(Vec::new());
    };
    let mut errors = Vec::new();
    for error in vm.obj(list)?.elements.clone() {
        errors.push(error_text(h, vm, error)?);
    }
    Ok(errors)
}

fn builder_add_result(
    h: &mut Host,
    vm: &mut Vm,
    builder: Value,
    result: Value,
) -> Result<()> {
    match result_to_outcome(h, vm, result)? {
        Outcome::Success(value) | Outcome::Partial(value, _) => {
            builder_push(vm, builder, &[value])?;
        }
        Outcome::Error(message) => builder_error(vm, builder, &message)?,
    }
    Ok(())
}

fn builder_build(
    h: &mut Host,
    vm: &mut Vm,
    builder: Value,
    prefix: Value,
    is_list: bool,
) -> Result<Value> {
    let ops = vm.obj(builder)?.get("#ops").unwrap_or(Null);
    let mut prefix = prefix;
    if vm.kind(prefix).ok().is_some_and(is_data_result_class) {
        match result_to_outcome(h, vm, prefix)? {
            Outcome::Success(value) | Outcome::Partial(value, _) => prefix = value,
            Outcome::Error(message) => return data_error(vm, &message),
        }
    }
    let mut errors = builder_errors(h, vm, builder)?;
    if let Some(map_error) = vm.obj(builder)?.get("#map_error") {
        let mut mapped = Vec::new();
        for error in &errors {
            let value = vm.string(error)?;
            let mapped_value = vm.apply(h, map_error, &[value])?;
            mapped.push(error_text(h, vm, mapped_value)?);
        }
        errors = mapped;
    }
    if !errors.is_empty() {
        return data_error(vm, &errors.join("; "));
    }
    let entries = builder_entries(vm, builder)?;
    let outcome = if is_list {
        ops_merge_to_list(vm, ops, prefix, &entries)?
    } else {
        let mut pairs = Vec::new();
        for pair in entries.chunks_exact(2) {
            pairs.push((pair[0], pair[1]));
        }
        ops_merge_to_map(vm, ops, prefix, &pairs)?
    };
    outcome_to_result(vm, outcome)
}

fn ops_owner(class: &str) -> bool {
    matches!(
        class,
        JSON_OPS | NBT_OPS | JAVA_OPS | NULL_OPS | REGISTRY_OPS | DELEGATING_OPS
    )
}

fn ops_binding(
    h: &mut Host,
    vm: &mut Vm,
    m: &Method,
    o: Value,
    a: &[Value],
) -> Result<Option<Value>> {
    let c = m.owner.as_str();
    let n = m.name.as_str();
    if !ops_owner(c) && vm.kind(o).ok().is_none_or(|kind| !ops_owner(kind)) {
        return Ok(None);
    }
    if matches!(c, REGISTRY_OPS | DELEGATING_OPS) && n == "create" && a.len() == 2 {
        let wrapper = vm.alloc(REGISTRY_OPS)?;
        vm.set(wrapper, "#delegate", a[0])?;
        return Ok(Some(wrapper));
    }
    if matches!(c, REGISTRY_OPS | DELEGATING_OPS) && n == "withParent" && a.len() == 1 {
        let wrapper = vm.alloc(REGISTRY_OPS)?;
        vm.set(wrapper, "#delegate", a[0])?;
        return Ok(Some(wrapper));
    }
    let value = match (n, a) {
        ("empty", []) => ops_empty(vm, o)?,
        ("emptyMap", []) => ops_empty_map(vm, o)?,
        ("emptyList", []) => ops_empty_list(vm, o)?,
        ("convertTo", [target, value]) => ops_convert(h, vm, o, *target, *value, 0)?,
        ("getNumberValue", [value]) => match ops_get_number(vm, o, *value)? {
            Some(num) => {
                let boxed = num.boxed(vm)?;
                data_success(vm, boxed)?
            }
            None => data_error(vm, "Expected number")?,
        },
        ("getNumberValue", [value, default]) => match ops_get_number(vm, o, *value)? {
            Some(num) => num.boxed(vm)?,
            None => *default,
        },
        ("createNumeric", [value]) => {
            let Some(num) = value_num(vm, *value)? else {
                return Err("expected number".into());
            };
            ops_create_num(vm, o, num)?
        }
        ("createByte", [value]) => {
            let Some(num) = value_num(vm, *value)?.and_then(Num::as_i64) else {
                return Err("expected byte".into());
            };
            ops_create_num(vm, o, Num::Byte(num as i8))?
        }
        ("createShort", [value]) => {
            let Some(num) = value_num(vm, *value)?.and_then(Num::as_i64) else {
                return Err("expected short".into());
            };
            ops_create_num(vm, o, Num::Short(num as i16))?
        }
        ("createInt", [value]) => {
            let Some(num) = value_num(vm, *value)?.and_then(Num::as_i64) else {
                return Err("expected int".into());
            };
            ops_create_num(vm, o, Num::Int(num as i32))?
        }
        ("createLong", [value]) => {
            let Some(num) = value_num(vm, *value)?.and_then(Num::as_i64) else {
                return Err("expected long".into());
            };
            ops_create_num(vm, o, Num::Long(num))?
        }
        ("createFloat", [value]) => {
            let Some(num) = value_num(vm, *value)?.map(Num::as_f64) else {
                return Err("expected float".into());
            };
            ops_create_num(vm, o, Num::Float(num as f32))?
        }
        ("createDouble", [value]) => {
            let Some(num) = value_num(vm, *value)?.map(Num::as_f64) else {
                return Err("expected double".into());
            };
            ops_create_num(vm, o, Num::Double(num))?
        }
        ("getBooleanValue", [value]) => match ops_get_bool(vm, o, *value)? {
            Some(flag) => {
                let boxed = boxed(vm, "java/lang/Boolean", I(flag as i32))?;
                data_success(vm, boxed)?
            }
            None => data_error(vm, "Expected boolean")?,
        },
        ("createBoolean", [value]) => {
            let Some(flag) = value_bool(vm, *value)? else {
                return Err("expected boolean".into());
            };
            ops_create_bool(vm, o, flag)?
        }
        ("getStringValue", [value]) => match ops_get_string(vm, o, *value)? {
            Some(text) => {
                let text = vm.string(&text)?;
                data_success(vm, text)?
            }
            None => data_error(vm, "Expected string")?,
        },
        ("createString", [value]) => {
            let Some(text) = value_string(vm, *value)? else {
                return Err("expected string".into());
            };
            ops_create_string(vm, o, &text)?
        }
        ("mergeToList", [prefix, value]) => {
            let items = if *value != Null {
                let class = vm.kind(*value)?;
                if is_list_class(class) || class.starts_with('[') {
                    vm.obj(*value)?.elements.clone()
                } else {
                    vec![*value]
                }
            } else {
                vec![Null]
            };
            let outcome = ops_merge_to_list(vm, o, *prefix, &items)?;
            outcome_to_result(vm, outcome)?
        }
        ("mergeToMap", [prefix, map]) if vm.kind(*map).ok() == Some(MAP_LIKE) => {
            let entries = map_like_entries(vm, *map)?;
            let outcome = ops_merge_to_map(vm, o, *prefix, &entries)?;
            outcome_to_result(vm, outcome)?
        }
        ("mergeToMap", [prefix, map]) => {
            let mut entries = Vec::new();
            if vm.kind(*map).ok().is_some_and(is_map_class) {
                let elements = vm.obj(*map)?.elements.clone();
                for pair in elements.chunks_exact(2) {
                    entries.push((pair[0], pair[1]));
                }
            } else if let Some(map_entries) = ops_get_map(vm, o, *map)? {
                entries = map_entries;
            } else {
                return Ok(Some(data_error(vm, "Expected map")?));
            }
            let outcome = ops_merge_to_map(vm, o, *prefix, &entries)?;
            outcome_to_result(vm, outcome)?
        }
        ("mergeToMap", [prefix, key, value]) => {
            let outcome = ops_merge_to_map(vm, o, *prefix, &[(*key, *value)])?;
            outcome_to_result(vm, outcome)?
        }
        ("mergeToPrimitive", [prefix, value]) => {
            if ops_is_empty(vm, o, *prefix)? {
                data_success(vm, *value)?
            } else {
                data_error(vm, "Cannot merge primitive into non-empty value")?
            }
        }
        ("getMap", [value]) => match ops_get_map(vm, o, *value)? {
            Some(entries) => {
                let map = map_like_new(vm, o, entries)?;
                data_success(vm, map)?
            }
            None => data_error(vm, "Expected map")?,
        },
        ("getMapValues", [value]) => match ops_get_map(vm, o, *value)? {
            Some(entries) => {
                let mut pairs = Vec::with_capacity(entries.len());
                for (key, value) in entries {
                    pairs.push(pair_new(vm, key, value)?);
                }
                let stream = vm.sequence("java/util/stream/Stream", &pairs)?;
                data_success(vm, stream)?
            }
            None => data_error(vm, "Expected map")?,
        },
        ("getMapEntries", [value]) => match ops_get_map(vm, o, *value)? {
            Some(entries) => {
                let entries_value = map_like_new(vm, o, entries)?;
                let consumer = vm.alloc("com/mojang/serialization/DynamicOps$MapEntries")?;
                vm.set(consumer, "#map", entries_value)?;
                data_success(vm, consumer)?
            }
            None => data_error(vm, "Expected map")?,
        },
        ("createMap", [value]) => {
            let entries = if vm.kind(*value).ok().is_some_and(is_map_class) {
                let elements = vm.obj(*value)?.elements.clone();
                let mut entries = Vec::new();
                for pair in elements.chunks_exact(2) {
                    entries.push((pair[0], pair[1]));
                }
                entries
            } else if vm.kind(*value).ok() == Some("java/util/stream/Stream")
                || vm.kind(*value).ok().is_some_and(is_list_class)
            {
                let mut entries = Vec::new();
                for item in vm.obj(*value)?.elements.clone() {
                    if let Some((key, value)) = pair_parts(vm, item)? {
                        entries.push((key, value));
                    } else {
                        return Err("expected pair stream".into());
                    }
                }
                entries
            } else {
                return Err("expected map or pair stream".into());
            };
            ops_create_map(vm, o, &entries)?
        }
        ("getStream", [value]) => match ops_get_list(vm, o, *value)? {
            Some(items) => {
                let stream = vm.sequence("java/util/stream/Stream", &items)?;
                data_success(vm, stream)?
            }
            None => data_error(vm, "Expected list")?,
        },
        ("getList", [value]) => match ops_get_list(vm, o, *value)? {
            Some(items) => {
                let list = vm.sequence("java/util/ArrayList", &items)?;
                let consumer = vm.alloc("com/mojang/serialization/DynamicOps$ListConsumer")?;
                vm.set(consumer, "#items", list)?;
                data_success(vm, consumer)?
            }
            None => data_error(vm, "Expected list")?,
        },
        ("createList", [value]) => {
            let items = if vm.kind(*value).ok() == Some("java/util/stream/Stream")
                || vm.kind(*value).ok().is_some_and(is_list_class)
                || vm.kind(*value).ok().is_some_and(|c| c.starts_with('['))
            {
                vm.obj(*value)?.elements.clone()
            } else {
                return Err("expected list or stream".into());
            };
            ops_create_list(vm, o, &items)?
        }
        ("getByteBuffer", [value]) => match ops_get_bytes(vm, o, *value)? {
            Some(bytes) => {
                let buffer = byte_buffer_from_bytes(vm, bytes)?;
                data_success(vm, buffer)?
            }
            None => data_error(vm, "Expected byte buffer")?,
        },
        ("createByteList", [value]) => {
            let bytes = bytes_from_value(vm, *value)?;
            ops_create_bytes(vm, o, &bytes)?
        }
        ("getIntStream", [value]) => match ops_get_int_stream(vm, o, *value)? {
            Some(values) => {
                let items = values.iter().map(|value| I(*value)).collect::<Vec<_>>();
                let stream = vm.sequence("java/util/stream/IntStream", &items)?;
                data_success(vm, stream)?
            }
            None => data_error(vm, "Expected int stream")?,
        },
        ("createIntList", [value]) => {
            let mut values = Vec::new();
            if vm.kind(*value).ok() == Some("java/util/stream/IntStream")
                || vm.kind(*value).ok().is_some_and(is_list_class)
                || vm.kind(*value).ok().is_some_and(|c| c.starts_with('['))
            {
                for item in vm.obj(*value)?.elements.clone() {
                    values.push(item.int()?);
                }
            } else {
                return Err("expected int stream".into());
            }
            ops_create_int_stream(vm, o, &values)?
        }
        ("getLongStream", [value]) => match ops_get_long_stream(vm, o, *value)? {
            Some(values) => {
                let items = values.iter().map(|value| J(*value)).collect::<Vec<_>>();
                let stream = vm.sequence("java/util/stream/LongStream", &items)?;
                data_success(vm, stream)?
            }
            None => data_error(vm, "Expected long stream")?,
        },
        ("createLongList", [value]) => {
            let mut values = Vec::new();
            if vm.kind(*value).ok() == Some("java/util/stream/LongStream")
                || vm.kind(*value).ok().is_some_and(is_list_class)
                || vm.kind(*value).ok().is_some_and(|c| c.starts_with('['))
            {
                for item in vm.obj(*value)?.elements.clone() {
                    values.push(item.long()?);
                }
            } else {
                return Err("expected long stream".into());
            }
            ops_create_long_stream(vm, o, &values)?
        }
        ("remove", [value, key]) => {
            let Some(key) = value_string(vm, *key)? else {
                return Err("expected key string".into());
            };
            ops_remove(vm, o, *value, &key)?
        }
        ("compressMaps", []) => I(ops_info(vm, o)?.1 as i32),
        ("get", [value, key]) | ("getGeneric", [value, key]) => {
            let name = if let Some(text) = value_string(vm, *key)? {
                text
            } else if let Some(text) = ops_get_string(vm, o, *key)? {
                text
            } else {
                return Err("expected key".into());
            };
            match ops_get_field(vm, o, *value, &name)? {
                Some(value) => data_success(vm, value)?,
                None => data_error(vm, &format!("No key {name} in map"))?,
            }
        }
        ("set", [value, key, new_value]) => {
            let Some(key_text) = value_string(vm, *key)? else {
                return Err("expected key string".into());
            };
            let key_value = ops_create_string(vm, o, &key_text)?;
            let outcome = ops_merge_to_map(vm, o, *value, &[(key_value, *new_value)])?;
            match outcome {
                Outcome::Success(value) | Outcome::Partial(value, _) => value,
                Outcome::Error(_) => *value,
            }
        }
        ("update", [value, key, function]) => {
            let Some(key_text) = value_string(vm, *key)? else {
                return Err("expected key string".into());
            };
            let Some(current) = ops_get_field(vm, o, *value, &key_text)? else {
                return Ok(Some(*value));
            };
            let new_value = vm.apply(h, *function, &[current])?;
            let key_value = ops_create_string(vm, o, &key_text)?;
            let outcome = ops_merge_to_map(vm, o, *value, &[(key_value, new_value)])?;
            match outcome {
                Outcome::Success(value) | Outcome::Partial(value, _) => value,
                Outcome::Error(_) => *value,
            }
        }
        ("updateGeneric", [value, key, function]) => {
            let Some(key_text) = ops_get_string(vm, o, *key)? else {
                return Ok(Some(*value));
            };
            let Some(current) = ops_get_field(vm, o, *value, &key_text)? else {
                return Ok(Some(*value));
            };
            let new_value = vm.apply(h, *function, &[current])?;
            let outcome = ops_merge_to_map(vm, o, *value, &[(*key, new_value)])?;
            match outcome {
                Outcome::Success(value) | Outcome::Partial(value, _) => value,
                Outcome::Error(_) => *value,
            }
        }
        ("withEncoder", [encoder]) => {
            let state = vm.alloc(NATIVE_FN)?;
            let kind = vm.string("withEncoder")?;
            vm.set(state, "#kind", kind)?;
            vm.set(state, "#ops", o)?;
            vm.set(state, "#encoder", *encoder)?;
            native_function(vm, "java/util/function/Function", "(Ljava/lang/Object;)Ljava/lang/Object;", state)?
        }
        ("withDecoder", [decoder]) => {
            let state = vm.alloc(NATIVE_FN)?;
            let kind = vm.string("withDecoder")?;
            vm.set(state, "#kind", kind)?;
            vm.set(state, "#ops", o)?;
            vm.set(state, "#decoder", *decoder)?;
            native_function(vm, "java/util/function/Function", "(Ljava/lang/Object;)Ljava/lang/Object;", state)?
        }
        ("withParser", [decoder]) => {
            let state = vm.alloc(NATIVE_FN)?;
            let kind = vm.string("withParser")?;
            vm.set(state, "#kind", kind)?;
            vm.set(state, "#ops", o)?;
            vm.set(state, "#decoder", *decoder)?;
            native_function(vm, "java/util/function/Function", "(Ljava/lang/Object;)Ljava/lang/Object;", state)?
        }
        ("convertList", [target, value]) => {
            let items = match ops_get_list(vm, o, *value)? {
                Some(items) => items,
                None => Vec::new(),
            };
            let mut converted = Vec::with_capacity(items.len());
            for item in items {
                converted.push(ops_convert(h, vm, o, *target, item, 0)?);
            }
            ops_create_list(vm, *target, &converted)?
        }
        ("convertMap", [target, value]) => {
            let entries = match ops_get_map(vm, o, *value)? {
                Some(entries) => entries,
                None => Vec::new(),
            };
            let mut converted = Vec::with_capacity(entries.len());
            for (key, child) in entries {
                let key = ops_convert(h, vm, o, *target, key, 0)?;
                let child = ops_convert(h, vm, o, *target, child, 0)?;
                converted.push((key, child));
            }
            ops_create_map(vm, *target, &converted)?
        }
        ("listBuilder", []) => builder_new(vm, LIST_BUILDER, o)?,
        ("mapBuilder", []) => builder_new(vm, RECORD_BUILDER, o)?,
        ("toString", []) => {
            let kind = ops_info(vm, o)?.0;
            let text = match kind {
                OpsKind::Json => "JSON",
                OpsKind::Nbt => "NBT",
                OpsKind::Java => "Java",
                OpsKind::Null => "Null",
            };
            vm.string(text)?
        }
        _ => return Ok(None),
    };
    Ok(Some(value))
}

fn data_result_binding(
    h: &mut Host,
    vm: &mut Vm,
    m: &Method,
    o: Value,
    a: &[Value],
) -> Result<Option<Value>> {
    let c = m.owner.as_str();
    let n = m.name.as_str();
    if !is_data_result_class(c) {
        return Ok(None);
    }
    if n == "<init>" {
        if c == DATA_SUCCESS {
            if let [value, ..] = a {
                vm.set(o, "#value", *value)?;
                return Ok(Some(Void));
            }
        }
        if c == DATA_ERROR {
            if let [message, optional, ..] = a {
                vm.set(o, "#error", *message)?;
                if vm.kind(*optional).ok() == Some(OPTIONAL)
                    && let Some(value) = vm.obj(*optional)?.get("#some")
                {
                    vm.set(o, "#value", value)?;
                    vm.set(o, "#partial", I(1))?;
                }
                return Ok(Some(Void));
            }
        }
        return Ok(None);
    }
    if o == Null {
        let value = match (n, a) {
            ("success", [value]) | ("success", [value, _]) => data_success(vm, *value)?,
            ("error", args) if !args.is_empty() => {
                let message = args[0];
                let partial = args[1..]
                    .iter()
                    .copied()
                    .find(|value| !is_lifecycle(vm, *value));
                let result = data_error_value(vm, message)?;
                if let Some(partial) = partial {
                    vm.set(result, "#value", partial)?;
                    vm.set(result, "#partial", I(1))?;
                }
                result
            }
            ("unbox", [value]) => *value,
            ("instance", []) => vm.alloc("com/mojang/serialization/DataResult$Instance")?,
            ("appendMessages", [left, right]) => {
                let left = error_text(h, vm, *left)?;
                let right = error_text(h, vm, *right)?;
                let text = if left.is_empty() {
                    right
                } else if right.is_empty() {
                    left
                } else {
                    format!("{left}; {right}")
                };
                vm.string(&text)?
            }
            ("partialGet", [function, message]) => {
                let state = vm.alloc(NATIVE_FN)?;
                let kind = vm.string("partialGet")?;
                vm.set(state, "#kind", kind)?;
                vm.set(state, "#function", *function)?;
                vm.set(state, "#message", *message)?;
                native_function(vm, "java/util/function/Function", "(Ljava/lang/Object;)Ljava/lang/Object;", state)?
            }
            _ => return Ok(None),
        };
        return Ok(Some(value));
    }
    let class = vm.kind(o)?.to_owned();
    if !is_data_result_class(&class) {
        return Ok(None);
    }
    let error = if class == DATA_ERROR {
        vm.obj(o)?.get("#error").or(Some(Null))
    } else if class == DATA_SUCCESS {
        None
    } else {
        vm.obj(o)?.get("#error")
    };
    let stored = vm.obj(o)?.get("#value");
    let is_error = error.is_some();
    let value = match (n, a) {
        ("message", []) => {
            let error = error.unwrap_or(Null);
            let text = error_text(h, vm, error)?;
            vm.string(&text)?
        }
        ("messageSupplier", []) => {
            let error = error.unwrap_or(Null);
            if vm.obj(error).ok().and_then(|obj| obj.lambda.clone()).is_some()
                || vm.obj(error).ok().is_some_and(|obj| obj.get("#kind").is_some())
            {
                error
            } else {
                let state = vm.alloc(NATIVE_FN)?;
                let kind = vm.string("const")?;
                vm.set(state, "#kind", kind)?;
                vm.set(state, "#value", error)?;
                native_function(vm, "java/util/function/Supplier", "()Ljava/lang/Object;", state)?
            }
        }
        ("partialValue", []) => {
            if class == DATA_ERROR || is_error {
                optional_new(vm, stored)?
            } else {
                optional_new(vm, None)?
            }
        }
        ("value", []) => stored.unwrap_or(Null),
        ("result", []) => {
            if is_error {
                optional_new(vm, None)?
            } else {
                optional_new(vm, stored)?
            }
        }
        ("resultOrPartial", []) => optional_new(vm, stored)?,
        ("resultOrPartial", [consumer]) => {
            if let Some(error) = error {
                let message = error_text(h, vm, error)?;
                let text = vm.string(&message)?;
                vm.apply(h, *consumer, &[text])?;
            }
            optional_new(vm, stored)?
        }
        ("error", []) => {
            if !is_error {
                optional_new(vm, None)?
            } else {
                let error_obj = vm.alloc(DATA_ERROR)?;
                vm.set(error_obj, "#error", error.unwrap_or(Null))?;
                if let Some(value) = stored {
                    vm.set(error_obj, "#value", value)?;
                }
                optional_new(vm, Some(error_obj))?
            }
        }
        ("getOrThrow", []) => {
            if let Some(error) = error {
                return Err(Error::new(error_text(h, vm, error)?));
            }
            stored.ok_or("empty data result")?
        }
        ("getOrThrow", [function]) => {
            if let Some(error) = error {
                let message = error_text(h, vm, error)?;
                let text = vm.string(&message)?;
                let exception = vm.apply(h, *function, &[text])?;
                return Err(Error::new(format!(
                    "data result error: {}",
                    vm.text(exception).unwrap_or(&message)
                )));
            }
            stored.ok_or("empty data result")?
        }
        ("getPartialOrThrow", []) => {
            if let Some(value) = stored {
                value
            } else if let Some(error) = error {
                return Err(Error::new(error_text(h, vm, error)?));
            } else {
                return Err("empty data result".into());
            }
        }
        ("getPartialOrThrow", [function]) => {
            if let Some(value) = stored {
                value
            } else if let Some(error) = error {
                let message = error_text(h, vm, error)?;
                let text = vm.string(&message)?;
                let exception = vm.apply(h, *function, &[text])?;
                return Err(Error::new(format!(
                    "data result error: {}",
                    vm.text(exception).unwrap_or(&message)
                )));
            } else {
                return Err("empty data result".into());
            }
        }
        ("map", [function]) => {
            if let Some(error) = error {
                if let Some(value) = stored {
                    let mapped = vm.apply(h, *function, &[value])?;
                    let message = error_text(h, vm, error)?;
                    data_partial(vm, mapped, &message)?
                } else {
                    o
                }
            } else if let Some(value) = stored {
                let mapped = vm.apply(h, *function, &[value])?;
                data_success(vm, mapped)?
            } else {
                o
            }
        }
        ("flatMap", [function]) => {
            if let Some(error) = error {
                if let Some(value) = stored {
                    let result = vm.apply(h, *function, &[value])?;
                    let message = error_text(h, vm, error)?;
                    match result_to_outcome(h, vm, result)? {
                        Outcome::Success(value) => data_partial(vm, value, &message)?,
                        Outcome::Partial(value, other) => {
                            data_partial(vm, value, &format!("{message}; {other}"))?
                        }
                        Outcome::Error(other) => {
                            data_error(vm, &format!("{message}; {other}"))?
                        }
                    }
                } else {
                    o
                }
            } else if let Some(value) = stored {
                vm.apply(h, *function, &[value])?
            } else {
                o
            }
        }
        ("mapError", [function]) => {
            let Some(error) = error else {
                return Ok(Some(o));
            };
            let message = error_text(h, vm, error)?;
            let text = vm.string(&message)?;
            let mapped = vm.apply(h, *function, &[text])?;
            let result = data_error_value(vm, mapped)?;
            if let Some(value) = stored {
                vm.set(result, "#value", value)?;
                vm.set(result, "#partial", I(1))?;
            }
            result
        }
        ("ifSuccess", [consumer]) => {
            if !is_error
                && let Some(value) = stored
            {
                vm.apply(h, *consumer, &[value])?;
            }
            o
        }
        ("ifError", [consumer]) => {
            if let Some(error) = error {
                let error_obj = vm.alloc(DATA_ERROR)?;
                vm.set(error_obj, "#error", error)?;
                if let Some(value) = stored {
                    vm.set(error_obj, "#value", value)?;
                }
                vm.apply(h, *consumer, &[error_obj])?;
            }
            o
        }
        ("mapOrElse", [success, failure]) => {
            if let Some(error) = error {
                let error_obj = vm.alloc(DATA_ERROR)?;
                vm.set(error_obj, "#error", error)?;
                if let Some(value) = stored {
                    vm.set(error_obj, "#value", value)?;
                }
                vm.apply(h, *failure, &[error_obj])?
            } else if let Some(value) = stored {
                vm.apply(h, *success, &[value])?
            } else {
                return Err("empty data result".into());
            }
        }
        ("isSuccess", []) => I((!is_error) as i32),
        ("isError", []) => I(is_error as i32),
        ("hasResultOrPartial", []) => I(stored.is_some() as i32),
        ("promotePartial", [consumer]) => {
            if let Some(error) = error {
                let message = error_text(h, vm, error)?;
                let text = vm.string(&message)?;
                vm.apply(h, *consumer, &[text])?;
                match stored {
                    Some(value) => data_success(vm, value)?,
                    None => o,
                }
            } else {
                o
            }
        }
        ("setPartial", [value]) => {
            let Some(error) = error else {
                return Ok(Some(o));
            };
            let partial = if is_supplier_value(vm, *value) {
                call_supplier(h, vm, *value)?
            } else {
                *value
            };
            let message = error_text(h, vm, error)?;
            if partial == Null {
                data_error(vm, &message)?
            } else {
                data_partial(vm, partial, &message)?
            }
        }
        ("setLifecycle", [_]) | ("addLifecycle", [_]) => o,
        ("lifecycle", []) => vm.intern(LIFECYCLE, "stable")?,
        ("ap", [other]) => {
            if is_error {
                o
            } else if vm
                .obj(*other)
                .ok()
                .and_then(|obj| obj.get("#error"))
                .is_some()
            {
                *other
            } else if let (Some(function), Some(value)) = (
                stored,
                vm.obj(*other).ok().and_then(|obj| obj.get("#value")),
            ) {
                let result = vm.apply(h, function, &[value])?;
                data_success(vm, result)?
            } else {
                o
            }
        }
        ("apply2" | "apply2stable", [function, other]) => {
            if is_error {
                o
            } else if vm
                .obj(*other)
                .ok()
                .and_then(|obj| obj.get("#error"))
                .is_some()
            {
                *other
            } else if let (Some(left), Some(right)) = (
                stored,
                vm.obj(*other).ok().and_then(|obj| obj.get("#value")),
            ) {
                let result = vm.apply(h, *function, &[left, right])?;
                data_success(vm, result)?
            } else {
                o
            }
        }
        ("apply3", [function, second, third]) => {
            if is_error {
                o
            } else if let Some(error) = vm.obj(*second).ok().and_then(|obj| obj.get("#error")) {
                let _ = error;
                *second
            } else if let Some(error) = vm.obj(*third).ok().and_then(|obj| obj.get("#error")) {
                let _ = error;
                *third
            } else if let (Some(a), Some(b), Some(c)) = (
                stored,
                vm.obj(*second).ok().and_then(|obj| obj.get("#value")),
                vm.obj(*third).ok().and_then(|obj| obj.get("#value")),
            ) {
                let result = vm.apply(h, *function, &[a, b, c])?;
                data_success(vm, result)?
            } else {
                o
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(value))
}

struct DynParts {
    ops: Value,
    dynamic: Option<Value>,
    value: Option<Value>,
    error: Option<Value>,
    optional: bool,
}

fn dyn_field(vm: &Vm, o: Value, key: &str) -> Value {
    vm.obj(o)
        .ok()
        .and_then(|obj| obj.get(key))
        .unwrap_or(Null)
}

fn dyn_dynamic_field(vm: &Vm, value: Value) -> Option<Value> {
    if vm.kind(value).ok() == Some(DYNAMIC) {
        Some(value)
    } else if vm.kind(value).ok() == Some(OPTIONAL_DYNAMIC) {
        vm.obj(value).ok().and_then(|obj| obj.get("#dynamic"))
    } else {
        None
    }
}

fn dyn_parts(vm: &Vm, o: Value) -> Result<DynParts> {
    let class = vm.kind(o)?.to_owned();
    let ops = dyn_field(vm, o, "#ops");
    if class == OPTIONAL_DYNAMIC {
        let dynamic = vm.obj(o)?.get("#dynamic").filter(|value| *value != Null);
        let value = dynamic.and_then(|dynamic| vm.obj(dynamic).ok().and_then(|obj| obj.get("#value")));
        let error = vm.obj(o)?.get("#error");
        return Ok(DynParts {
            ops,
            dynamic,
            value,
            error,
            optional: true,
        });
    }
    let value = dyn_field(vm, o, "#value");
    Ok(DynParts {
        ops,
        dynamic: Some(o),
        value: Some(value),
        error: None,
        optional: false,
    })
}

fn dynamic_new(vm: &mut Vm, ops: Value, value: Value) -> Result<Value> {
    let dynamic = vm.alloc(DYNAMIC)?;
    vm.set(dynamic, "#ops", ops)?;
    vm.set(dynamic, "#value", value)?;
    Ok(dynamic)
}

fn optional_dynamic_wrapped(vm: &mut Vm, ops: Value, dynamic: Option<Value>) -> Result<Value> {
    let optional = vm.alloc(OPTIONAL_DYNAMIC)?;
    vm.set(optional, "#ops", ops)?;
    if let Some(dynamic) = dynamic {
        vm.set(optional, "#dynamic", dynamic)?;
    }
    Ok(optional)
}

fn optional_dynamic_raw(vm: &mut Vm, ops: Value, value: Option<Value>) -> Result<Value> {
    let dynamic = match value {
        Some(value) => Some(dynamic_new(vm, ops, value)?),
        None => None,
    };
    optional_dynamic_wrapped(vm, ops, dynamic)
}

fn optional_dynamic_error(vm: &mut Vm, ops: Value, message: &str) -> Result<Value> {
    let optional = vm.alloc(OPTIONAL_DYNAMIC)?;
    vm.set(optional, "#ops", ops)?;
    let text = vm.string(message)?;
    vm.set(optional, "#error", text)?;
    Ok(optional)
}

fn dyn_raw(vm: &Vm, value: Value) -> Value {
    if vm.kind(value).ok() == Some(DYNAMIC) {
        dyn_field(vm, value, "#value")
    } else {
        value
    }
}

fn dyn_is_empty_error(parts: &DynParts) -> Option<Value> {
    if parts.optional && parts.dynamic.is_none() {
        Some(parts.error.unwrap_or(Null))
    } else {
        None
    }
}

fn dyn_data_error(vm: &mut Vm, error: Option<Value>) -> Result<Value> {
    match error {
        Some(error) if error != Null => data_error_value(vm, error),
        _ => data_error(vm, "Empty"),
    }
}

fn dyn_number_default(vm: &mut Vm, o: Value, default: Value, kind: &str) -> Result<Value> {
    let parts = dyn_parts(vm, o)?;
    if let Some(error) = dyn_is_empty_error(&parts) {
        let _ = error;
        return Ok(default);
    }
    let ops = parts.ops;
    let raw = parts.value.unwrap_or(Null);
    let Some(num) = ops_get_number(vm, ops, raw)? else {
        return Ok(default);
    };
    Ok(match kind {
        "byte" => I(num.as_i64().unwrap_or(0) as i8 as i32),
        "short" => I(num.as_i64().unwrap_or(0) as i16 as i32),
        "int" => I(num.as_i64().unwrap_or(0) as i32),
        "long" => J(num.as_i64().unwrap_or(0)),
        "float" => F(num.as_f64() as f32),
        _ => D(num.as_f64()),
    })
}

fn dyn_read_value(h: &mut Host, vm: &mut Vm, decoder: Value, ops: Value, raw: Value) -> Result<Value> {
    let result = decode_any(h, vm, decoder, ops, raw)?;
    match result_to_outcome(h, vm, result)? {
        Outcome::Success(value) | Outcome::Partial(value, _) => {
            let parsed = pair_parts(vm, value)?.map(|(first, _)| first).unwrap_or(value);
            data_success(vm, parsed)
        }
        Outcome::Error(message) => data_error(vm, &message),
    }
}

fn dynamic_binding(
    h: &mut Host,
    vm: &mut Vm,
    m: &Method,
    o: Value,
    a: &[Value],
) -> Result<Option<Value>> {
    let c = m.owner.as_str();
    let n = m.name.as_str();
    let receiver_class = vm.kind(o).ok().unwrap_or("").to_owned();
    let relevant = matches!(c, DYNAMIC | DYNAMIC_LIKE | OPTIONAL_DYNAMIC)
        || matches!(receiver_class.as_str(), DYNAMIC | OPTIONAL_DYNAMIC);
    if !relevant {
        return Ok(None);
    }
    if n == "<init>" {
        let value = match (c, a) {
            (DYNAMIC, [ops]) | (DYNAMIC_LIKE, [ops]) => {
                vm.set(o, "#ops", *ops)?;
                if c == DYNAMIC {
                    vm.set(o, "#value", Null)?;
                }
                Void
            }
            (DYNAMIC, [ops, value]) => {
                vm.set(o, "#ops", *ops)?;
                vm.set(o, "#value", *value)?;
                Void
            }
            (OPTIONAL_DYNAMIC, [ops, result]) => {
                vm.set(o, "#ops", *ops)?;
                if is_data_result_class(&vm.kind(*result)?) {
                    let error = vm.obj(*result)?.get("#error");
                    let value = vm.obj(*result)?.get("#value");
                    if let Some(error) = error {
                        vm.set(o, "#error", error)?;
                    }
                    if let Some(value) = value {
                        let dynamic = if vm.kind(value).ok() == Some(DYNAMIC) {
                            value
                        } else {
                            dynamic_new(vm, *ops, value)?
                        };
                        vm.set(o, "#dynamic", dynamic)?;
                    }
                }
                Void
            }
            _ => return Ok(None),
        };
        return Ok(Some(value));
    }
    if c == DYNAMIC && o == Null {
        let value = match (n, a) {
            ("convert", [from, to, value]) => {
                if from == to {
                    *value
                } else {
                    ops_convert(h, vm, *from, *to, *value, 0)?
                }
            }
            ("copyField", [source, old_name, target, new_name]) => {
                let Some(old_name) = value_string(vm, *old_name)? else {
                    return Err("expected key string".into());
                };
                let Some(new_name) = value_string(vm, *new_name)? else {
                    return Err("expected key string".into());
                };
                let Some(source_dynamic) = dyn_dynamic_field(vm, *source) else {
                    return Ok(Some(*target));
                };
                let source_ops = dyn_field(vm, source_dynamic, "#ops");
                let source_raw = dyn_field(vm, source_dynamic, "#value");
                let Some(found) = ops_get_field(vm, source_ops, source_raw, &old_name)? else {
                    return Ok(Some(*target));
                };
                let target_ops = dyn_field(vm, *target, "#ops");
                let target_raw = dyn_field(vm, *target, "#value");
                let key = ops_create_string(vm, target_ops, &new_name)?;
                let outcome = ops_merge_to_map(vm, target_ops, target_raw, &[(key, found)])?;
                match outcome {
                    Outcome::Success(value) | Outcome::Partial(value, _) => {
                        dynamic_new(vm, target_ops, value)?
                    }
                    Outcome::Error(_) => *target,
                }
            }
            ("copyAndFixField", [source, old_name, target, new_name, fixer]) => {
                let Some(old_name) = value_string(vm, *old_name)? else {
                    return Err("expected key string".into());
                };
                let Some(new_name) = value_string(vm, *new_name)? else {
                    return Err("expected key string".into());
                };
                let Some(source_dynamic) = dyn_dynamic_field(vm, *source) else {
                    return Ok(Some(*target));
                };
                let source_ops = dyn_field(vm, source_dynamic, "#ops");
                let source_raw = dyn_field(vm, source_dynamic, "#value");
                let Some(found) = ops_get_field(vm, source_ops, source_raw, &old_name)? else {
                    return Ok(Some(*target));
                };
                let found_dynamic = dynamic_new(vm, source_ops, found)?;
                let fixed = vm.apply(h, *fixer, &[found_dynamic])?;
                let target_ops = dyn_field(vm, *target, "#ops");
                let target_raw = dyn_field(vm, *target, "#value");
                let key = ops_create_string(vm, target_ops, &new_name)?;
                let outcome = ops_merge_to_map(vm, target_ops, target_raw, &[(key, dyn_raw(vm, fixed))])?;
                match outcome {
                    Outcome::Success(value) | Outcome::Partial(value, _) => {
                        dynamic_new(vm, target_ops, value)?
                    }
                    Outcome::Error(_) => *target,
                }
            }
            _ => return Ok(None),
        };
        return Ok(Some(value));
    }
    let parts = dyn_parts(vm, o)?;
    let ops = parts.ops;
    let value = match (n, a) {
        ("getOps", []) => ops,
        ("getValue", []) => parts.value.unwrap_or(Null),
        ("toString", []) => {
            let raw = parts.value.unwrap_or(Null);
            let name = match ops_info(vm, ops)?.0 {
                OpsKind::Json => "JSON",
                OpsKind::Nbt => "NBT",
                OpsKind::Java => "Java",
                OpsKind::Null => "Null",
            };
            let text = format!("{name}[{}]", vm.display(raw)?);
            vm.string(&text)?
        }
        ("equals", [other]) => {
            let raw = parts.value.unwrap_or(Null);
            let equal = if vm.kind(*other).ok() == Some(DYNAMIC) {
                let other_ops = dyn_field(vm, *other, "#ops");
                let other_raw = dyn_field(vm, *other, "#value");
                values_equal(vm, ops, other_ops) && values_equal(vm, raw, other_raw)
            } else {
                false
            };
            I(equal as i32)
        }
        ("hashCode", []) => {
            let raw = parts.value.unwrap_or(Null);
            let hash = vm.display(raw)?.encode_utf16().fold(0i32, |h, u| {
                h.wrapping_mul(31).wrapping_add(u as i32)
            });
            I(hash)
        }
        ("get", []) if parts.optional => {
            if let Some(dynamic) = parts.dynamic {
                data_success(vm, dynamic)?
            } else {
                dyn_data_error(vm, parts.error)?
            }
        }
        ("result", []) if parts.optional => optional_new(vm, parts.dynamic)?,
        ("get", [key]) => {
            let Some(key) = value_string(vm, *key)? else {
                return Err("expected key string".into());
            };
            let raw = parts.value.unwrap_or(Null);
            let found = ops_get_field(vm, ops, raw, &key)?;
            optional_dynamic_raw(vm, ops, found)?
        }
        ("map", [function]) => {
            if parts.optional {
                if let Some(dynamic) = parts.dynamic {
                    let mapped = vm.apply(h, *function, &[dynamic])?;
                    data_success(vm, mapped)?
                } else {
                    dyn_data_error(vm, parts.error)?
                }
            } else {
                let raw = parts.value.unwrap_or(Null);
                let mapped = vm.apply(h, *function, &[raw])?;
                dynamic_new(vm, ops, mapped)?
            }
        }
        ("flatMap", [function]) if parts.optional => {
            if let Some(dynamic) = parts.dynamic {
                vm.apply(h, *function, &[dynamic])?
            } else {
                dyn_data_error(vm, parts.error)?
            }
        }
        ("into", [function]) => {
            if parts.optional {
                if let Some(dynamic) = parts.dynamic {
                    let mapped = vm.apply(h, *function, &[dynamic])?;
                    data_success(vm, mapped)?
                } else {
                    dyn_data_error(vm, parts.error)?
                }
            } else {
                vm.apply(h, *function, &[o])?
            }
        }
        ("castTyped", [target]) => {
            let raw = parts.value.unwrap_or(Null);
            let converted = ops_convert(h, vm, ops, *target, raw, 0)?;
            dynamic_new(vm, *target, converted)?
        }
        ("cast", [target]) => {
            let raw = parts.value.unwrap_or(Null);
            ops_convert(h, vm, ops, *target, raw, 0)?
        }
        ("convert", [target]) => {
            let raw = parts.value.unwrap_or(Null);
            let converted = ops_convert(h, vm, ops, *target, raw, 0)?;
            dynamic_new(vm, *target, converted)?
        }
        ("asString", []) => {
            if let Some(error) = dyn_is_empty_error(&parts) {
                dyn_data_error(vm, Some(error))?
            } else {
                let raw = parts.value.unwrap_or(Null);
                match ops_get_string(vm, ops, raw)? {
                    Some(text) => {
                        let text = vm.string(&text)?;
                        data_success(vm, text)?
                    }
                    None => data_error(vm, "Expected string")?,
                }
            }
        }
        ("asString", [default]) => {
            if dyn_is_empty_error(&parts).is_some() {
                *default
            } else {
                let raw = parts.value.unwrap_or(Null);
                match ops_get_string(vm, ops, raw)? {
                    Some(text) => vm.string(&text)?,
                    None => *default,
                }
            }
        }
        ("asNumber", []) => {
            if let Some(error) = dyn_is_empty_error(&parts) {
                dyn_data_error(vm, Some(error))?
            } else {
                let raw = parts.value.unwrap_or(Null);
                match ops_get_number(vm, ops, raw)? {
                    Some(num) => {
                        let boxed = num.boxed(vm)?;
                        data_success(vm, boxed)?
                    }
                    None => data_error(vm, "Expected number")?,
                }
            }
        }
        ("asNumber", [default]) => {
            if dyn_is_empty_error(&parts).is_some() {
                *default
            } else {
                let raw = parts.value.unwrap_or(Null);
                match ops_get_number(vm, ops, raw)? {
                    Some(num) => num.boxed(vm)?,
                    None => *default,
                }
            }
        }
        ("asBoolean", []) => {
            if let Some(error) = dyn_is_empty_error(&parts) {
                dyn_data_error(vm, Some(error))?
            } else {
                let raw = parts.value.unwrap_or(Null);
                match ops_get_bool(vm, ops, raw)? {
                    Some(flag) => {
                        let boxed = boxed(vm, "java/lang/Boolean", I(flag as i32))?;
                        data_success(vm, boxed)?
                    }
                    None => data_error(vm, "Expected boolean")?,
                }
            }
        }
        ("asBoolean", [default]) => {
            if dyn_is_empty_error(&parts).is_some() {
                I(value_bool(vm, *default)?.unwrap_or(false) as i32)
            } else {
                let raw = parts.value.unwrap_or(Null);
                match ops_get_bool(vm, ops, raw)? {
                    Some(flag) => I(flag as i32),
                    None => I(value_bool(vm, *default)?.unwrap_or(false) as i32),
                }
            }
        }
        ("asByte", [default]) => dyn_number_default(vm, o, *default, "byte")?,
        ("asShort", [default]) => dyn_number_default(vm, o, *default, "short")?,
        ("asInt", [default]) => dyn_number_default(vm, o, *default, "int")?,
        ("asLong", [default]) => dyn_number_default(vm, o, *default, "long")?,
        ("asFloat", [default]) => dyn_number_default(vm, o, *default, "float")?,
        ("asDouble", [default]) => dyn_number_default(vm, o, *default, "double")?,
        ("asStreamOpt", []) => {
            if let Some(error) = dyn_is_empty_error(&parts) {
                dyn_data_error(vm, Some(error))?
            } else {
                let raw = parts.value.unwrap_or(Null);
                match ops_get_list(vm, ops, raw)? {
                    Some(items) => {
                        let mut dynamics = Vec::with_capacity(items.len());
                        for item in items {
                            dynamics.push(dynamic_new(vm, ops, item)?);
                        }
                        let stream = vm.sequence("java/util/stream/Stream", &dynamics)?;
                        data_success(vm, stream)?
                    }
                    None => data_error(vm, "Expected list")?,
                }
            }
        }
        ("asStream", []) => {
            let raw = parts.value.unwrap_or(Null);
            let items = if parts.optional && parts.dynamic.is_none() {
                Vec::new()
            } else {
                ops_get_list(vm, ops, raw)?.unwrap_or_default()
            };
            let mut dynamics = Vec::with_capacity(items.len());
            for item in items {
                dynamics.push(dynamic_new(vm, ops, item)?);
            }
            vm.sequence("java/util/stream/Stream", &dynamics)?
        }
        ("asList", [function]) => {
            let raw = parts.value.unwrap_or(Null);
            let items = if parts.optional && parts.dynamic.is_none() {
                Vec::new()
            } else {
                ops_get_list(vm, ops, raw)?.unwrap_or_default()
            };
            let mut mapped = Vec::with_capacity(items.len());
            for item in items {
                let dynamic = dynamic_new(vm, ops, item)?;
                mapped.push(vm.apply(h, *function, &[dynamic])?);
            }
            vm.sequence("java/util/ArrayList", &mapped)?
        }
        ("asMapOpt", []) => {
            if let Some(error) = dyn_is_empty_error(&parts) {
                dyn_data_error(vm, Some(error))?
            } else {
                let raw = parts.value.unwrap_or(Null);
                match ops_get_map(vm, ops, raw)? {
                    Some(entries) => {
                        let mut pairs = Vec::with_capacity(entries.len());
                        for (key, value) in entries {
                            let key = dynamic_new(vm, ops, key)?;
                            let value = dynamic_new(vm, ops, value)?;
                            pairs.push(pair_new(vm, key, value)?);
                        }
                        let stream = vm.sequence("java/util/stream/Stream", &pairs)?;
                        data_success(vm, stream)?
                    }
                    None => data_error(vm, "Expected map")?,
                }
            }
        }
        ("asMap", [key_function, value_function]) => {
            let raw = parts.value.unwrap_or(Null);
            let entries = if parts.optional && parts.dynamic.is_none() {
                Vec::new()
            } else {
                ops_get_map(vm, ops, raw)?.unwrap_or_default()
            };
            let mut elements = Vec::with_capacity(entries.len() * 2);
            for (key, value) in entries {
                let key = dynamic_new(vm, ops, key)?;
                let value = dynamic_new(vm, ops, value)?;
                let mapped_key = vm.apply(h, *key_function, &[key])?;
                let mapped_value = vm.apply(h, *value_function, &[value])?;
                elements.push(mapped_key);
                elements.push(mapped_value);
            }
            vm.sequence("java/util/LinkedHashMap", &elements)?
        }
        ("asListOpt", [function]) => {
            if let Some(error) = dyn_is_empty_error(&parts) {
                dyn_data_error(vm, Some(error))?
            } else {
                let raw = parts.value.unwrap_or(Null);
                match ops_get_list(vm, ops, raw)? {
                    Some(items) => {
                        let mut mapped = Vec::with_capacity(items.len());
                        for item in items {
                            let dynamic = dynamic_new(vm, ops, item)?;
                            mapped.push(vm.apply(h, *function, &[dynamic])?);
                        }
                        let list = vm.sequence("java/util/ArrayList", &mapped)?;
                        data_success(vm, list)?
                    }
                    None => data_error(vm, "Expected list")?,
                }
            }
        }
        ("asMapOpt", [key_function, value_function]) => {
            if let Some(error) = dyn_is_empty_error(&parts) {
                dyn_data_error(vm, Some(error))?
            } else {
                let raw = parts.value.unwrap_or(Null);
                match ops_get_map(vm, ops, raw)? {
                    Some(entries) => {
                        let mut elements = Vec::with_capacity(entries.len() * 2);
                        for (key, value) in entries {
                            let key = dynamic_new(vm, ops, key)?;
                            let value = dynamic_new(vm, ops, value)?;
                            let mapped_key = vm.apply(h, *key_function, &[key])?;
                            let mapped_value = vm.apply(h, *value_function, &[value])?;
                            elements.push(mapped_key);
                            elements.push(mapped_value);
                        }
                        let map = vm.sequence("java/util/LinkedHashMap", &elements)?;
                        data_success(vm, map)?
                    }
                    None => data_error(vm, "Expected map")?,
                }
            }
        }
        ("asByteBufferOpt", []) => {
            if let Some(error) = dyn_is_empty_error(&parts) {
                dyn_data_error(vm, Some(error))?
            } else {
                let raw = parts.value.unwrap_or(Null);
                match ops_get_bytes(vm, ops, raw)? {
                    Some(bytes) => {
                        let buffer = byte_buffer_from_bytes(vm, bytes)?;
                        data_success(vm, buffer)?
                    }
                    None => data_error(vm, "Expected byte buffer")?,
                }
            }
        }
        ("asByteBuffer", []) => {
            let raw = parts.value.unwrap_or(Null);
            let bytes = if parts.optional && parts.dynamic.is_none() {
                Vec::new()
            } else {
                ops_get_bytes(vm, ops, raw)?.unwrap_or_default()
            };
            byte_buffer_from_bytes(vm, bytes)?
        }
        ("asIntStreamOpt", []) => {
            if let Some(error) = dyn_is_empty_error(&parts) {
                dyn_data_error(vm, Some(error))?
            } else {
                let raw = parts.value.unwrap_or(Null);
                match ops_get_int_stream(vm, ops, raw)? {
                    Some(values) => {
                        let items = values.iter().map(|value| I(*value)).collect::<Vec<_>>();
                        let stream = vm.sequence("java/util/stream/IntStream", &items)?;
                        data_success(vm, stream)?
                    }
                    None => data_error(vm, "Expected int stream")?,
                }
            }
        }
        ("asIntStream", []) => {
            let raw = parts.value.unwrap_or(Null);
            let values = if parts.optional && parts.dynamic.is_none() {
                Vec::new()
            } else {
                ops_get_int_stream(vm, ops, raw)?.unwrap_or_default()
            };
            let items = values.iter().map(|value| I(*value)).collect::<Vec<_>>();
            vm.sequence("java/util/stream/IntStream", &items)?
        }
        ("asLongStreamOpt", []) => {
            if let Some(error) = dyn_is_empty_error(&parts) {
                dyn_data_error(vm, Some(error))?
            } else {
                let raw = parts.value.unwrap_or(Null);
                match ops_get_long_stream(vm, ops, raw)? {
                    Some(values) => {
                        let items = values.iter().map(|value| J(*value)).collect::<Vec<_>>();
                        let stream = vm.sequence("java/util/stream/LongStream", &items)?;
                        data_success(vm, stream)?
                    }
                    None => data_error(vm, "Expected long stream")?,
                }
            }
        }
        ("asLongStream", []) => {
            let raw = parts.value.unwrap_or(Null);
            let values = if parts.optional && parts.dynamic.is_none() {
                Vec::new()
            } else {
                ops_get_long_stream(vm, ops, raw)?.unwrap_or_default()
            };
            let items = values.iter().map(|value| J(*value)).collect::<Vec<_>>();
            vm.sequence("java/util/stream/LongStream", &items)?
        }
        ("getElement", [key]) => {
            if let Some(error) = dyn_is_empty_error(&parts) {
                dyn_data_error(vm, Some(error))?
            } else {
                let raw = parts.value.unwrap_or(Null);
                let Some(key) = value_string(vm, *key)? else {
                    return Err("expected key string".into());
                };
                match ops_get_field(vm, ops, raw, &key)? {
                    Some(value) => data_success(vm, value)?,
                    None => data_error(vm, &format!("No key {key} in map"))?,
                }
            }
        }
        ("getElement", [key, default]) => {
            if parts.optional && parts.dynamic.is_none() {
                *default
            } else {
                let raw = parts.value.unwrap_or(Null);
                let Some(key) = value_string(vm, *key)? else {
                    return Err("expected key string".into());
                };
                ops_get_field(vm, ops, raw, &key)?.unwrap_or(*default)
            }
        }
        ("getGeneric", [key]) => {
            if let Some(error) = dyn_is_empty_error(&parts) {
                dyn_data_error(vm, Some(error))?
            } else {
                let raw = parts.value.unwrap_or(Null);
                let Some(key) = ops_get_string(vm, ops, *key)? else {
                    return Ok(Some(data_error(vm, "Expected string key")?));
                };
                match ops_get_field(vm, ops, raw, &key)? {
                    Some(value) => data_success(vm, value)?,
                    None => data_error(vm, &format!("No key {key} in map"))?,
                }
            }
        }
        ("getElementGeneric", [key]) => {
            if let Some(error) = dyn_is_empty_error(&parts) {
                dyn_data_error(vm, Some(error))?
            } else {
                let raw = parts.value.unwrap_or(Null);
                let Some(key) = ops_get_string(vm, ops, *key)? else {
                    return Ok(Some(data_error(vm, "Expected string key")?));
                };
                match ops_get_field(vm, ops, raw, &key)? {
                    Some(value) => data_success(vm, value)?,
                    None => data_error(vm, &format!("No key {key} in map"))?,
                }
            }
        }
        ("getElementGeneric", [key, default]) => {
            if parts.optional && parts.dynamic.is_none() {
                *default
            } else {
                let raw = parts.value.unwrap_or(Null);
                let Some(key) = ops_get_string(vm, ops, *key)? else {
                    return Ok(Some(*default));
                };
                ops_get_field(vm, ops, raw, &key)?.unwrap_or(*default)
            }
        }
        ("decode", [decoder]) => {
            if let Some(error) = dyn_is_empty_error(&parts) {
                dyn_data_error(vm, Some(error))?
            } else {
                let raw = parts.value.unwrap_or(Null);
                let result = decode_any(h, vm, *decoder, ops, raw)?;
                match result_to_outcome(h, vm, result)? {
                    Outcome::Success(value) => {
                        let pair = if pair_parts(vm, value)?.is_some() {
                            value
                        } else {
                            let leftover = ops_empty(vm, ops)?;
                            pair_new(vm, value, leftover)?
                        };
                        data_success(vm, pair)?
                    }
                    Outcome::Partial(value, message) => {
                        let pair = if pair_parts(vm, value)?.is_some() {
                            value
                        } else {
                            let leftover = ops_empty(vm, ops)?;
                            pair_new(vm, value, leftover)?
                        };
                        data_partial(vm, pair, &message)?
                    }
                    Outcome::Error(message) => data_error(vm, &message)?,
                }
            }
        }
        ("read", [decoder]) => {
            if let Some(error) = dyn_is_empty_error(&parts) {
                dyn_data_error(vm, Some(error))?
            } else {
                let raw = parts.value.unwrap_or(Null);
                dyn_read_value(h, vm, *decoder, ops, raw)?
            }
        }
        ("readList", [argument]) => {
            if let Some(error) = dyn_is_empty_error(&parts) {
                dyn_data_error(vm, Some(error))?
            } else {
                let raw = parts.value.unwrap_or(Null);
                let Some(items) = ops_get_list(vm, ops, raw)? else {
                    return Ok(Some(data_error(vm, "Expected list")?));
                };
                let argument_class = vm.kind(*argument)?.to_owned();
                let is_decoder = is_codec_class(&argument_class) || argument_class == MAP_CODEC;
                let mut values = Vec::new();
                let mut error = None;
                for item in items {
                    let result = if is_decoder {
                        dyn_read_value(h, vm, *argument, ops, item)?
                    } else {
                        let dynamic = dynamic_new(vm, ops, item)?;
                        vm.apply(h, *argument, &[dynamic])?
                    };
                    match result_to_outcome(h, vm, result)? {
                        Outcome::Success(value) | Outcome::Partial(value, _) => values.push(value),
                        Outcome::Error(message) => {
                            error = Some(message);
                            break;
                        }
                    }
                }
                match error {
                    Some(message) => data_error(vm, &message)?,
                    None => {
                        let list = vm.sequence("java/util/ArrayList", &values)?;
                        data_success(vm, list)?
                    }
                }
            }
        }
        ("readMap", [key_decoder, second]) => {
            if let Some(error) = dyn_is_empty_error(&parts) {
                dyn_data_error(vm, Some(error))?
            } else {
                let raw = parts.value.unwrap_or(Null);
                let Some(entries) = ops_get_map(vm, ops, raw)? else {
                    return Ok(Some(data_error(vm, "Expected map")?));
                };
                let second_class = vm.kind(*second)?.to_owned();
                let is_decoder = is_codec_class(&second_class) || second_class == MAP_CODEC;
                let mut pairs = Vec::new();
                let mut error = None;
                for (key, value) in entries {
                    let key_result = dyn_read_value(h, vm, *key_decoder, ops, key)?;
                    let key = match result_to_outcome(h, vm, key_result)? {
                        Outcome::Success(value) | Outcome::Partial(value, _) => value,
                        Outcome::Error(message) => {
                            error = Some(message);
                            break;
                        }
                    };
                    let value_decoder = if is_decoder {
                        *second
                    } else {
                        vm.apply(h, *second, &[key])?
                    };
                    let value_result = dyn_read_value(h, vm, value_decoder, ops, value)?;
                    let value = match result_to_outcome(h, vm, value_result)? {
                        Outcome::Success(value) | Outcome::Partial(value, _) => value,
                        Outcome::Error(message) => {
                            error = Some(message);
                            break;
                        }
                    };
                    pairs.push(pair_new(vm, key, value)?);
                }
                match error {
                    Some(message) => data_error(vm, &message)?,
                    None => {
                        let list = vm.sequence("java/util/ArrayList", &pairs)?;
                        data_success(vm, list)?
                    }
                }
            }
        }
        ("remove", [key]) => {
            let Some(key) = value_string(vm, *key)? else {
                return Err("expected key string".into());
            };
            let raw = parts.value.unwrap_or(Null);
            let removed = ops_remove(vm, ops, raw, &key)?;
            dynamic_new(vm, ops, removed)?
        }
        ("set", [key, other]) => {
            let Some(key_text) = value_string(vm, *key)? else {
                return Err("expected key string".into());
            };
            let raw = parts.value.unwrap_or(Null);
            let other_raw = dyn_raw(vm, *other);
            let key_value = ops_create_string(vm, ops, &key_text)?;
            let outcome = ops_merge_to_map(vm, ops, raw, &[(key_value, other_raw)])?;
            match outcome {
                Outcome::Success(value) | Outcome::Partial(value, _) => {
                    dynamic_new(vm, ops, value)?
                }
                Outcome::Error(_) => o,
            }
        }
        ("update", [key, function]) => {
            let Some(key_text) = value_string(vm, *key)? else {
                return Err("expected key string".into());
            };
            let raw = parts.value.unwrap_or(Null);
            let current = ops_get_field(vm, ops, raw, &key_text)?.unwrap_or(ops_empty(vm, ops)?);
            let current_dynamic = dynamic_new(vm, ops, current)?;
            let updated = vm.apply(h, *function, &[current_dynamic])?;
            let updated_raw = dyn_raw(vm, updated);
            let key_value = ops_create_string(vm, ops, &key_text)?;
            let outcome = ops_merge_to_map(vm, ops, raw, &[(key_value, updated_raw)])?;
            match outcome {
                Outcome::Success(value) | Outcome::Partial(value, _) => {
                    dynamic_new(vm, ops, value)?
                }
                Outcome::Error(_) => o,
            }
        }
        ("updateGeneric", [key, function]) => {
            let raw = parts.value.unwrap_or(Null);
            let key_text = ops_get_string(vm, ops, *key)?;
            let current = match &key_text {
                Some(name) => ops_get_field(vm, ops, raw, name)?.unwrap_or(ops_empty(vm, ops)?),
                None => ops_empty(vm, ops)?,
            };
            let updated = vm.apply(h, *function, &[current])?;
            let outcome = ops_merge_to_map(vm, ops, raw, &[(*key, updated)])?;
            match outcome {
                Outcome::Success(value) | Outcome::Partial(value, _) => {
                    dynamic_new(vm, ops, value)?
                }
                Outcome::Error(_) => o,
            }
        }
        ("setFieldIfPresent", [key, optional]) => {
            let Some(key_text) = value_string(vm, *key)? else {
                return Err("expected key string".into());
            };
            let raw = parts.value.unwrap_or(Null);
            let some = if vm.kind(*optional).ok() == Some(OPTIONAL) {
                vm.obj(*optional)?.get("#some")
            } else {
                None
            };
            let outcome = match some {
                Some(other) => {
                    let key_value = ops_create_string(vm, ops, &key_text)?;
                    ops_merge_to_map(vm, ops, raw, &[(key_value, dyn_raw(vm, other))])?
                }
                None => {
                    let removed = ops_remove(vm, ops, raw, &key_text)?;
                    Outcome::Success(removed)
                }
            };
            match outcome {
                Outcome::Success(value) | Outcome::Partial(value, _) => {
                    dynamic_new(vm, ops, value)?
                }
                Outcome::Error(_) => o,
            }
        }
        ("renameField", [old, new]) => {
            let (Some(old), Some(new)) = (value_string(vm, *old)?, value_string(vm, *new)?) else {
                return Err("expected key string".into());
            };
            let raw = parts.value.unwrap_or(Null);
            let Some(found) = ops_get_field(vm, ops, raw, &old)? else {
                return Ok(Some(o));
            };
            let removed = ops_remove(vm, ops, raw, &old)?;
            let key_value = ops_create_string(vm, ops, &new)?;
            let outcome = ops_merge_to_map(vm, ops, removed, &[(key_value, found)])?;
            match outcome {
                Outcome::Success(value) | Outcome::Partial(value, _) => {
                    dynamic_new(vm, ops, value)?
                }
                Outcome::Error(_) => o,
            }
        }
        ("replaceField", [old, new, optional]) => {
            let (Some(old), Some(new)) = (value_string(vm, *old)?, value_string(vm, *new)?) else {
                return Err("expected key string".into());
            };
            let raw = parts.value.unwrap_or(Null);
            let removed = ops_remove(vm, ops, raw, &old)?;
            let some = if vm.kind(*optional).ok() == Some(OPTIONAL) {
                vm.obj(*optional)?.get("#some")
            } else {
                None
            };
            let value = if let Some(other) = some {
                let key_value = ops_create_string(vm, ops, &new)?;
                let outcome = ops_merge_to_map(vm, ops, removed, &[(key_value, dyn_raw(vm, other))])?;
                match outcome {
                    Outcome::Success(value) | Outcome::Partial(value, _) => value,
                    Outcome::Error(_) => removed,
                }
            } else {
                removed
            };
            dynamic_new(vm, ops, value)?
        }
        ("renameAndFixField", [old, new, function]) => {
            let (Some(old), Some(new)) = (value_string(vm, *old)?, value_string(vm, *new)?) else {
                return Err("expected key string".into());
            };
            let raw = parts.value.unwrap_or(Null);
            let Some(found) = ops_get_field(vm, ops, raw, &old)? else {
                return Ok(Some(o));
            };
            let removed = ops_remove(vm, ops, raw, &old)?;
            let found_dynamic = dynamic_new(vm, ops, found)?;
            let fixed = vm.apply(h, *function, &[found_dynamic])?;
            let key_value = ops_create_string(vm, ops, &new)?;
            let outcome = ops_merge_to_map(vm, ops, removed, &[(key_value, dyn_raw(vm, fixed))])?;
            match outcome {
                Outcome::Success(value) | Outcome::Partial(value, _) => {
                    dynamic_new(vm, ops, value)?
                }
                Outcome::Error(_) => o,
            }
        }
        ("merge", [other]) | ("merge", [other, _]) => {
            let raw = parts.value.unwrap_or(Null);
            let other_entries = value_map(vm, dyn_raw(vm, *other))?.unwrap_or_default();
            let outcome = ops_merge_to_map(vm, ops, raw, &other_entries)?;
            match outcome {
                Outcome::Success(value) | Outcome::Partial(value, _) => {
                    optional_dynamic_raw(vm, ops, Some(value))?
                }
                Outcome::Error(message) => optional_dynamic_error(vm, ops, &message)?,
            }
        }
        ("getMapValues", []) => {
            if let Some(error) = dyn_is_empty_error(&parts) {
                dyn_data_error(vm, Some(error))?
            } else {
                let raw = parts.value.unwrap_or(Null);
                match ops_get_map(vm, ops, raw)? {
                    Some(entries) => {
                        let mut elements = Vec::with_capacity(entries.len() * 2);
                        for (key, value) in entries {
                            let key = dynamic_new(vm, ops, key)?;
                            let value = dynamic_new(vm, ops, value)?;
                            elements.push(key);
                            elements.push(value);
                        }
                        let map = vm.sequence("java/util/LinkedHashMap", &elements)?;
                        data_success(vm, map)?
                    }
                    None => data_error(vm, "Expected map")?,
                }
            }
        }
        ("updateMapValues", [function]) => {
            let raw = parts.value.unwrap_or(Null);
            let entries = ops_get_map(vm, ops, raw)?.unwrap_or_default();
            let mut elements = Vec::with_capacity(entries.len() * 2);
            for (key, value) in entries {
                let key = dynamic_new(vm, ops, key)?;
                let value = dynamic_new(vm, ops, value)?;
                let pair = pair_new(vm, key, value)?;
                let mapped = vm.apply(h, *function, &[pair])?;
                if let Some((new_key, new_value)) = pair_parts(vm, mapped)? {
                    elements.push(dyn_raw(vm, new_key));
                    elements.push(dyn_raw(vm, new_value));
                }
            }
            let pairs = elements
                .chunks_exact(2)
                .map(|pair| (pair[0], pair[1]))
                .collect::<Vec<_>>();
            let map = ops_create_map(vm, ops, &pairs)?;
            dynamic_new(vm, ops, map)?
        }
        ("emptyMap", []) => {
            let map = ops_empty_map(vm, ops)?;
            dynamic_new(vm, ops, map)?
        }
        ("emptyList", []) => {
            let list = ops_empty_list(vm, ops)?;
            dynamic_new(vm, ops, list)?
        }
        ("orElseEmptyMap", []) => {
            if let Some(dynamic) = parts.dynamic {
                dynamic
            } else {
                let map = ops_empty_map(vm, ops)?;
                dynamic_new(vm, ops, map)?
            }
        }
        ("orElseEmptyList", []) => {
            if let Some(dynamic) = parts.dynamic {
                dynamic
            } else {
                let list = ops_empty_list(vm, ops)?;
                dynamic_new(vm, ops, list)?
            }
        }
        ("createNumeric", [value]) => {
            let Some(num) = value_num(vm, *value)? else {
                return Err("expected number".into());
            };
            let created = ops_create_num(vm, ops, num)?;
            dynamic_new(vm, ops, created)?
        }
        ("createByte", [value]) => {
            let Some(num) = value_num(vm, *value)?.and_then(Num::as_i64) else {
                return Err("expected byte".into());
            };
            let created = ops_create_num(vm, ops, Num::Byte(num as i8))?;
            dynamic_new(vm, ops, created)?
        }
        ("createShort", [value]) => {
            let Some(num) = value_num(vm, *value)?.and_then(Num::as_i64) else {
                return Err("expected short".into());
            };
            let created = ops_create_num(vm, ops, Num::Short(num as i16))?;
            dynamic_new(vm, ops, created)?
        }
        ("createInt", [value]) => {
            let Some(num) = value_num(vm, *value)?.and_then(Num::as_i64) else {
                return Err("expected int".into());
            };
            let created = ops_create_num(vm, ops, Num::Int(num as i32))?;
            dynamic_new(vm, ops, created)?
        }
        ("createLong", [value]) => {
            let Some(num) = value_num(vm, *value)?.and_then(Num::as_i64) else {
                return Err("expected long".into());
            };
            let created = ops_create_num(vm, ops, Num::Long(num))?;
            dynamic_new(vm, ops, created)?
        }
        ("createFloat", [value]) => {
            let Some(num) = value_num(vm, *value)?.map(Num::as_f64) else {
                return Err("expected float".into());
            };
            let created = ops_create_num(vm, ops, Num::Float(num as f32))?;
            dynamic_new(vm, ops, created)?
        }
        ("createDouble", [value]) => {
            let Some(num) = value_num(vm, *value)?.map(Num::as_f64) else {
                return Err("expected double".into());
            };
            let created = ops_create_num(vm, ops, Num::Double(num))?;
            dynamic_new(vm, ops, created)?
        }
        ("createBoolean", [value]) => {
            let Some(flag) = value_bool(vm, *value)? else {
                return Err("expected boolean".into());
            };
            let created = ops_create_bool(vm, ops, flag)?;
            dynamic_new(vm, ops, created)?
        }
        ("createString", [value]) => {
            let Some(text) = value_string(vm, *value)? else {
                return Err("expected string".into());
            };
            let created = ops_create_string(vm, ops, &text)?;
            dynamic_new(vm, ops, created)?
        }
        ("createList", [stream]) => {
            let items = value_list(vm, *stream)?.unwrap_or_default();
            let raws = items.iter().map(|item| dyn_raw(vm, *item)).collect::<Vec<_>>();
            let created = ops_create_list(vm, ops, &raws)?;
            dynamic_new(vm, ops, created)?
        }
        ("createMap", [map]) => {
            let entries = value_map(vm, *map)?.unwrap_or_default();
            let raws = entries
                .iter()
                .map(|(key, value)| (dyn_raw(vm, *key), dyn_raw(vm, *value)))
                .collect::<Vec<_>>();
            let created = ops_create_map(vm, ops, &raws)?;
            dynamic_new(vm, ops, created)?
        }
        ("createByteList", [buffer]) => {
            let bytes = bytes_from_value(vm, *buffer)?;
            let created = ops_create_bytes(vm, ops, &bytes)?;
            dynamic_new(vm, ops, created)?
        }
        ("createIntList", [stream]) => {
            let items = value_list(vm, *stream)?.unwrap_or_default();
            let mut values = Vec::with_capacity(items.len());
            for item in items {
                values.push(item.int()?);
            }
            let created = ops_create_int_stream(vm, ops, &values)?;
            dynamic_new(vm, ops, created)?
        }
        ("createLongList", [stream]) => {
            let items = value_list(vm, *stream)?.unwrap_or_default();
            let mut values = Vec::with_capacity(items.len());
            for item in items {
                values.push(item.long()?);
            }
            let created = ops_create_long_stream(vm, ops, &values)?;
            dynamic_new(vm, ops, created)?
        }
        _ => return Ok(None),
    };
    Ok(Some(value))
}


pub(super) fn binding(
    h: &mut Host,
    vm: &mut Vm,
    m: &Method,
    o: Value,
    a: &[Value],
) -> Result<Option<Value>> {
    let c = m.owner.as_str();
    let n = m.name.as_str();
    if let Some(value) = native_function_binding(h, vm, m, a)? {
        return Ok(Some(value));
    }
    if let Some(value) = data_result_binding(h, vm, m, o, a)? {
        return Ok(Some(value));
    }
    if c == COMPILABLE && n == "codec" && a.len() == 1 {
        return Ok(Some(codec_new(vm, CODEC, "compilable", vec![a[0]])?));
    }
    if c == LIFECYCLE {
        let value = match (n, a) {
            ("stable", []) => vm.intern(LIFECYCLE, "stable")?,
            ("experimental", []) => vm.intern(LIFECYCLE, "experimental")?,
            ("deprecated", [ticks]) => {
                let value = vm.alloc(LIFECYCLE)?;
                vm.obj_mut(value)?.text = "deprecated".into();
                vm.set(value, "#ticks", *ticks)?;
                value
            }
            ("add", [_]) => o,
            _ => return Ok(None),
        };
        return Ok(Some(value));
    }
    if c == PAIR {
        let value = match (n, a) {
            ("<init>", [first, second]) => {
                vm.set(o, "#first", *first)?;
                vm.set(o, "#second", *second)?;
                Void
            }
            ("of", [first, second]) => pair_new(vm, *first, *second)?,
            ("getFirst", []) => vm.obj(o)?.get("#first").unwrap_or(Null),
            ("getSecond", []) => vm.obj(o)?.get("#second").unwrap_or(Null),
            ("swap", []) => {
                let first = vm.obj(o)?.get("#first").unwrap_or(Null);
                let second = vm.obj(o)?.get("#second").unwrap_or(Null);
                pair_new(vm, second, first)?
            }
            ("mapFirst", [function]) => {
                let first = vm.apply(h, *function, &[vm.obj(o)?.get("#first").unwrap_or(Null)])?;
                pair_new(vm, first, vm.obj(o)?.get("#second").unwrap_or(Null))?
            }
            ("mapSecond", [function]) => {
                let second = vm.apply(h, *function, &[vm.obj(o)?.get("#second").unwrap_or(Null)])?;
                pair_new(vm, vm.obj(o)?.get("#first").unwrap_or(Null), second)?
            }
            ("unbox", [value]) => *value,
            ("toString", []) => {
                let first = vm.obj(o)?.get("#first").unwrap_or(Null);
                let second = vm.obj(o)?.get("#second").unwrap_or(Null);
                let text = format!("({}, {})", vm.display(first)?, vm.display(second)?);
                vm.string(&text)?
            }
            ("equals", [other]) => {
                let equal = if vm.kind(*other).ok() == Some(PAIR) {
                    let left_first = vm.obj(o)?.get("#first").unwrap_or(Null);
                    let left_second = vm.obj(o)?.get("#second").unwrap_or(Null);
                    let right_first = vm.obj(*other)?.get("#first").unwrap_or(Null);
                    let right_second = vm.obj(*other)?.get("#second").unwrap_or(Null);
                    values_equal(vm, left_first, right_first)
                        && values_equal(vm, left_second, right_second)
                } else {
                    false
                };
                I(equal as i32)
            }
            ("hashCode", []) => {
                let first = vm.obj(o)?.get("#first").unwrap_or(Null);
                let second = vm.obj(o)?.get("#second").unwrap_or(Null);
                let mut hash = 1i32;
                for value in [first, second] {
                    hash = hash.wrapping_mul(31).wrapping_add(match value {
                        I(v) => v,
                        J(v) => (v ^ (v >> 32)) as i32,
                        F(v) => v.to_bits() as i32,
                        D(v) => (v.to_bits() ^ (v.to_bits() >> 32)) as i32,
                        _ => vm.display(value)?.encode_utf16().fold(0i32, |h, u| h.wrapping_mul(31).wrapping_add(u as i32)),
                    });
                }
                I(hash)
            }
            _ => return Ok(None),
        };
        return Ok(Some(value));
    }
    if c == EITHER {
        let value = match (n, a) {
            ("left", [value]) => either_left(vm, *value)?,
            ("right", [value]) => either_right(vm, *value)?,
            ("left", []) => optional_new(vm, either_left_value(vm, o))?,
            ("right", []) => optional_new(vm, either_right_value(vm, o))?,
            ("mapLeft", [function]) => {
                if let Some(value) = either_left_value(vm, o) {
                    let mapped = vm.apply(h, *function, &[value])?;
                    either_left(vm, mapped)?
                } else {
                    o
                }
            }
            ("mapRight", [function]) => {
                if let Some(value) = either_right_value(vm, o) {
                    let mapped = vm.apply(h, *function, &[value])?;
                    either_right(vm, mapped)?
                } else {
                    o
                }
            }
            ("mapBoth", [left, right]) => {
                if let Some(value) = either_left_value(vm, o) {
                    let mapped = vm.apply(h, *left, &[value])?;
                    either_left(vm, mapped)?
                } else if let Some(value) = either_right_value(vm, o) {
                    let mapped = vm.apply(h, *right, &[value])?;
                    either_right(vm, mapped)?
                } else {
                    o
                }
            }
            ("map", [left, right]) => {
                if let Some(value) = either_left_value(vm, o) {
                    vm.apply(h, *left, &[value])?
                } else if let Some(value) = either_right_value(vm, o) {
                    vm.apply(h, *right, &[value])?
                } else {
                    o
                }
            }
            ("ifLeft", [consumer]) => {
                if let Some(value) = either_left_value(vm, o) {
                    vm.apply(h, *consumer, &[value])?;
                }
                o
            }
            ("ifRight", [consumer]) => {
                if let Some(value) = either_right_value(vm, o) {
                    vm.apply(h, *consumer, &[value])?;
                }
                o
            }
            ("orThrow", []) => {
                either_left_value(vm, o)
                    .or_else(|| either_right_value(vm, o))
                    .ok_or("empty either")?
            }
            ("swap", []) => {
                if let Some(value) = either_left_value(vm, o) {
                    either_right(vm, value)?
                } else if let Some(value) = either_right_value(vm, o) {
                    either_left(vm, value)?
                } else {
                    o
                }
            }
            ("flatMap", [function]) => {
                if let Some(value) = either_left_value(vm, o) {
                    vm.apply(h, *function, &[value])?
                } else {
                    o
                }
            }
            ("unwrap", [either]) => {
                either_left_value(vm, *either)
                    .or_else(|| either_right_value(vm, *either))
                    .ok_or("empty either")?
            }
            ("unbox", [value]) => *value,
            ("toString", []) => {
                let text = if let Some(value) = either_left_value(vm, o) {
                    format!("Left[{}]", vm.display(value)?)
                } else if let Some(value) = either_right_value(vm, o) {
                    format!("Right[{}]", vm.display(value)?)
                } else {
                    "Either".into()
                };
                vm.string(&text)?
            }
            ("equals", [other]) => {
                let equal = if vm.kind(*other).ok() == Some(EITHER) {
                    if let (Some(left), Some(right)) = (
                        either_left_value(vm, o),
                        either_left_value(vm, *other),
                    ) {
                        values_equal(vm, left, right)
                    } else if let (Some(left), Some(right)) = (
                        either_right_value(vm, o),
                        either_right_value(vm, *other),
                    ) {
                        values_equal(vm, left, right)
                    } else {
                        false
                    }
                } else {
                    false
                };
                I(equal as i32)
            }
            _ => return Ok(None),
        };
        return Ok(Some(value));
    }
    if c == KEYABLE {
        let value = match (n, a) {
            ("forStrings", [supplier]) => {
                let keyable = vm.alloc(KEYABLE)?;
                vm.set(keyable, "#supplier", *supplier)?;
                keyable
            }
            ("keys", [ops]) => keyable_keys(h, vm, o, *ops)?,
            _ => return Ok(None),
        };
        return Ok(Some(value));
    }
    if c == MAP_LIKE {
        let value = match (n, a) {
            ("empty", []) => map_like_new(vm, Null, Vec::new())?,
            ("forMap", [map, ops]) => {
                let mut entries = Vec::new();
                let elements = vm.obj(*map)?.elements.clone();
                for pair in elements.chunks_exact(2) {
                    entries.push((pair[0], pair[1]));
                }
                map_like_new(vm, *ops, entries)?
            }
            ("get", [key]) => {
                let ops = vm.obj(o)?.get("#ops").unwrap_or(Null);
                map_like_get(vm, ops, o, *key)?
            }
            ("entries", []) => {
                let ops = vm.obj(o)?.get("#ops").unwrap_or(Null);
                map_like_stream(vm, ops, o)?
            }
            _ => return Ok(None),
        };
        return Ok(Some(value));
    }
    if c == RECORD_BUILDER || c == LIST_BUILDER {
        let is_list = c == LIST_BUILDER;
        let value = match (n, a) {
            ("ops", []) => vm.obj(o)?.get("#ops").unwrap_or(Null),
            ("withErrorsFrom", [result]) => {
                if vm.kind(*result).ok().is_some_and(is_data_result_class) {
                    if let Some(error) = vm.obj(*result)?.get("#error") {
                        let text = error_text(h, vm, error)?;
                        builder_error(vm, o, &text)?;
                    }
                }
                o
            }
            ("mapError", [function]) => {
                vm.set(o, "#map_error", *function)?;
                o
            }
            ("setLifecycle", [_]) => o,
            ("add", args) if is_list => {
                if args.len() == 1 {
                    let value = *args.first().unwrap();
                    if vm.kind(value).ok().is_some_and(is_data_result_class) {
                        builder_add_result(h, vm, o, value)?;
                    } else {
                        builder_push(vm, o, &[value])?;
                    }
                } else if args.len() == 2 {
                    let encoder = args[1];
                    let encoded = encode_codec(h, vm, encoder, vm.obj(o)?.get("#ops").unwrap_or(Null), args[0], 0)?;
                    match encoded {
                        Outcome::Success(value) => builder_push(vm, o, &[value])?,
                        Outcome::Error(message) => builder_error(vm, o, &message)?,
                        Outcome::Partial(value, message) => {
                            builder_push(vm, o, &[value])?;
                            builder_error(vm, o, &message)?;
                        }
                    }
                } else {
                    return Ok(None);
                }
                o
            }
            ("addAll", [values, encoder]) => {
                let ops = vm.obj(o)?.get("#ops").unwrap_or(Null);
                let items = value_list(vm, *values)?.unwrap_or_default();
                for item in items {
                    let encoded = encode_codec(h, vm, *encoder, ops, item, 0)?;
                    match encoded {
                        Outcome::Success(value) => builder_push(vm, o, &[value])?,
                        Outcome::Error(message) => builder_error(vm, o, &message)?,
                        Outcome::Partial(value, message) => {
                            builder_push(vm, o, &[value])?;
                            builder_error(vm, o, &message)?;
                        }
                    }
                }
                o
            }
            ("add", args) if !is_list => {
                if args.len() == 2 {
                    let key = args[0];
                    let value = args[1];
                    if vm.kind(key).ok().is_some_and(is_data_result_class) {
                        let key_outcome = result_to_outcome(h, vm, key)?;
                        let value_outcome = result_to_outcome(h, vm, value)?;
                        match (key_outcome, value_outcome) {
                            (Outcome::Success(key) | Outcome::Partial(key, _),
                             Outcome::Success(value) | Outcome::Partial(value, _)) => {
                                let key = if vm.kind(key).ok() == Some("java/lang/String") {
                                    let ops = vm.obj(o)?.get("#ops").unwrap_or(Null);
                                    let text = vm.text(key)?.to_owned();
                                    ops_create_string(vm, ops, &text)?
                                } else {
                                    key
                                };
                                builder_push(vm, o, &[key, value])?;
                            }
                            (Outcome::Error(message), _) | (_, Outcome::Error(message)) => {
                                builder_error(vm, o, &message)?;
                            }
                        }
                    } else if vm.kind(value).ok().is_some_and(is_data_result_class) {
                        match result_to_outcome(h, vm, value)? {
                            Outcome::Success(value) | Outcome::Partial(value, _) => {
                                let key = if vm.kind(key).ok() == Some("java/lang/String") {
                                    let ops = vm.obj(o)?.get("#ops").unwrap_or(Null);
                                    let text = vm.text(key)?.to_owned();
                                    ops_create_string(vm, ops, &text)?
                                } else {
                                    key
                                };
                                builder_push(vm, o, &[key, value])?;
                            }
                            Outcome::Error(message) => builder_error(vm, o, &message)?,
                        }
                    } else {
                        let key = if vm.kind(key).ok() == Some("java/lang/String") {
                            let ops = vm.obj(o)?.get("#ops").unwrap_or(Null);
                            let text = vm.text(key)?.to_owned();
                            ops_create_string(vm, ops, &text)?
                        } else {
                            key
                        };
                        builder_push(vm, o, &[key, value])?;
                    }
                } else if args.len() == 3 {
                    let key = args[0];
                    let value = args[1];
                    let encoder = args[2];
                    let encoded = encode_codec(h, vm, encoder, vm.obj(o)?.get("#ops").unwrap_or(Null), value, 0)?;
                    let key = if vm.kind(key).ok() == Some("java/lang/String") {
                        let ops = vm.obj(o)?.get("#ops").unwrap_or(Null);
                        let text = vm.text(key)?.to_owned();
                        ops_create_string(vm, ops, &text)?
                    } else {
                        key
                    };
                    match encoded {
                        Outcome::Success(value) => builder_push(vm, o, &[key, value])?,
                        Outcome::Error(message) => builder_error(vm, o, &message)?,
                        Outcome::Partial(value, message) => {
                            builder_push(vm, o, &[key, value])?;
                            builder_error(vm, o, &message)?;
                        }
                    }
                } else {
                    return Ok(None);
                }
                o
            }
            ("build", [prefix]) => builder_build(h, vm, o, *prefix, is_list)?,
            _ => return Ok(None),
        };
        return Ok(Some(value));
    }
    if let Some(value) = dynamic_binding(h, vm, m, o, a)? {
        return Ok(Some(value));
    }
    if c == RECORD {
        let value = match (n, a) {
            ("instance", []) => vm.alloc(RECORD_INSTANCE)?,
            ("create" | "mapCodec", [factory]) => {
                let instance = vm.alloc(RECORD_INSTANCE)?;
                let app = vm.apply(h, *factory, &[instance])?;
                let map_codec = record_build_map_codec(vm, app)?;
                if n == "create" {
                    codec_new_parent(vm, CODEC, "codec", map_codec, Vec::new())?
                } else {
                    map_codec
                }
            }
            ("build", [app]) => record_build_map_codec(vm, *app)?,
            ("of", [getter, name, codec]) => {
                let map_codec = map_codec_new_parent(vm, "fieldOf", *codec, vec![*name])?;
                codec_new_parent(vm, RECORD, "field", map_codec, vec![*getter])?
            }
            ("of", [getter, map_codec]) => {
                codec_new_parent(vm, RECORD, "field", *map_codec, vec![*getter])?
            }
            ("point" | "stable", [value]) | ("point", [value, _]) => {
                codec_new(vm, RECORD, "point", vec![*value])?
            }
            ("deprecated", [value, _]) => codec_new(vm, RECORD, "point", vec![*value])?,
            ("unbox", [app]) => *app,
            _ => return Ok(None),
        };
        return Ok(Some(value));
    }
    if c == RECORD_INSTANCE {
        let value = match (n, a) {
            ("group", args) if !args.is_empty() => {
                let mut fields = Vec::new();
                for value in args {
                    let class = vm.kind(*value)?;
                    if products_class(class).is_some() || class == RECORD_GROUP {
                        fields.extend(products_fields(vm, *value)?);
                    } else {
                        fields.push(*value);
                    }
                }
                let class = format!("{PRODUCTS}$P{}", fields.len());
                let object = vm.sequence(&class, &fields)?;
                vm.obj_mut(object)?.text = "group".into();
                object
            }
            ("point" | "stable", [value]) | ("point", [value, _]) => {
                codec_new(vm, RECORD, "point", vec![*value])?
            }
            ("deprecated", [value, _]) => codec_new(vm, RECORD, "point", vec![*value])?,
            ("ap2", [function, a, b]) => products_apply(h, vm, &[*a, *b], *function)?,
            ("ap3", [function, a, b, c]) => products_apply(h, vm, &[*a, *b, *c], *function)?,
            ("ap4", [function, a, b, c, d]) => products_apply(h, vm, &[*a, *b, *c, *d], *function)?,
            ("map", [function, app]) => products_apply(h, vm, &[*app], *function)?,
            _ => return Ok(None),
        };
        return Ok(Some(value));
    }
    if c == RECORD_GROUP || products_class(c).is_some() {
        let value = match (n, a) {
            ("and", [other]) => {
                let mut fields = vm.obj(o)?.elements.clone();
                fields.extend(products_fields(vm, *other)?);
                let class = format!("{PRODUCTS}$P{}", fields.len());
                let object = vm.sequence(&class, &fields)?;
                vm.obj_mut(object)?.text = "group".into();
                object
            }
            ("apply", [_, constructor]) => {
                let fields = vm.obj(o)?.elements.clone();
                record_app_from(vm, fields, *constructor)?
            }
            (name, []) if name.starts_with('t') && name[1..].parse::<usize>().is_ok() => {
                let index = name[1..].parse::<usize>().unwrap_or(1).saturating_sub(1);
                vm.obj(o)?.elements.get(index).copied().unwrap_or(Null)
            }
            _ => return Ok(None),
        };
        return Ok(Some(value));
    }
    if c == MAP_CODEC && n == "<init>" {
        return Ok(Some(Void));
    }
    if o != Null
        && vm.kind(o).ok() == Some(MAP_CODEC)
        && n == "decode"
        && a.len() == 2
    {
        let entries = if vm.kind(a[1]).ok() == Some(MAP_LIKE) {
            map_like_entries(vm, a[1])?
        } else {
            ops_get_map(vm, a[0], a[1])?.unwrap_or_default()
        };
        let outcome = map_decode(h, vm, o, a[0], &entries, 0)?;
        return Ok(Some(outcome_to_result(vm, outcome)?));
    }
    if o != Null
        && vm.kind(o).ok() == Some(MAP_CODEC)
        && n == "encode"
        && a.len() == 3
    {
        let entries = match map_encode(h, vm, o, a[1], a[0], 0)? {
            MapOutcome::Success(entries) | MapOutcome::Partial(entries, _) => entries,
            MapOutcome::Error(message) => return Ok(Some(data_error(vm, &message)?)),
        };
        for (key, value) in entries {
            builder_push(vm, a[2], &[key, value])?;
        }
        return Ok(Some(a[2]));
    }
    if is_codec_class(c) {
        if let Some(value) = codec_binding(h, vm, m, o, a)? {
            return Ok(Some(value));
        }
    }
    if c == MAP_CODEC || c == SIMPLE_MAP_CODEC {
        if let Some(value) = map_codec_binding(h, vm, m, o, a)? {
            return Ok(Some(value));
        }
    }
    if let Some(value) = ops_binding(h, vm, m, o, a)? {
        return Ok(Some(value));
    }
    if c == "com/mojang/serialization/DynamicOps$MapEntries" && n == "accept" && a.len() == 1 {
        let map = vm.obj(o)?.get("#map").unwrap_or(Null);
        let entries = map_like_entries(vm, map)?;
        for (key, value) in entries {
            vm.apply(h, a[0], &[key, value])?;
        }
        return Ok(Some(Void));
    }
    if c == "com/mojang/serialization/DynamicOps$ListConsumer" && n == "accept" && a.len() == 1 {
        let items = vm
            .obj(o)?
            .get("#items")
            .map(|list| vm.obj(list).map(|o| o.elements.clone()))
            .transpose()?
            .unwrap_or_default();
        for item in items {
            vm.apply(h, a[0], &[item])?;
        }
        return Ok(Some(Void));
    }
    Ok(None)
}

fn codec_binding(
    h: &mut Host,
    vm: &mut Vm,
    m: &Method,
    o: Value,
    a: &[Value],
) -> Result<Option<Value>> {
    let n = m.name.as_str();
    let value = match (n, a) {
        ("keyCodec", []) => {
            let meta = codec_meta(vm, o)?;
            arg(&meta, 0)?
        }
        ("elementCodec", []) => {
            let meta = codec_meta(vm, o)?;
            arg(&meta, 1)?
        }
        ("parse", [dynamic]) if vm.kind(*dynamic).ok().is_some_and(|class| class == DYNAMIC || class == OPTIONAL_DYNAMIC) => {
            let ops = vm.obj(*dynamic)?.get("#ops").unwrap_or(Null);
            let input = vm.obj(*dynamic)?.get("#value").unwrap_or(Null);
            let outcome = decode_codec(h, vm, o, ops, input, 0)?;
            outcome_to_result(vm, outcome)?
        }
        ("parse", [ops, input]) => {
            let outcome = decode_codec(h, vm, o, *ops, *input, 0)?;
            outcome_to_result(vm, outcome)?
        }
        ("encodeStart", [ops, value]) => {
            let outcome = encode_codec(h, vm, o, *ops, *value, 0)?;
            outcome_to_result(vm, outcome)?
        }
        ("encode", [value, ops, _]) => {
            let outcome = encode_codec(h, vm, o, *ops, *value, 0)?;
            outcome_to_result(vm, outcome)?
        }
        ("decode", [dynamic]) if vm.kind(*dynamic).ok().is_some_and(|class| class == DYNAMIC || class == OPTIONAL_DYNAMIC) => {
            let ops = vm.obj(*dynamic)?.get("#ops").unwrap_or(Null);
            let input = vm.obj(*dynamic)?.get("#value").unwrap_or(Null);
            match decode_codec(h, vm, o, ops, input, 0)? {
                Outcome::Success(value) => {
                    let leftover = ops_empty(vm, ops)?;
                    let pair = pair_new(vm, value, leftover)?;
                    data_success(vm, pair)?
                }
                Outcome::Partial(value, message) => {
                    let leftover = ops_empty(vm, ops)?;
                    let pair = pair_new(vm, value, leftover)?;
                    data_partial(vm, pair, &message)?
                }
                Outcome::Error(message) => data_error(vm, &message)?,
            }
        }
        ("decode", [ops, input]) => match decode_codec(h, vm, o, *ops, *input, 0)? {
            Outcome::Success(value) => {
                let leftover = ops_empty(vm, *ops)?;
                let pair = pair_new(vm, value, leftover)?;
                data_success(vm, pair)?
            }
            Outcome::Partial(value, message) => {
                let leftover = ops_empty(vm, *ops)?;
                let pair = pair_new(vm, value, leftover)?;
                data_partial(vm, pair, &message)?
            }
            Outcome::Error(message) => data_error(vm, &message)?,
        },
        ("read", [ops, input]) => {
            let meta = codec_meta(vm, o)?;
            let Some(name) = primitive_name(&meta) else {
                return Ok(None);
            };
            let outcome = decode_primitive(vm, *ops, name, *input)?;
            outcome_to_result(vm, outcome)?
        }
        ("write", [ops, value]) => {
            let meta = codec_meta(vm, o)?;
            let Some(name) = primitive_name(&meta) else {
                return Ok(None);
            };
            let outcome = encode_primitive(vm, *ops, name, *value)?;
            outcome_to_result(vm, outcome)?
        }
        ("xmap", [first, second]) => codec_new_parent(vm, CODEC, "xmap", o, vec![*first, *second])?,
        ("comapFlatMap", [first, second]) => {
            codec_new_parent(vm, CODEC, "comapFlatMap", o, vec![*first, *second])?
        }
        ("flatComapMap", [first, second]) => {
            codec_new_parent(vm, CODEC, "flatComapMap", o, vec![*first, *second])?
        }
        ("flatXmap", [first, second]) => {
            codec_new_parent(vm, CODEC, "flatXmap", o, vec![*first, *second])?
        }
        ("map", [first]) => codec_new_parent(vm, CODEC, "map", o, vec![*first])?,
        ("flatMap", [first]) => codec_new_parent(vm, CODEC, "flatMap", o, vec![*first])?,
        ("validate", [validator]) => {
            codec_new_parent(vm, CODEC, "validate", o, vec![*validator])?
        }
        ("withLifecycle", [_]) | ("stable", []) | ("deprecated", [_]) => o,
        ("listOf", []) => codec_new_parent(vm, CODEC, "listOf", o, Vec::new())?,
        ("listOf", [min, max]) => codec_new_parent(vm, CODEC, "listOf", o, vec![*min, *max])?,
        ("sizeLimitedListOf", [max]) => {
            codec_new_parent(vm, CODEC, "listOf", o, vec![I(0), *max])?
        }
        ("list", [inner]) => codec_new(vm, CODEC, "list", vec![*inner])?,
        ("list", [inner, min, max]) => codec_new(vm, CODEC, "list", vec![*inner, *min, *max])?,
        ("fieldOf", [name]) => map_codec_new_parent(vm, "fieldOf", o, vec![*name])?,
        ("optionalFieldOf", args) if !args.is_empty() && args.len() <= 4 => {
            map_codec_new_parent(vm, "optionalFieldOf", o, args.to_vec())?
        }
        ("lenientOptionalFieldOf", args) if !args.is_empty() && args.len() <= 4 => {
            map_codec_new_parent(vm, "lenientOptionalFieldOf", o, args.to_vec())?
        }
        ("orElse", args) if !args.is_empty() => {
            codec_new_parent(vm, CODEC, "orElse", o, args.to_vec())?
        }
        ("orElseGet", args) if !args.is_empty() => {
            codec_new_parent(vm, CODEC, "orElseGet", o, args.to_vec())?
        }
        ("mapResult", [function]) => {
            codec_new_parent(vm, CODEC, "mapResult", o, vec![*function])?
        }
        ("promotePartial", [consumer]) => {
            codec_new_parent(vm, CODEC, "promotePartial", o, vec![*consumer])?
        }
        ("of", [encoder, decoder]) => {
            codec_new(vm, CODEC, "of", vec![*encoder, *decoder])?
        }
        ("of", [encoder, decoder, _]) => {
            codec_new(vm, CODEC, "of", vec![*encoder, *decoder])?
        }
        ("dispatchedMap", [key, value]) => {
            codec_new(vm, CODEC, "dispatchedMap", vec![*key, *value])?
        }
        ("unboundedMap", [key, value]) => {
            codec_new(vm, UNBOUNDED_MAP_CODEC, "unboundedMap", vec![*key, *value])?
        }
        ("simpleMap", [key, value, keyable]) => {
            map_codec_new(vm, "simpleMap", vec![*key, *value, *keyable])?
        }
        ("compoundList", [key, value]) => {
            codec_new(vm, CODEC, "compoundList", vec![*key, *value])?
        }
        ("checkRange", [min, max]) => {
            let state = vm.alloc(NATIVE_FN)?;
            let kind = vm.string("checkRange")?;
            vm.set(state, "#kind", kind)?;
            vm.set(state, "#min", *min)?;
            vm.set(state, "#max", *max)?;
            native_function(vm, "java/util/function/Function", "(Ljava/lang/Object;)Ljava/lang/Object;", state)?
        }
        ("withAlternative", [other]) if o != Null => {
            codec_new_parent(vm, CODEC, "withAlternative", o, vec![*other])?
        }
        ("withAlternative", [other, mapper]) if o != Null => {
            codec_new_parent(vm, CODEC, "withAlternative", o, vec![*other, *mapper])?
        }
        ("withAlternative", [first, second]) => {
            codec_new(vm, CODEC, "withAlternative", vec![*first, *second])?
        }
        ("withAlternative", [first, second, mapper]) => {
            codec_new(vm, CODEC, "withAlternative", vec![*first, *second, *mapper])?
        }
        ("pair", [left, right]) => codec_new(vm, CODEC, "pair", vec![*left, *right])?,
        ("either", [left, right]) => codec_new(vm, CODEC, "either", vec![*left, *right])?,
        ("xor", [left, right]) => codec_new(vm, CODEC, "xor", vec![*left, *right])?,
        ("mapPair", [left, right]) => map_codec_new(vm, "mapPair", vec![*left, *right])?,
        ("mapEither", [left, right]) => map_codec_new(vm, "mapEither", vec![*left, *right])?,
        ("optionalField", [name, codec, lenient]) => {
            let kind = if value_bool(vm, *lenient)?.unwrap_or(false) {
                "lenientOptionalFieldOf"
            } else {
                "optionalFieldOf"
            };
            map_codec_new_parent(vm, kind, *codec, vec![*name])?
        }
        ("intRange", [min, max]) => codec_new(vm, CODEC, "intRange", vec![*min, *max])?,
        ("floatRange", [min, max]) => codec_new(vm, CODEC, "floatRange", vec![*min, *max])?,
        ("doubleRange", [min, max]) => codec_new(vm, CODEC, "doubleRange", vec![*min, *max])?,
        ("string", [min, max]) => codec_new(vm, CODEC, "string", vec![*min, *max])?,
        ("sizeLimitedString", [max]) => codec_new(vm, CODEC, "sizeLimitedString", vec![*max])?,
        ("recursive", [name, function]) => codec_new(vm, CODEC, "recursive", vec![*name, *function])?,
        ("lazyInitialized", [supplier]) => codec_new(vm, CODEC, "lazy", vec![*supplier])?,
        ("stringResolver", [to, from]) => codec_new(vm, CODEC, "stringResolver", vec![*to, *from])?,
        ("dispatch" | "dispatchStable" | "dispatchMap", args) if args.len() == 2 => {
            let type_key = vm.string("type")?;
            let type_map = map_codec_new_parent(vm, "fieldOf", o, vec![type_key])?;
            let class = if n == "dispatchMap" { MAP_CODEC } else { CODEC };
            codec_new_parent(vm, class, n, type_map, args.to_vec())?
        }
        ("dispatch" | "dispatchStable" | "dispatchMap", args) if args.len() == 3 => {
            let type_map = map_codec_new_parent(vm, "fieldOf", o, vec![args[0]])?;
            let class = if n == "dispatchMap" { MAP_CODEC } else { CODEC };
            codec_new_parent(vm, class, n, type_map, vec![args[1], args[2]])?
        }
        ("partialDispatch", args) if args.len() == 2 => {
            let type_key = vm.string("type")?;
            let type_map = map_codec_new_parent(vm, "fieldOf", o, vec![type_key])?;
            codec_new_parent(vm, CODEC, "partialDispatch", type_map, args.to_vec())?
        }
        ("partialDispatch", args) if args.len() == 3 => {
            let type_map = map_codec_new_parent(vm, "fieldOf", o, vec![args[0]])?;
            codec_new_parent(vm, CODEC, "partialDispatch", type_map, vec![args[1], args[2]])?
        }
        _ => return Ok(None),
    };
    Ok(Some(value))
}

fn map_codec_binding(
    h: &mut Host,
    vm: &mut Vm,
    m: &Method,
    o: Value,
    a: &[Value],
) -> Result<Option<Value>> {
    let n = m.name.as_str();
    let value = match (n, a) {
        ("codec", []) => codec_new_parent(vm, CODEC, "codec", o, Vec::new())?,
        ("decode", [ops, input]) => {
            let entries = if vm.kind(*input).ok() == Some(MAP_LIKE) {
                map_like_entries(vm, *input)?
            } else {
                ops_get_map(vm, *ops, *input)?.unwrap_or_default()
            };
            let outcome = map_decode(h, vm, o, *ops, &entries, 0)?;
            outcome_to_result(vm, outcome)?
        }
        ("encode", [value, ops, builder]) => {
            let entries = match map_encode(h, vm, o, *ops, *value, 0)? {
                MapOutcome::Success(entries) => entries,
                MapOutcome::Partial(entries, message) => {
                    for (key, value) in &entries {
                        builder_push(vm, *builder, &[*key, *value])?;
                    }
                    builder_error(vm, *builder, &message)?;
                    return Ok(Some(*builder));
                }
                MapOutcome::Error(message) => {
                    builder_error(vm, *builder, &message)?;
                    return Ok(Some(*builder));
                }
            };
            for (key, value) in &entries {
                builder_push(vm, *builder, &[*key, *value])?;
            }
            *builder
        }
        ("encoder", []) => o,
        ("keys", [ops]) => {
            let meta = codec_meta(vm, o)?;
            if meta.kind == "simpleMap"
                && let Some(keyable) = meta.args.get(2).copied()
            {
                keyable_keys(h, vm, keyable, *ops)?
            } else {
                let names = codec_keys(vm, o)?;
                let mut items = Vec::with_capacity(names.len());
                for name in names {
                    items.push(ops_create_string(vm, *ops, &name)?);
                }
                vm.sequence("java/util/stream/Stream", &items)?
            }
        }
        ("of", [encoder, decoder]) => {
            map_codec_new(vm, "of", vec![*encoder, *decoder])?
        }
        ("of", [encoder, decoder, _]) => {
            map_codec_new(vm, "of", vec![*encoder, *decoder])?
        }
        ("assumeMapUnsafe", [codec]) => {
            map_codec_new_parent(vm, "assumeMap", *codec, Vec::new())?
        }
        ("xmap", [first, second]) => {
            map_codec_new_parent(vm, "xmap", o, vec![*first, *second])?
        }
        ("flatXmap", [first, second]) => {
            map_codec_new_parent(vm, "flatXmap", o, vec![*first, *second])?
        }
        ("map", [first]) => map_codec_new_parent(vm, "map", o, vec![*first])?,
        ("flatMap", [first]) => map_codec_new_parent(vm, "flatMap", o, vec![*first])?,
        ("validate", [validator]) => {
            map_codec_new_parent(vm, "validate", o, vec![*validator])?
        }
        ("fieldOf", [name]) => map_codec_new_parent(vm, "fieldOf", o, vec![*name])?,
        ("withLifecycle", [_]) | ("stable", []) | ("deprecated", [_]) | ("setPartial", [_]) => o,
        ("forGetter", [getter]) => codec_new_parent(vm, RECORD, "field", o, vec![*getter])?,
        ("dependent", [initial, splitter, combiner]) => {
            map_codec_new_parent(vm, "dependent", o, vec![*initial, *splitter, *combiner])?
        }
        ("mapResult", [function]) => {
            map_codec_new_parent(vm, "mapResult", o, vec![*function])?
        }
        ("orElse", args) if !args.is_empty() => {
            map_codec_new_parent(vm, "orElse", o, args.to_vec())?
        }
        ("orElseGet", args) if !args.is_empty() => {
            map_codec_new_parent(vm, "orElseGet", o, args.to_vec())?
        }
        ("unit", [value]) => map_codec_new(vm, "unit", vec![*value])?,
        ("unitCodec", [value]) => codec_new(vm, CODEC, "unit", vec![*value])?,
        ("recursive", [name, function]) => {
            map_codec_new(vm, "recursive", vec![*name, *function])?
        }
        ("dispatch" | "dispatchStable" | "dispatchMap", [type_getter, codec_getter]) => {
            let class = if n == "dispatchMap" { MAP_CODEC } else { CODEC };
            codec_new_parent(vm, class, n, o, vec![*type_getter, *codec_getter])?
        }
        ("partialDispatch", [type_getter, codec_getter]) => {
            codec_new_parent(vm, CODEC, "partialDispatch", o, vec![*type_getter, *codec_getter])?
        }
        _ => return Ok(None),
    };
    Ok(Some(value))
}

pub(super) fn is_a(name: &str, parent: &str) -> bool {
    if parent == "java/lang/Object" {
        return true;
    }
    if name.starts_with("com/mojang/datafixers/Products$P") && name[31..].chars().all(|c| c.is_ascii_digit()) {
        return matches!(parent, "com/mojang/datafixers/kinds/App" | "com/mojang/datafixers/Products");
    }
    matches!(
        (name, parent),
        (PRIMITIVE, CODEC | "com/mojang/serialization/Encoder" | "com/mojang/serialization/Decoder")
            | (
                CODEC | UNBOUNDED_MAP_CODEC,
                "com/mojang/serialization/Encoder" | "com/mojang/serialization/Decoder"
            )
            | (
                SIMPLE_MAP_CODEC,
                MAP_CODEC
                    | "com/mojang/serialization/MapDecoder"
                    | "com/mojang/serialization/MapEncoder"
                    | "com/mojang/serialization/Keyable"
                    | "com/mojang/serialization/CompressorHolder"
            )
            | (
                MAP_CODEC,
                "com/mojang/serialization/MapDecoder"
                    | "com/mojang/serialization/MapEncoder"
                    | "com/mojang/serialization/Keyable"
                    | "com/mojang/serialization/CompressorHolder"
            )
            | (
                "com/mojang/serialization/MapDecoder" | "com/mojang/serialization/MapEncoder",
                "com/mojang/serialization/Keyable"
            )
            | (
                DATA_RESULT | DATA_ERROR | DATA_SUCCESS,
                DATA_RESULT
            )
            | (DATA_RESULT | DATA_ERROR | DATA_SUCCESS | PAIR | EITHER | RECORD, "com/mojang/datafixers/kinds/App")
            | (
                JSON_OPS | JAVA_OPS | NBT_OPS | NULL_OPS | REGISTRY_OPS | DELEGATING_OPS,
                "com/mojang/serialization/DynamicOps"
            )
            | (REGISTRY_OPS, DELEGATING_OPS)
            | (DYNAMIC | "com/mojang/serialization/OptionalDynamic", "com/mojang/serialization/DynamicLike")
            | (
                RECORD_INSTANCE,
                "com/mojang/datafixers/kinds/Applicative" | "com/mojang/datafixers/kinds/Functor"
            )
            | (
                "com/mojang/serialization/codecs/RecordCodecBuilder$Group",
                "com/mojang/datafixers/kinds/App"
            )
            | (
                "com/mojang/serialization/ListBuilder" | "com/mojang/serialization/RecordBuilder",
                "com/mojang/serialization/Builder"
            )
            | (
                "net/minecraft/util/CompilableString",
                "java/lang/Object"
            )
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (Host, Vm) {
        (Host::default(), Vm::new(Default::default(), Default::default()))
    }

    fn get_field(vm: &mut Vm, owner: &str, name: &str, desc: &str) -> Value {
        field(vm, &Method::new(owner, name, desc))
            .unwrap()
            .unwrap_or_else(|| panic!("missing field {owner}.{name}"))
    }

    fn invoke(
        h: &mut Host,
        vm: &mut Vm,
        owner: &str,
        name: &str,
        desc: &str,
        recv: Value,
        args: &[Value],
    ) -> Value {
        binding(h, vm, &Method::new(owner, name, desc), recv, args)
            .unwrap()
            .unwrap_or_else(|| panic!("unbound call {owner}.{name}{desc}"))
    }

    fn json_ops(vm: &mut Vm, compressed: bool) -> Value {
        get_field(vm, JSON_OPS, if compressed { "COMPRESSED" } else { "INSTANCE" }, "Lcom/mojang/serialization/JsonOps;")
    }

    fn primitive(vm: &mut Vm, name: &str) -> Value {
        get_field(vm, CODEC, name, "Lcom/mojang/serialization/codecs/PrimitiveCodec;")
    }

    fn success_value(h: &mut Host, vm: &mut Vm, result: Value) -> Value {
        assert!(vm.obj(result).unwrap().get("#error").is_none(), "unexpected error: {:?}", vm.obj(result).unwrap().get("#error"));
        vm.obj(result).unwrap().get("#value").expect("success value")
    }

    fn error_text_of(h: &mut Host, vm: &mut Vm, result: Value) -> String {
        let error = vm.obj(result).unwrap().get("#error").expect("expected error");
        error_text(h, vm, error).unwrap()
    }

    fn parse(
        h: &mut Host,
        vm: &mut Vm,
        codec: Value,
        ops: Value,
        input: Value,
    ) -> Value {
        invoke(
            h,
            vm,
            CODEC,
            "parse",
            "(Lcom/mojang/serialization/DynamicOps;Ljava/lang/Object;)Lcom/mojang/serialization/DataResult;",
            codec,
            &[ops, input],
        )
    }

    fn encode_start(
        h: &mut Host,
        vm: &mut Vm,
        codec: Value,
        ops: Value,
        value: Value,
    ) -> Value {
        invoke(
            h,
            vm,
            CODEC,
            "encodeStart",
            "(Lcom/mojang/serialization/DynamicOps;Ljava/lang/Object;)Lcom/mojang/serialization/DataResult;",
            codec,
            &[ops, value],
        )
    }

    fn field_of(vm: &mut Vm, parent: Value, name: &str) -> Value {
        let name = vm.string(name).unwrap();
        map_codec_new_parent(vm, "fieldOf", parent, vec![name]).unwrap()
    }

    #[test]
    fn primitive_codecs_decode_and_encode_json() {
        let (mut h, mut vm) = setup();
        let ops = json_ops(&mut vm, false);
        let int_codec = primitive(&mut vm, "INT");
        let input = json_vm(&mut vm, &Json::Number(42.into())).unwrap();
        let result = parse(&mut h, &mut vm, int_codec, ops, input);
        let value = success_value(&mut h, &mut vm, result);
        assert_eq!(vm.kind(value).unwrap(), "java/lang/Integer");
        assert_eq!(value_num(&vm, value).unwrap().unwrap().as_i64(), Some(42));

        let bad = json_vm(&mut vm, &Json::String("nope".into())).unwrap();
        let result = parse(&mut h, &mut vm, int_codec, ops, bad);
        assert!(error_text_of(&mut h, &mut vm, result).contains("Expected int"));

        let encoded = encode_start(&mut h, &mut vm, int_codec, ops, value);
        let value = success_value(&mut h, &mut vm, encoded);
        assert_eq!(json_value(&mut vm, value).unwrap(), Json::Number(42.into()));

        let string_codec = primitive(&mut vm, "STRING");
        let text = vm.string("hello").unwrap();
        let encoded = encode_start(&mut h, &mut vm, string_codec, ops, text);
        let value = success_value(&mut h, &mut vm, encoded);
        assert_eq!(json_value(&mut vm, value).unwrap(), Json::String("hello".into()));

        let bool_codec = primitive(&mut vm, "BOOL");
        let input = json_vm(&mut vm, &Json::Bool(true)).unwrap();
        let result = parse(&mut h, &mut vm, bool_codec, ops, input);
        let value = success_value(&mut h, &mut vm, result);
        assert_eq!(value_bool(&vm, value).unwrap(), Some(true));
    }

    #[test]
    fn primitive_codecs_decode_and_encode_nbt() {
        let (mut h, mut vm) = setup();
        let ops = get_field(&mut vm, NBT_OPS, "INSTANCE", "Lnet/minecraft/nbt/NbtOps;");
        let int_codec = primitive(&mut vm, "INT");
        let tag = tag::make(&mut vm, 3, I(7)).unwrap();
        let result = parse(&mut h, &mut vm, int_codec, ops, tag);
        let value = success_value(&mut h, &mut vm, result);
        assert_eq!(value_num(&vm, value).unwrap().unwrap().as_i64(), Some(7));
        let encoded = encode_start(&mut h, &mut vm, int_codec, ops, value);
        let value = success_value(&mut h, &mut vm, encoded);
        assert_eq!(tag::kind(&vm, value).unwrap(), 3);
        assert_eq!(tag::raw(&vm, value).unwrap().int().unwrap(), 7);

        let string_codec = primitive(&mut vm, "STRING");
        let text = vm.string("hello").unwrap();
        let encoded = encode_start(&mut h, &mut vm, string_codec, ops, text);
        let value = success_value(&mut h, &mut vm, encoded);
        assert_eq!(tag::kind(&vm, value).unwrap(), 8);
        assert_eq!(vm.text(tag::raw(&vm, value).unwrap()).unwrap(), "hello");
    }

    #[test]
    fn map_codec_field_and_record_round_trip() {
        let (mut h, mut vm) = setup();
        let ops = json_ops(&mut vm, false);
        let int_codec = primitive(&mut vm, "INT");
        let string_codec = primitive(&mut vm, "STRING");
        let name_field = field_of(&mut vm, string_codec, "name");
        let age_field = field_of(&mut vm, int_codec, "age");
        let pair_codec = map_codec_new(&mut vm, "mapPair", vec![name_field, age_field]).unwrap();
        let codec = codec_new_parent(&mut vm, CODEC, "codec", pair_codec, Vec::new()).unwrap();

        let input = json_vm(&mut vm, &serde_json::json!({"name": "Steve", "age": 30})).unwrap();
        let result = parse(&mut h, &mut vm, codec, ops, input);
        let value = success_value(&mut h, &mut vm, result);
        assert_eq!(vm.kind(value).unwrap(), PAIR);
        let name = vm.obj(value).unwrap().get("#first").unwrap();
        let age = vm.obj(value).unwrap().get("#second").unwrap();
        assert_eq!(vm.text(name).unwrap(), "Steve");
        assert_eq!(value_num(&vm, age).unwrap().unwrap().as_i64(), Some(30));

        let encoded = encode_start(&mut h, &mut vm, codec, ops, value);
        let value = success_value(&mut h, &mut vm, encoded);
        assert_eq!(json_value(&mut vm, value).unwrap(), serde_json::json!({"name": "Steve", "age": 30}));

        let missing = json_vm(&mut vm, &serde_json::json!({"name": "Steve"})).unwrap();
        let result = parse(&mut h, &mut vm, codec, ops, missing);
        assert!(error_text_of(&mut h, &mut vm, result).contains("No key age"));
    }

    #[test]
    fn optional_field_and_list_bounds() {
        let (mut h, mut vm) = setup();
        let ops = json_ops(&mut vm, false);
        let int_codec = primitive(&mut vm, "INT");
        let name = vm.string("count").unwrap();
        let default = I(5);
        let field = map_codec_new_parent(&mut vm, "optionalFieldOf", int_codec, vec![name, default]).unwrap();
        let codec = codec_new_parent(&mut vm, CODEC, "codec", field, Vec::new()).unwrap();
        let missing = json_vm(&mut vm, &serde_json::json!({})).unwrap();
        let result = parse(&mut h, &mut vm, codec, ops, missing);
        let value = success_value(&mut h, &mut vm, result);
        assert_eq!(value_num(&vm, value).unwrap().unwrap().as_i64(), Some(5));

        let present = json_vm(&mut vm, &serde_json::json!({"count": 9})).unwrap();
        let result = parse(&mut h, &mut vm, codec, ops, present);
        let value = success_value(&mut h, &mut vm, result);
        assert_eq!(value_num(&vm, value).unwrap().unwrap().as_i64(), Some(9));

        let list_codec = codec_new_parent(&mut vm, CODEC, "listOf", int_codec, vec![I(1), I(2)]).unwrap();
        let good = json_vm(&mut vm, &serde_json::json!([1, 2])).unwrap();
        let result = parse(&mut h, &mut vm, list_codec, ops, good);
        let value = success_value(&mut h, &mut vm, result);
        assert_eq!(vm.obj(value).unwrap().elements.len(), 2);
        let bad = json_vm(&mut vm, &serde_json::json!([1, 2, 3])).unwrap();
        let result = parse(&mut h, &mut vm, list_codec, ops, bad);
        assert!(error_text_of(&mut h, &mut vm, result).contains("outside"));
    }

    #[test]
    fn json_and_nbt_ops_convert() {
        let (mut h, mut vm) = setup();
        let json = json_ops(&mut vm, false);
        let nbt = get_field(&mut vm, NBT_OPS, "INSTANCE", "Lnet/minecraft/nbt/NbtOps;");
        let input = json_vm(&mut vm, &serde_json::json!({"a": [1, true, "x"], "b": {"c": 2}})).unwrap();
        let converted = invoke(
            &mut h,
            &mut vm,
            JSON_OPS,
            "convertTo",
            "(Lcom/mojang/serialization/DynamicOps;Ljava/lang/Object;)Ljava/lang/Object;",
            json,
            &[nbt, input],
        );
        let compound = converted;
        assert_eq!(tag::kind(&vm, compound).unwrap(), 10);
        let back = invoke(
            &mut h,
            &mut vm,
            NBT_OPS,
            "convertTo",
            "(Lcom/mojang/serialization/DynamicOps;Ljava/lang/Object;)Ljava/lang/Object;",
            nbt,
            &[json, compound],
        );
        assert_eq!(json_value(&mut vm, back).unwrap(), serde_json::json!({"a": [1, true, "x"], "b": {"c": 2}}));
    }
}
