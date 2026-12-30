//! Bounded Gson surface: tree model, streaming JsonReader/JsonWriter,
//! reflection, TypeToken and custom TypeAdapter/TypeAdapterFactory support.
use super::*;
use hzr_java_runtime::{java_double_string, java_float_string, Annotation, AnnotationValue, Signature};
use serde_json::Value as Json;
use std::collections::HashMap;

const JSON_ELEMENT: &str = "com/google/gson/JsonElement";
const JSON_OBJECT: &str = "com/google/gson/JsonObject";
const JSON_ARRAY: &str = "com/google/gson/JsonArray";
const JSON_PRIMITIVE: &str = "com/google/gson/JsonPrimitive";
const JSON_NULL: &str = "com/google/gson/JsonNull";
const JSON_PARSER: &str = "com/google/gson/JsonParser";
const JSON_STREAM_PARSER: &str = "com/google/gson/JsonStreamParser";
const JSON_READER: &str = "com/google/gson/stream/JsonReader";
const JSON_WRITER: &str = "com/google/gson/stream/JsonWriter";
const JSON_TOKEN: &str = "com/google/gson/stream/JsonToken";
const GSON: &str = "com/google/gson/Gson";
const GSON_BUILDER: &str = "com/google/gson/GsonBuilder";
const TYPE_TOKEN: &str = "com/google/gson/reflect/TypeToken";
const TYPE_ADAPTER: &str = "com/google/gson/TypeAdapter";
const TYPE_ADAPTER_FACTORY: &str = "com/google/gson/TypeAdapterFactory";
const JSON_SERIALIZER: &str = "com/google/gson/JsonSerializer";
const JSON_DESERIALIZER: &str = "com/google/gson/JsonDeserializer";
const JSON_SERIALIZATION_CONTEXT: &str = "com/google/gson/JsonSerializationContext";
const JSON_DESERIALIZATION_CONTEXT: &str = "com/google/gson/JsonDeserializationContext";
const INSTANCE_CREATOR: &str = "com/google/gson/InstanceCreator";
const FIELD_NAMING_STRATEGY: &str = "com/google/gson/FieldNamingStrategy";
const FIELD_NAMING_POLICY: &str = "com/google/gson/FieldNamingPolicy";
const FIELD_ATTRIBUTES: &str = "com/google/gson/FieldAttributes";
const LONG_SERIALIZATION_POLICY: &str = "com/google/gson/LongSerializationPolicy";
const TO_NUMBER_POLICY: &str = "com/google/gson/ToNumberPolicy";
const STRICTNESS: &str = "com/google/gson/Strictness";
const FORMATTING_STYLE: &str = "com/google/gson/FormattingStyle";
const JSON_SYNTAX_EXCEPTION: &str = "com/google/gson/JsonSyntaxException";
const JSON_IO_EXCEPTION: &str = "com/google/gson/JsonIOException";
const MALFORMED_JSON_EXCEPTION: &str = "com/google/gson/stream/MalformedJsonException";
const SERIALIZED_NAME: &str = "com/google/gson/annotations/SerializedName";
const EXPOSE: &str = "com/google/gson/annotations/Expose";
const SINCE: &str = "com/google/gson/annotations/Since";
const UNTIL: &str = "com/google/gson/annotations/Until";
const JSON_ADAPTER: &str = "com/google/gson/annotations/JsonAdapter";
const PARAMETERIZED_TYPE: &str = "java/lang/reflect/ParameterizedType";
const GENERIC_ARRAY_TYPE: &str = "java/lang/reflect/GenericArrayType";
const WILDCARD_TYPE: &str = "java/lang/reflect/WildcardType";
const TYPE_VARIABLE: &str = "java/lang/reflect/TypeVariable";
const PARAMETERIZED_TYPE_IMPL: &str = "com/google/gson/internal/GsonTypes$ParameterizedTypeImpl";
const GENERIC_ARRAY_TYPE_IMPL: &str = "com/google/gson/internal/GsonTypes$GenericArrayTypeImpl";
const WILDCARD_TYPE_IMPL: &str = "com/google/gson/internal/GsonTypes$WildcardTypeImpl";
const LAZILY_PARSED_NUMBER: &str = "com/google/gson/internal/LazilyParsedNumber";
const REFLECTION_ACCESS_FILTER: &str = "com/google/gson/ReflectionAccessFilter";
const FILTER_RESULT: &str = "com/google/gson/ReflectionAccessFilter$FilterResult";
const VIEW_MAP: &str = "com/google/gson/internal/LinkedTreeMap";
const VIEW_ENTRY_SET: &str = "com/google/gson/internal/LinkedTreeMap$EntrySet";
const VIEW_KEY_SET: &str = "com/google/gson/internal/LinkedTreeMap$KeySet";
const VIEW_VALUES: &str = "com/google/gson/internal/LinkedTreeMap$Values";
const VIEW_ENTRY: &str = "com/google/gson/internal/LinkedTreeMap$Entry";
const VIEW_ITERATOR: &str = "com/google/gson/internal/LinkedTreeMap$EntryIterator";

const JSON_LIMIT: usize = 256 * 1024;
const JSON_DEPTH: usize = 32;
const MAX_TOKENS: usize = 65536;

fn class_name(desc: &str) -> &str {
    desc.strip_prefix('L')
        .and_then(|s| s.strip_suffix(';'))
        .unwrap_or(desc)
}

fn java_string_hash(text: &str) -> i32 {
    let mut hash = 0i32;
    for unit in text.encode_utf16() {
        hash = hash.wrapping_mul(31).wrapping_add(i32::from(unit));
    }
    hash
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
            | "com/google/common/collect/ImmutableList"
            | "com/google/common/collect/ImmutableSet"
    )
}
fn json_depth(value: &Json) -> usize {
    match value {
        Json::Array(items) => 1 + items.iter().map(json_depth).max().unwrap_or(0),
        Json::Object(map) => 1 + map.values().map(json_depth).max().unwrap_or(0),
        _ => 1,
    }
}

fn check_json(value: &Json) -> Result<()> {
    if json_depth(value) > JSON_DEPTH {
        return Err("json depth".into());
    }
    Ok(())
}

pub(super) fn json_vm(vm: &mut Vm, value: &Json) -> Result<Value> {
    check_json(value).map_err(|_| vm.exception(JSON_IO_EXCEPTION))?;
    let class = match value {
        Json::Object(_) => JSON_OBJECT,
        Json::Array(_) => JSON_ARRAY,
        Json::Null => JSON_NULL,
        _ => JSON_PRIMITIVE,
    };
    let text = serde_json::to_string(value).map_err(|_| "json encode")?;
    if text.len() > JSON_LIMIT {
        return Err("json limit".into());
    }
    if matches!(value, Json::Null) {
        vm.intern(class, &text)
    } else {
        let object = vm.named(class, &text)?;
        if matches!(value, Json::Number(_)) && class == JSON_PRIMITIVE {
            vm.set(object, "#lazy_number", I(1))?;
            let number_text = vm.string(&text)?;
            vm.set(object, "#number_text", number_text)?;
        }
        Ok(object)
    }
}

fn json_refs_get(vm: &mut Vm, o: Value) -> Result<Vec<(String, Value)>> {
    let refs = vm.obj(o)?.get("#refs").unwrap_or(Null);
    if refs == Null {
        return Ok(Vec::new());
    }
    let elements = vm.obj(refs)?.elements.clone();
    let mut out = Vec::new();
    for pair in elements.chunks_exact(2) {
        let key = vm.text(pair[0])?.to_owned();
        out.push((key, pair[1]));
    }
    Ok(out)
}

fn json_refs_store(vm: &mut Vm, o: Value, refs: &[(String, Value)]) -> Result<()> {
    let mut elements = Vec::new();
    for (key, child) in refs {
        let key = vm.string(key)?;
        elements.push(key);
        elements.push(*child);
    }
    let refs_obj = vm.alloc("java/util/LinkedHashMap")?;
    vm.obj_mut(refs_obj)?.elements = elements;
    vm.set(o, "#refs", refs_obj)?;
    Ok(())
}

fn json_refs_set(vm: &mut Vm, o: Value, key: &str, child: Value) -> Result<()> {
    let mut refs = json_refs_get(vm, o)?;
    if let Some(pos) = refs.iter().position(|(existing, _)| existing == key) {
        refs[pos].1 = child;
    } else {
        refs.push((key.to_owned(), child));
    }
    json_refs_store(vm, o, &refs)
}

fn json_refs_remove(vm: &mut Vm, o: Value, key: &str) -> Result<()> {
    let mut refs = json_refs_get(vm, o)?;
    let before = refs.len();
    refs.retain(|(existing, _)| existing != key);
    if refs.len() != before {
        json_refs_store(vm, o, &refs)?;
    }
    Ok(())
}

fn json_refs_shift(vm: &mut Vm, o: Value, removed: usize) -> Result<()> {
    let mut refs = json_refs_get(vm, o)?;
    let mut changed = false;
    let mut out = Vec::new();
    for (key, child) in refs.drain(..) {
        if let Ok(index) = key.parse::<usize>() {
            if index == removed {
                changed = true;
                continue;
            }
            if index > removed {
                changed = true;
                out.push(((index - 1).to_string(), child));
                continue;
            }
        }
        out.push((key, child));
    }
    if changed {
        json_refs_store(vm, o, &out)?;
    }
    Ok(())
}

fn json_value_depth(vm: &mut Vm, o: Value, depth: usize) -> Result<Json> {
    if depth > JSON_DEPTH {
        return Err(vm.exception(JSON_IO_EXCEPTION));
    }
    if o == Null {
        return Ok(Json::Null);
    }
    let class = vm.kind(o)?.to_owned();
    if !class.starts_with("com/google/gson/Json") {
        return Err(Error::new(format!("not a json element: {class}")));
    }
    let text = vm.text(o)?.to_owned();
    let mut value = if text.is_empty() {
        match class.as_str() {
            JSON_OBJECT => Json::Object(serde_json::Map::new()),
            JSON_ARRAY => Json::Array(Vec::new()),
            _ => Json::Null,
        }
    } else {
        if text.len() > JSON_LIMIT {
            return Err(vm.exception(JSON_IO_EXCEPTION));
        }
        serde_json::from_str(&text).map_err(|_| Error::new("invalid json"))?
    };
    let refs = json_refs_get(vm, o)?;
    if !refs.is_empty() {
        match &mut value {
            Json::Object(map) => {
                for (key, child) in refs {
                    let child = json_value_depth(vm, child, depth + 1)?;
                    map.insert(key, child);
                }
            }
            Json::Array(items) => {
                for (key, child) in refs {
                    if let Ok(index) = key.parse::<usize>() {
                        if index < items.len() {
                            items[index] = json_value_depth(vm, child, depth + 1)?;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    check_json(&value).map_err(|_| vm.exception(JSON_IO_EXCEPTION))?;
    let encoded = serde_json::to_string(&value).map_err(|_| Error::new("json encode"))?;
    if encoded.len() > JSON_LIMIT {
        return Err(vm.exception(JSON_IO_EXCEPTION));
    }
    Ok(value)
}

pub(super) fn json_value(vm: &mut Vm, o: Value) -> Result<Json> {
    json_value_depth(vm, o, 0)
}

fn json_set(vm: &mut Vm, o: Value, value: &Json) -> Result<()> {
    check_json(value).map_err(|_| vm.exception(JSON_IO_EXCEPTION))?;
    let text = serde_json::to_string(value).map_err(|_| "json encode")?;
    if text.len() > JSON_LIMIT {
        return Err("json limit".into());
    }
    vm.reserve(text.len())?;
    vm.obj_mut(o)?.text = text;
    Ok(())
}

fn json_text(vm: &mut Vm, v: Value) -> Result<Json> {
    if v == Null {
        return Ok(Json::Null);
    }
    let class = vm.kind(v)?;
    if class.starts_with("com/google/gson/Json") {
        return json_value(vm, v);
    }
    match class {
        "java/lang/String" => Ok(Json::String(vm.text(v)?.to_owned())),
        "java/lang/Boolean" => {
            let b = vm
                .obj(v)?
                .get("#value")
                .map(|x| x.boolean())
                .transpose()?
                .unwrap_or(false);
            Ok(Json::Bool(b))
        }
        "java/lang/Integer" | "java/lang/Short" | "java/lang/Byte" => {
            let n = vm
                .obj(v)?
                .get("#value")
                .map(|x| x.int())
                .transpose()?
                .unwrap_or(0);
            Ok(Json::Number(n.into()))
        }
        "java/lang/Long" => {
            let n = vm
                .obj(v)?
                .get("#value")
                .map(|x| x.long())
                .transpose()?
                .unwrap_or(0);
            Ok(Json::Number(n.into()))
        }
        "java/lang/Float" | "java/lang/Double" => {
            let n = match vm.obj(v)?.get("#value") {
                Some(F(x)) => f64::from(x),
                Some(D(x)) => x,
                Some(I(x)) => f64::from(x),
                Some(J(x)) => x as f64,
                _ => 0.0,
            };
            Ok(serde_json::Number::from_f64(n)
                .map(Json::Number)
                .unwrap_or(Json::Null))
        }
        "java/lang/Character" => {
            let c = vm
                .obj(v)?
                .get("#value")
                .map(|x| x.int())
                .transpose()?
                .unwrap_or(0);
            Ok(Json::String(
                char::from_u32(c as u32)
                    .map(|c| c.to_string())
                    .unwrap_or_default(),
            ))
        }
        "java/math/BigDecimal" | "java/math/BigInteger" | LAZILY_PARSED_NUMBER => {
            let text = match vm.obj(v)?.get("#value") {
                Some(inner) if inner != Null => vm.text(inner)?.to_owned(),
                _ => vm.display(v)?,
            };
            Ok(serde_json::from_str::<Json>(&text).unwrap_or(Json::String(text)))
        }
        _ if class.starts_with('[') => {
            let mut out = Vec::new();
            let elements = vm.obj(v)?.elements.clone();
            for item in elements {
                out.push(json_text(vm, item)?);
            }
            Ok(Json::Array(out))
        }
        _ if is_map_class(class) => {
            let mut out = serde_json::Map::new();
            let elements = vm.obj(v)?.elements.clone();
            for pair in elements.chunks_exact(2) {
                let key = vm.display(pair[0])?;
                out.insert(key, json_text(vm, pair[1])?);
            }
            Ok(Json::Object(out))
        }
        _ if is_list_class(class) => {
            let mut out = Vec::new();
            let elements = vm.obj(v)?.elements.clone();
            for item in elements {
                out.push(json_text(vm, item)?);
            }
            Ok(Json::Array(out))
        }
        _ => {
            if let Some(inner) = vm.obj(v)?.get("#value") {
                json_text(vm, inner)
            } else {
                Err("unsupported json value".into())
            }
        }
    }
}

fn json_scalar_from(value: &Json) -> Result<String> {
    Ok(match value {
        Json::String(s) => s.clone(),
        Json::Number(n) => n.to_string(),
        Json::Bool(b) => b.to_string(),
        Json::Null => return Err("json null".into()),
        _ => return Err("not a primitive".into()),
    })
}

fn json_bool(vm: &mut Vm, o: Value) -> Result<bool> {
    if o == Null {
        return Ok(false);
    }
    let class = vm.kind(o)?.to_owned();
    if class == "java/lang/Boolean" {
        return Ok(vm
            .obj(o)?
            .get("#value")
            .map(|v| v.boolean())
            .transpose()?
            .unwrap_or(false));
    }
    if !class.starts_with("com/google/gson/Json") {
        return Ok(vm.display(o)?.eq_ignore_ascii_case("true"));
    }
    match json_value(vm, o)? {
        Json::Bool(b) => Ok(b),
        Json::String(s) => Ok(s.eq_ignore_ascii_case("true")),
        Json::Number(_) => Ok(false),
        _ => Err(vm.exception("java/lang/UnsupportedOperationException")),
    }
}

fn json_number_i64(value: &Json) -> Option<i64> {
    match value {
        Json::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Json::String(s) => s.parse().ok(),
        Json::Bool(b) => Some(*b as i64),
        _ => None,
    }
}

fn json_number_f64(value: &Json) -> Option<f64> {
    match value {
        Json::Number(n) => n.as_f64(),
        Json::String(s) => s.parse().ok(),
        Json::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    }
}

fn json_object_mut(vm: &mut Vm, o: Value) -> Result<serde_json::Map<String, Json>> {
    match json_value(vm, o)? {
        Json::Object(map) => Ok(map),
        _ => Err(vm.exception("java/lang/IllegalStateException")),
    }
}

fn json_array_mut(vm: &mut Vm, o: Value) -> Result<Vec<Json>> {
    match json_value(vm, o)? {
        Json::Array(items) => Ok(items),
        _ => Err(vm.exception("java/lang/IllegalStateException")),
    }
}

fn json_member(vm: &mut Vm, o: Value, key: &str) -> Result<Option<Json>> {
    match json_value(vm, o)? {
        Json::Object(map) => Ok(map.get(key).cloned()),
        _ => Ok(None),
    }
}

fn json_member_value(vm: &mut Vm, o: Value, key: &str) -> Result<Value> {
    if let Some(child) = json_member_ref(vm, o, key)? {
        return Ok(child);
    }
    match json_member(vm, o, key)? {
        Some(value) => json_vm(vm, &value),
        None => Ok(Null),
    }
}

fn json_member_ref(vm: &mut Vm, o: Value, key: &str) -> Result<Option<Value>> {
    let refs = json_refs_get(vm, o)?;
    Ok(refs
        .into_iter()
        .find(|(existing, _)| existing == key)
        .map(|(_, child)| child))
}

fn json_array_ref(vm: &mut Vm, o: Value, index: usize) -> Result<Option<Value>> {
    let key = index.to_string();
    let refs = json_refs_get(vm, o)?;
    Ok(refs
        .into_iter()
        .find(|(existing, _)| existing == &key)
        .map(|(_, child)| child))
}

fn view_parent(vm: &Vm, o: Value) -> Result<Value> {
    Ok(vm.obj(o)?.get("#parent").unwrap_or(Null))
}

fn view_keys(vm: &mut Vm, parent: Value) -> Result<Vec<String>> {
    match json_value(vm, parent)? {
        Json::Object(map) => Ok(map.keys().cloned().collect()),
        _ => Err(vm.exception("java/lang/IllegalStateException")),
    }
}

fn view_set(vm: &mut Vm, parent: Value, class: &str) -> Result<Value> {
    let view = vm.alloc(class)?;
    vm.set(view, "#parent", parent)?;
    Ok(view)
}

fn view_entry_object(vm: &mut Vm, parent: Value, key: &str) -> Result<Value> {
    let entry = vm.alloc(VIEW_ENTRY)?;
    let key_value = vm.string(key)?;
    vm.set(entry, "#parent", parent)?;
    vm.set(entry, "#key", key_value)?;
    Ok(entry)
}

fn view_iterator_object(vm: &mut Vm, parent: Value, kind: &str) -> Result<Value> {
    let iterator = vm.alloc(VIEW_ITERATOR)?;
    let kind_value = vm.string(kind)?;
    vm.set(iterator, "#parent", parent)?;
    vm.set(iterator, "#kind", kind_value)?;
    vm.set(iterator, "#index", I(0))?;
    Ok(iterator)
}

fn view_put(vm: &mut Vm, parent: Value, key: &str, value: Value) -> Result<Value> {
    let old_ref = json_member_ref(vm, parent, key)?;
    let json = json_text(vm, value)?;
    let mut map = json_object_mut(vm, parent)?;
    let old = map.insert(key.to_owned(), json);
    json_set(vm, parent, &Json::Object(map))?;
    if is_json_element_value(vm, value) {
        json_refs_set(vm, parent, key, value)?;
    } else {
        json_refs_remove(vm, parent, key)?;
    }
    if let Some(child) = old_ref {
        Ok(child)
    } else {
        match old {
            Some(value) => json_vm(vm, &value),
            None => Ok(Null),
        }
    }
}

fn view_remove_key(vm: &mut Vm, parent: Value, key: &str) -> Result<Option<Value>> {
    let old_ref = json_member_ref(vm, parent, key)?;
    let mut map = json_object_mut(vm, parent)?;
    let old = map.remove(key);
    json_set(vm, parent, &Json::Object(map))?;
    json_refs_remove(vm, parent, key)?;
    if let Some(child) = old_ref {
        Ok(Some(child))
    } else {
        match old {
            Some(value) => Ok(Some(json_vm(vm, &value)?)),
            None => Ok(None),
        }
    }
}

fn view_clear(vm: &mut Vm, parent: Value) -> Result<()> {
    json_set(vm, parent, &Json::Object(serde_json::Map::new()))?;
    json_refs_store(vm, parent, &[])?;
    Ok(())
}

fn view_contains_value(vm: &mut Vm, parent: Value, needle: Value) -> Result<bool> {
    let needle = json_text(vm, needle)?;
    for key in view_keys(vm, parent)? {
        let value = json_member_value(vm, parent, &key)?;
        let value = json_text(vm, value)?;
        if json_equals(&value, &needle) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn view_entry_parts(vm: &mut Vm, entry: Value) -> Result<Option<(String, Value)>> {
    if entry == Null || !matches!(entry, Ref(_)) {
        return Ok(None);
    }
    let class = vm.kind(entry)?.to_owned();
    if class == VIEW_ENTRY {
        let key = vm.obj(entry)?.get("#key").unwrap_or(Null);
        if key == Null {
            return Ok(None);
        }
        let key = vm.text(key)?.to_owned();
        let parent = view_parent(vm, entry)?;
        let value = json_member_value(vm, parent, &key)?;
        return Ok(Some((key, value)));
    }
    if class == "java/util/Map$Entry" {
        let elements = vm.obj(entry)?.elements.clone();
        if elements.len() < 2 {
            return Ok(None);
        }
        let key = vm.display(elements[0])?;
        return Ok(Some((key, elements[1])));
    }
    Ok(None)
}

fn view_entry_equals(vm: &mut Vm, entry: Value, other: Value) -> Result<bool> {
    let Some((left_key, left_value)) = view_entry_parts(vm, entry)? else {
        return Ok(false);
    };
    let Some((right_key, right_value)) = view_entry_parts(vm, other)? else {
        return Ok(false);
    };
    if left_key != right_key {
        return Ok(false);
    }
    let left = json_text(vm, left_value)?;
    let right = json_text(vm, right_value)?;
    Ok(json_equals(&left, &right))
}

fn view_entry_hash(vm: &mut Vm, entry: Value) -> Result<i32> {
    let Some((key, value)) = view_entry_parts(vm, entry)? else {
        return Ok(0);
    };
    let value = json_text(vm, value)?;
    Ok(java_string_hash(&key) ^ json_hash(&value))
}

fn view_map_to_string(vm: &mut Vm, parent: Value) -> Result<String> {
    let mut parts = Vec::new();
    for key in view_keys(vm, parent)? {
        let value = json_member_value(vm, parent, &key)?;
        parts.push(format!("{key}={}", vm.display(value)?));
    }
    Ok(format!("{{{}}}", parts.join(", ")))
}

fn view_set_to_string(vm: &mut Vm, parent: Value, class: &str) -> Result<String> {
    let mut parts = Vec::new();
    for key in view_keys(vm, parent)? {
        match class {
            VIEW_ENTRY_SET => {
                let value = json_member_value(vm, parent, &key)?;
                parts.push(format!("{key}={}", vm.display(value)?));
            }
            VIEW_KEY_SET => parts.push(key),
            VIEW_VALUES => {
                let value = json_member_value(vm, parent, &key)?;
                parts.push(vm.display(value)?);
            }
            _ => {}
        }
    }
    Ok(format!("[{}]", parts.join(", ")))
}

fn view_for_each(
    h: &mut Host,
    vm: &mut Vm,
    parent: Value,
    class: &str,
    consumer: Value,
) -> Result<()> {
    for key in view_keys(vm, parent)? {
        if json_member(vm, parent, &key)?.is_none() {
            continue;
        }
        match class {
            VIEW_MAP => {
                let key_value = vm.string(&key)?;
                let value = json_member_value(vm, parent, &key)?;
                vm.apply(h, consumer, &[key_value, value])?;
            }
            VIEW_ENTRY_SET => {
                let entry = view_entry_object(vm, parent, &key)?;
                vm.apply(h, consumer, &[entry])?;
            }
            VIEW_KEY_SET => {
                let key_value = vm.string(&key)?;
                vm.apply(h, consumer, &[key_value])?;
            }
            VIEW_VALUES => {
                let value = json_member_value(vm, parent, &key)?;
                vm.apply(h, consumer, &[value])?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn gson_view_binding(
    h: &mut Host,
    vm: &mut Vm,
    m: &Method,
    o: Value,
    a: &[Value],
) -> Result<Option<Value>> {
    if o == Null || !matches!(o, Ref(_)) {
        return Ok(None);
    }
    let class = vm.kind(o)?.to_owned();
    if !class.starts_with("com/google/gson/internal/LinkedTreeMap") {
        return Ok(None);
    }
    let n = m.name.as_str();
    let parent = view_parent(vm, o)?;
    let value = match class.as_str() {
        VIEW_MAP => match (n, a) {
            ("size", []) => I(view_keys(vm, parent)?.len() as i32),
            ("isEmpty", []) => I(view_keys(vm, parent)?.is_empty() as i32),
            ("get", [key]) => {
                let key = vm.text(*key)?.to_owned();
                json_member_value(vm, parent, &key)?
            }
            ("put", [key, value]) => {
                let key = vm.text(*key)?.to_owned();
                view_put(vm, parent, &key, *value)?
            }
            ("remove", [key]) => {
                let key = vm.text(*key)?.to_owned();
                view_remove_key(vm, parent, &key)?.unwrap_or(Null)
            }
            ("containsKey", [key]) => {
                let key = vm.text(*key)?.to_owned();
                I(json_member(vm, parent, &key)?.is_some() as i32)
            }
            ("containsValue", [value]) => I(view_contains_value(vm, parent, *value)? as i32),
            ("keySet", []) => view_set(vm, parent, VIEW_KEY_SET)?,
            ("values", []) => view_set(vm, parent, VIEW_VALUES)?,
            ("entrySet", []) => view_set(vm, parent, VIEW_ENTRY_SET)?,
            ("clear", []) => {
                view_clear(vm, parent)?;
                Void
            }
            ("toString", []) => {
                let text = view_map_to_string(vm, parent)?;
                vm.string(&text)?
            }
            ("forEach", [consumer]) => {
                view_for_each(h, vm, parent, VIEW_MAP, *consumer)?;
                Void
            }
            ("putAll", [map]) => {
                let elements = vm.obj(*map)?.elements.clone();
                for pair in elements.chunks_exact(2) {
                    let key = vm.display(pair[0])?;
                    view_put(vm, parent, &key, pair[1])?;
                }
                Void
            }
            _ => return Ok(None),
        },
        VIEW_ENTRY_SET | VIEW_KEY_SET | VIEW_VALUES => match (n, a) {
            ("size", []) => I(view_keys(vm, parent)?.len() as i32),
            ("isEmpty", []) => I(view_keys(vm, parent)?.is_empty() as i32),
            ("iterator", []) => {
                let kind = match class.as_str() {
                    VIEW_ENTRY_SET => "entries",
                    VIEW_KEY_SET => "keys",
                    _ => "values",
                };
                view_iterator_object(vm, parent, kind)?
            }
            ("contains", [item]) => {
                let found = match class.as_str() {
                    VIEW_ENTRY_SET => {
                        if let Some((key, value)) = view_entry_parts(vm, *item)? {
                            match json_member(vm, parent, &key)? {
                                Some(current) => {
                                    let left = json_text(vm, value)?;
                                    json_equals(&current, &left)
                                }
                                None => false,
                            }
                        } else {
                            false
                        }
                    }
                    VIEW_KEY_SET => {
                        let key = vm.text(*item)?.to_owned();
                        json_member(vm, parent, &key)?.is_some()
                    }
                    _ => view_contains_value(vm, parent, *item)?,
                };
                I(found as i32)
            }
            ("remove", [item]) => {
                let removed = match class.as_str() {
                    VIEW_ENTRY_SET => {
                        if let Some((key, value)) = view_entry_parts(vm, *item)? {
                            let matches = match json_member(vm, parent, &key)? {
                                Some(current) => {
                                    let left = json_text(vm, value)?;
                                    json_equals(&current, &left)
                                }
                                None => false,
                            };
                            if matches {
                                view_remove_key(vm, parent, &key)?.is_some()
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    }
                    VIEW_KEY_SET => {
                        let key = vm.text(*item)?.to_owned();
                        view_remove_key(vm, parent, &key)?.is_some()
                    }
                    _ => {
                        let needle = json_text(vm, *item)?;
                        let mut removed = false;
                        for key in view_keys(vm, parent)? {
                            let value = json_member_value(vm, parent, &key)?;
                            let value = json_text(vm, value)?;
                            if json_equals(&value, &needle) {
                                view_remove_key(vm, parent, &key)?;
                                removed = true;
                                break;
                            }
                        }
                        removed
                    }
                };
                I(removed as i32)
            }
            ("clear", []) => {
                view_clear(vm, parent)?;
                Void
            }
            ("toString", []) => {
                let text = view_set_to_string(vm, parent, &class)?;
                vm.string(&text)?
            }
            ("forEach", [consumer]) => {
                view_for_each(h, vm, parent, &class, *consumer)?;
                Void
            }
            _ => return Ok(None),
        },
        VIEW_ENTRY => match (n, a) {
            ("getKey", []) => vm.obj(o)?.get("#key").unwrap_or(Null),
            ("getValue", []) => {
                let key = vm.obj(o)?.get("#key").unwrap_or(Null);
                if key == Null {
                    Null
                } else {
                    let key = vm.text(key)?.to_owned();
                    json_member_value(vm, parent, &key)?
                }
            }
            ("setValue", [value]) => {
                let key = vm.obj(o)?.get("#key").unwrap_or(Null);
                if key == Null {
                    return Err(vm.exception("java/lang/IllegalStateException"));
                }
                let key = vm.text(key)?.to_owned();
                view_put(vm, parent, &key, *value)?
            }
            ("toString", []) => {
                let key = vm.obj(o)?.get("#key").unwrap_or(Null);
                let key = if key == Null { String::new() } else { vm.text(key)?.to_owned() };
                let value = json_member_value(vm, parent, &key)?;
                let text = format!("{key}={}", vm.display(value)?);
                vm.string(&text)?
            }
            ("equals", [other]) => I(view_entry_equals(vm, o, *other)? as i32),
            ("hashCode", []) => I(view_entry_hash(vm, o)?),
            _ => return Ok(None),
        },
        VIEW_ITERATOR => match (n, a) {
            ("hasNext", []) => {
                let index = vm.obj(o)?.get("#index").unwrap_or(I(0)).int()?.max(0) as usize;
                I((index < view_keys(vm, parent)?.len()) as i32)
            }
            ("next", []) => {
                let index = vm.obj(o)?.get("#index").unwrap_or(I(0)).int()?.max(0) as usize;
                let keys = view_keys(vm, parent)?;
                if index >= keys.len() {
                    return Err(vm.exception("java/util/NoSuchElementException"));
                }
                let key = keys[index].clone();
                vm.set(o, "#index", I((index + 1) as i32))?;
                let kind = vm.obj(o)?.get("#kind").unwrap_or(Null);
                let kind = if kind == Null { "entries".to_owned() } else { vm.text(kind)?.to_owned() };
                match kind.as_str() {
                    "keys" => vm.string(&key)?,
                    "values" => json_member_value(vm, parent, &key)?,
                    _ => view_entry_object(vm, parent, &key)?,
                }
            }
            ("remove", []) => {
                let index = vm.obj(o)?.get("#index").unwrap_or(I(0)).int()?.max(0) as usize;
                if index == 0 {
                    return Err(vm.exception("java/lang/IllegalStateException"));
                }
                let keys = view_keys(vm, parent)?;
                let key = keys.get(index - 1).cloned().ok_or_else(|| vm.exception("java/lang/IllegalStateException"))?;
                view_remove_key(vm, parent, &key)?;
                vm.set(o, "#index", I((index - 1) as i32))?;
                Void
            }
            _ => return Ok(None),
        },
        _ => return Ok(None),
    };
    Ok(Some(value))
}

fn json_primitive_number(vm: &mut Vm, value: &Json) -> Result<Value> {
    match value {
        Json::Number(n) => {
            if let Some(i) = n.as_i64() {
                if i32::try_from(i).is_ok() {
                    boxed_value(vm, "java/lang/Integer", I(i as i32))
                } else {
                    boxed_value(vm, "java/lang/Long", J(i))
                }
            } else {
                boxed_value(vm, "java/lang/Double", D(n.as_f64().unwrap_or(0.0)))
            }
        }
        Json::String(s) => {
            let number = vm.named(LAZILY_PARSED_NUMBER, s)?;
            let text = vm.string(s)?;
            vm.set(number, "#value", text)?;
            Ok(number)
        }
        Json::Bool(_) => Err(vm.exception("java/lang/UnsupportedOperationException")),
        _ => Err(vm.exception("java/lang/UnsupportedOperationException")),
    }
}

fn boxed_value(vm: &mut Vm, class: &str, value: Value) -> Result<Value> {
    let o = vm.alloc(class)?;
    vm.set(o, "#value", value)?;
    Ok(o)
}

fn json_big_decimal(vm: &mut Vm, value: &Json) -> Result<Value> {
    let text = match value {
        Json::Number(n) => n.to_string(),
        Json::String(s) => s.clone(),
        _ => return Err(vm.exception("java/lang/UnsupportedOperationException")),
    };
    let object = vm.named("java/math/BigDecimal", &text)?;
    let text_value = vm.string(&text)?;
    vm.set(object, "#value", text_value)?;
    Ok(object)
}

fn json_big_integer(vm: &mut Vm, value: &Json) -> Result<Value> {
    let text = match value {
        Json::Number(n) => n.to_string(),
        Json::String(s) => s.clone(),
        _ => return Err(vm.exception("java/lang/UnsupportedOperationException")),
    };
    let object = vm.named("java/math/BigInteger", &text)?;
    let text_value = vm.string(&text)?;
    vm.set(object, "#value", text_value)?;
    Ok(object)
}

fn json_primitive_char(vm: &mut Vm, value: &Json) -> Result<i32> {
    let text = match value {
        Json::String(s) => s.clone(),
        Json::Number(n) => n.to_string(),
        Json::Bool(b) => b.to_string(),
        _ => return Err(vm.exception("java/lang/UnsupportedOperationException")),
    };
    text.chars()
        .next()
        .map(|c| c as i32)
        .ok_or_else(|| vm.exception("java/lang/StringIndexOutOfBoundsException"))
}

fn json_equals(left: &Json, right: &Json) -> bool {
    match (left, right) {
        (Json::Number(a), Json::Number(b)) => {
            if let (Some(x), Some(y)) = (a.as_i64(), b.as_i64()) {
                x == y
            } else {
                a.as_f64() == b.as_f64()
            }
        }
        (Json::Array(a), Json::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| json_equals(x, y))
        }
        (Json::Object(a), Json::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(k, v)| b.get(k).is_some_and(|other| json_equals(v, other)))
        }
        _ => left == right,
    }
}

fn json_hash(value: &Json) -> i32 {
    match value {
        Json::Null => 0,
        Json::Bool(b) => if *b { 1231 } else { 1237 },
        Json::String(s) => java_string_hash(s),
        Json::Number(n) => {
            if let Some(i) = n.as_i64() {
                if let Ok(v) = i32::try_from(i) {
                    v
                } else {
                    (i ^ (i >> 32)) as i32
                }
            } else {
                let f = n.as_f64().unwrap_or(0.0);
                let bits = f.to_bits();
                (bits ^ (bits >> 32)) as i32
            }
        }
        Json::Array(items) => {
            let mut hash = 1i32;
            for item in items {
                hash = hash.wrapping_mul(31).wrapping_add(json_hash(item));
            }
            hash
        }
        Json::Object(map) => {
            let mut hash = 0i32;
            for (key, value) in map {
                hash = hash.wrapping_add(java_string_hash(key) ^ json_hash(value));
            }
            hash
        }
    }
}

fn json_element_get_as_string(vm: &mut Vm, o: Value) -> Result<Value> {
    let value = json_value(vm, o)?;
    match value {
        Json::String(s) => vm.string(&s),
        Json::Number(n) => vm.string(&n.to_string()),
        Json::Bool(b) => vm.string(if b { "true" } else { "false" }),
        Json::Null => Err(vm.exception("java/lang/UnsupportedOperationException")),
        Json::Array(items) if items.len() == 1 => {
            let element = json_vm(vm, &items[0])?;
            json_element_get_as_string(vm, element)
        }
        Json::Array(_) => Err(vm.exception("java/lang/IllegalStateException")),
        Json::Object(_) => Err(vm.exception("java/lang/UnsupportedOperationException")),
    }
}

fn json_element_primitive(vm: &mut Vm, o: Value) -> Result<Json> {
    let value = json_value(vm, o)?;
    match value {
        Json::Array(ref items) if items.len() == 1 => Ok(items[0].clone()),
        Json::Array(_) | Json::Object(_) => Err(vm.exception("java/lang/UnsupportedOperationException")),
        _ => Ok(value),
    }
}

fn json_element_get_as_int(vm: &mut Vm, o: Value) -> Result<i32> {
    let value = json_element_primitive(vm, o)?;
    match value {
        Json::Number(n) => Ok(n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f as i64))
            .unwrap_or(0) as i32),
        Json::String(s) => s
            .parse::<i32>()
            .map_err(|_| vm.exception("java/lang/NumberFormatException")),
        Json::Bool(_) => Err(vm.exception("java/lang/UnsupportedOperationException")),
        _ => Err(vm.exception("java/lang/UnsupportedOperationException")),
    }
}

fn json_element_get_as_long(vm: &mut Vm, o: Value) -> Result<i64> {
    let value = json_element_primitive(vm, o)?;
    match value {
        Json::Number(n) => Ok(n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f as i64))
            .unwrap_or(0)),
        Json::String(s) => s
            .parse::<i64>()
            .map_err(|_| vm.exception("java/lang/NumberFormatException")),
        Json::Bool(_) => Err(vm.exception("java/lang/UnsupportedOperationException")),
        _ => Err(vm.exception("java/lang/UnsupportedOperationException")),
    }
}

fn json_element_get_as_double(vm: &mut Vm, o: Value) -> Result<f64> {
    let value = json_element_primitive(vm, o)?;
    match value {
        Json::Number(n) => Ok(n.as_f64().unwrap_or(0.0)),
        Json::String(s) => s
            .parse::<f64>()
            .map_err(|_| vm.exception("java/lang/NumberFormatException")),
        Json::Bool(_) => Err(vm.exception("java/lang/UnsupportedOperationException")),
        _ => Err(vm.exception("java/lang/UnsupportedOperationException")),
    }
}

fn json_element_get_as_bool(vm: &mut Vm, o: Value) -> Result<bool> {
    let value = json_element_primitive(vm, o)?;
    match value {
        Json::Bool(b) => Ok(b),
        Json::String(s) => Ok(s.eq_ignore_ascii_case("true")),
        Json::Number(_) => Ok(false),
        _ => Err(vm.exception("java/lang/UnsupportedOperationException")),
    }
}

fn json_element_get_as_number(vm: &mut Vm, o: Value) -> Result<Value> {
    if vm.kind(o).ok() == Some(JSON_PRIMITIVE) {
        return json_primitive_get_as_number(vm, o);
    }
    let value = json_element_primitive(vm, o)?;
    json_primitive_number(vm, &value)
}

fn json_element_get_as_char(vm: &mut Vm, o: Value) -> Result<i32> {
    let value = json_element_primitive(vm, o)?;
    json_primitive_char(vm, &value)
}

fn json_element_get_as_big_decimal(vm: &mut Vm, o: Value) -> Result<Value> {
    let value = json_element_primitive(vm, o)?;
    json_big_decimal(vm, &value)
}

fn json_element_get_as_big_integer(vm: &mut Vm, o: Value) -> Result<Value> {
    let value = json_element_primitive(vm, o)?;
    json_big_integer(vm, &value)
}

fn json_element_get_as_json_object(vm: &mut Vm, o: Value) -> Result<Value> {
    if vm.kind(o)? == JSON_OBJECT {
        Ok(o)
    } else {
        Err(vm.exception("java/lang/IllegalStateException"))
    }
}

fn json_element_get_as_json_array(vm: &mut Vm, o: Value) -> Result<Value> {
    if vm.kind(o)? == JSON_ARRAY {
        Ok(o)
    } else {
        Err(vm.exception("java/lang/IllegalStateException"))
    }
}

fn json_element_get_as_json_primitive(vm: &mut Vm, o: Value) -> Result<Value> {
    if vm.kind(o)? == JSON_PRIMITIVE {
        Ok(o)
    } else {
        Err(vm.exception("java/lang/IllegalStateException"))
    }
}

fn json_element_get_as_json_null(vm: &mut Vm, o: Value) -> Result<Value> {
    if vm.kind(o)? == JSON_NULL {
        Ok(o)
    } else {
        Err(vm.exception("java/lang/IllegalStateException"))
    }
}

fn json_primitive_is_boolean(value: &Json) -> bool {
    matches!(value, Json::Bool(_))
}

fn json_primitive_is_number(value: &Json) -> bool {
    matches!(value, Json::Number(_))
}

fn json_primitive_is_string(value: &Json) -> bool {
    matches!(value, Json::String(_))
}

fn json_primitive_get_as_boolean(vm: &mut Vm, o: Value) -> Result<bool> {
    let value = json_value(vm, o)?;
    match value {
        Json::Bool(b) => Ok(b),
        Json::String(s) => Ok(s.eq_ignore_ascii_case("true")),
        Json::Number(_) => Ok(false),
        _ => Err(vm.exception("java/lang/UnsupportedOperationException")),
    }
}

fn json_primitive_get_as_number(vm: &mut Vm, o: Value) -> Result<Value> {
    let value = json_value(vm, o)?;
    if let Json::Number(n) = &value {
        let text = n.to_string();
        if vm.obj(o)?.get("#lazy_number").is_some() {
            let number = vm.named(LAZILY_PARSED_NUMBER, &text)?;
            let string = vm.string(&text)?;
            vm.set(number, "#value", string)?;
            return Ok(number);
        }
        if let Some(class) = vm.obj(o)?.get("#number_class") {
            if class != Null {
                let class = vm.text(class)?.to_owned();
                return match class.as_str() {
                    "java/lang/Integer" => boxed_value(vm, &class, I(n.as_i64().unwrap_or(0) as i32)),
                    "java/lang/Long" => boxed_value(vm, &class, J(n.as_i64().unwrap_or(0))),
                    "java/lang/Short" => boxed_value(vm, &class, I(n.as_i64().unwrap_or(0) as i32)),
                    "java/lang/Byte" => boxed_value(vm, &class, I(n.as_i64().unwrap_or(0) as i32)),
                    "java/lang/Float" => boxed_value(vm, &class, F(n.as_f64().unwrap_or(0.0) as f32)),
                    "java/lang/Double" => boxed_value(vm, &class, D(n.as_f64().unwrap_or(0.0))),
                    "java/math/BigDecimal" => json_big_decimal(vm, &value),
                    "java/math/BigInteger" => json_big_integer(vm, &value),
                    _ => json_primitive_number(vm, &value),
                };
            }
        }
    }
    json_primitive_number(vm, &value)
}

fn json_primitive_get_as_string(vm: &mut Vm, o: Value) -> Result<Value> {
    let value = json_value(vm, o)?;
    match value {
        Json::String(s) => vm.string(&s),
        Json::Number(n) => vm.string(&n.to_string()),
        Json::Bool(b) => vm.string(if b { "true" } else { "false" }),
        _ => Err(vm.exception("java/lang/UnsupportedOperationException")),
    }
}

fn json_primitive_get_as_char(vm: &mut Vm, o: Value) -> Result<i32> {
    let value = json_value(vm, o)?;
    json_primitive_char(vm, &value)
}

fn json_primitive_get_as_big_decimal(vm: &mut Vm, o: Value) -> Result<Value> {
    let value = json_value(vm, o)?;
    json_big_decimal(vm, &value)
}

fn json_primitive_get_as_big_integer(vm: &mut Vm, o: Value) -> Result<Value> {
    let value = json_value(vm, o)?;
    json_big_integer(vm, &value)
}

fn json_primitive_equals(left: &Json, right: &Json) -> bool {
    match (left, right) {
        (Json::Number(a), Json::Number(b)) => {
            if let (Some(x), Some(y)) = (a.as_i64(), b.as_i64()) {
                x == y
            } else {
                a.as_f64() == b.as_f64()
            }
        }
        (Json::String(a), Json::String(b)) => a == b,
        (Json::Bool(a), Json::Bool(b)) => a == b,
        _ => false,
    }
}

fn long_hash(value: i64) -> i32 {
    let bits = value as u64;
    (bits ^ (bits >> 32)) as i32
}

fn double_hash(value: f64) -> i32 {
    let bits = if value.is_nan() {
        0x7ff8_0000_0000_0000u64
    } else {
        value.to_bits()
    };
    (bits ^ (bits >> 32)) as i32
}

fn parse_big_integer_low64(text: &str) -> i64 {
    let text = text.trim();
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let mut value = 0u64;
    for byte in digits.bytes() {
        if !byte.is_ascii_digit() {
            return 0;
        }
        value = value.wrapping_mul(10).wrapping_add(u64::from(byte - b'0'));
    }
    if negative {
        (0u64.wrapping_sub(value)) as i64
    } else {
        value as i64
    }
}

fn json_primitive_hash(vm: &mut Vm, o: Value) -> Result<i32> {
    let obj = vm.obj(o)?;
    if let Some(class_value) = obj.get("#number_class") {
        let class = vm.text(class_value)?.to_owned();
        let text = obj
            .get("#number_text")
            .and_then(|value| vm.text(value).ok())
            .unwrap_or("")
            .to_owned();
        match class.as_str() {
            "java/lang/Integer"
            | "java/lang/Long"
            | "java/lang/Short"
            | "java/lang/Byte"
            | "java/math/BigInteger" => {
                let value = text
                    .parse::<i64>()
                    .unwrap_or_else(|_| parse_big_integer_low64(&text));
                return Ok(long_hash(value));
            }
            "java/lang/Float" | "java/lang/Double" => {
                let value = if let Some(bits) = obj.get("#number_bits").and_then(|v| v.long().ok()) {
                    f64::from_bits(bits as u64)
                } else {
                    text.parse::<f64>().unwrap_or(0.0)
                };
                return Ok(double_hash(value));
            }
            "java/math/BigDecimal" | LAZILY_PARSED_NUMBER => {
                let value = text.parse::<f64>().unwrap_or(0.0);
                return Ok(double_hash(value));
            }
            _ => {}
        }
    }
    if obj.get("#lazy_number").map_or(0, |value| value.int().unwrap_or(0)) != 0 {
        if let Json::Number(number) = json_value(vm, o)? {
            return Ok(double_hash(number.as_f64().unwrap_or(0.0)));
        }
    }
    let value = json_value(vm, o)?;
    Ok(match value {
        Json::Bool(b) => if b { 1231 } else { 1237 },
        Json::String(s) => java_string_hash(&s),
        Json::Number(n) => {
            if let Some(i) = n.as_i64() {
                long_hash(i)
            } else {
                double_hash(n.as_f64().unwrap_or(0.0))
            }
        }
        _ => 31,
    })
}

fn json_parse_text(vm: &mut Vm, text: &str) -> Result<Value> {
    if text.len() > JSON_LIMIT {
        return Err(vm.exception(JSON_SYNTAX_EXCEPTION));
    }
    let tokens = tokenize_json(text, true).map_err(|_| vm.exception(JSON_SYNTAX_EXCEPTION))?;
    if tokens.is_empty() {
        return json_vm(vm, &Json::Null);
    }
    let mut at = 0usize;
    let value = parse_token_value(vm, &tokens, &mut at)?;
    if at != tokens.len() {
        return Err(vm.exception(JSON_SYNTAX_EXCEPTION));
    }
    json_vm(vm, &value)
}

fn json_parse_reader_value(vm: &mut Vm, reader: Value) -> Result<Value> {
    ensure_reader_tokens(vm, reader)?;
    let tokens = reader_tokens(vm, reader)?;
    let index = vm.obj(reader)?.get("#index").unwrap_or(I(0)).int()?.max(0) as usize;
    if index >= tokens.len() {
        return json_vm(vm, &Json::Null);
    }
    let mut at = index;
    let value = parse_token_value(vm, &tokens, &mut at)?;
    vm.set(reader, "#index", I(at as i32))?;
    vm.set(reader, "#offset", I(token_offset(&tokens, at) as i32))?;
    json_vm(vm, &value)
}

fn parse_token_value(vm: &mut Vm, tokens: &[Token], at: &mut usize) -> Result<Json> {
    let Some(token) = tokens.get(*at) else {
        return Err(vm.exception(JSON_SYNTAX_EXCEPTION));
    };
    *at += 1;
    Ok(match token.kind {
        TOKEN_BEGIN_OBJECT => {
            let mut map = serde_json::Map::new();
            loop {
                let Some(next) = tokens.get(*at) else {
                    return Err(vm.exception(JSON_SYNTAX_EXCEPTION));
                };
                if next.kind == TOKEN_END_OBJECT {
                    *at += 1;
                    break;
                }
                if next.kind != TOKEN_NAME {
                    return Err(vm.exception(JSON_SYNTAX_EXCEPTION));
                }
                let key = next.text.clone();
                *at += 1;
                let value = parse_token_value(vm, tokens, at)?;
                map.insert(key, value);
            }
            Json::Object(map)
        }
        TOKEN_BEGIN_ARRAY => {
            let mut items = Vec::new();
            loop {
                let Some(next) = tokens.get(*at) else {
                    return Err(vm.exception(JSON_SYNTAX_EXCEPTION));
                };
                if next.kind == TOKEN_END_ARRAY {
                    *at += 1;
                    break;
                }
                items.push(parse_token_value(vm, tokens, at)?);
            }
            Json::Array(items)
        }
        TOKEN_STRING => Json::String(token.text.clone()),
        TOKEN_NUMBER => serde_json::from_str::<Json>(&token.text)
            .unwrap_or_else(|_| Json::String(token.text.clone())),
        TOKEN_BOOLEAN => Json::Bool(token.text == "true"),
        TOKEN_NULL => Json::Null,
        _ => return Err(vm.exception(JSON_SYNTAX_EXCEPTION)),
    })
}

// ---------------------------------------------------------------------------
// Bounded JSON tokenizer used by JsonReader and JsonParser.
// ---------------------------------------------------------------------------

const TOKEN_BEGIN_OBJECT: u8 = 0;
const TOKEN_END_OBJECT: u8 = 1;
const TOKEN_BEGIN_ARRAY: u8 = 2;
const TOKEN_END_ARRAY: u8 = 3;
const TOKEN_NAME: u8 = 4;
const TOKEN_STRING: u8 = 5;
const TOKEN_NUMBER: u8 = 6;
const TOKEN_BOOLEAN: u8 = 7;
const TOKEN_NULL: u8 = 8;

#[derive(Clone, Debug)]
struct Token {
    kind: u8,
    text: String,
}

fn token_kind_name(kind: u8) -> &'static str {
    match kind {
        TOKEN_BEGIN_OBJECT => "BEGIN_OBJECT",
        TOKEN_END_OBJECT => "END_OBJECT",
        TOKEN_BEGIN_ARRAY => "BEGIN_ARRAY",
        TOKEN_END_ARRAY => "END_ARRAY",
        TOKEN_NAME => "NAME",
        TOKEN_STRING => "STRING",
        TOKEN_NUMBER => "NUMBER",
        TOKEN_BOOLEAN => "BOOLEAN",
        TOKEN_NULL => "NULL",
        _ => "END_DOCUMENT",
    }
}

fn encode_tokens(tokens: &[Token]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    for token in tokens {
        if token.text.len() > JSON_LIMIT {
            return Err("json limit".into());
        }
        out.push(token.kind);
        out.extend_from_slice(&(token.text.len() as u32).to_be_bytes());
        out.extend_from_slice(token.text.as_bytes());
    }
    Ok(out)
}

fn decode_token_at(bytes: &[u8], offset: usize) -> Option<(u8, String, usize)> {
    let kind = *bytes.get(offset)?;
    let len = u32::from_be_bytes(bytes.get(offset + 1..offset + 5)?.try_into().ok()?) as usize;
    let start = offset + 5;
    let end = start.checked_add(len)?;
    let text = std::str::from_utf8(bytes.get(start..end)?).ok()?.to_owned();
    Some((kind, text, end))
}

fn decode_tokens(bytes: &[u8]) -> Result<Vec<Token>> {
    let mut tokens = Vec::new();
    let mut offset = 0usize;
    while offset < bytes.len() {
        let Some((kind, text, next)) = decode_token_at(bytes, offset) else {
            return Err("invalid token stream".into());
        };
        tokens.push(Token { kind, text });
        offset = next;
        if tokens.len() > MAX_TOKENS {
            return Err("json token limit".into());
        }
    }
    Ok(tokens)
}

fn token_offset(tokens: &[Token], index: usize) -> usize {
    let mut offset = 0usize;
    for token in tokens.iter().take(index) {
        offset += 5 + token.text.len();
    }
    offset
}

fn tokenize_json(input: &str, lenient: bool) -> std::result::Result<Vec<Token>, String> {
    tokenize_json_with_limit(input, lenient, JSON_DEPTH)
}

fn tokenize_json_with_limit_partial(
    input: &str,
    lenient: bool,
    depth_limit: usize,
) -> (Vec<Token>, Option<String>) {
    if input.len() > JSON_LIMIT {
        return (Vec::new(), Some("json limit".into()));
    }
    let mut parser = TokenParser {
        input,
        pos: 0,
        lenient,
        depth: 0,
        depth_limit,
    };
    let mut tokens = Vec::new();
    loop {
        if let Err(error) = parser.skip_ws_comments() {
            return (tokens, Some(error));
        }
        if parser.at_end() {
            break;
        }
        if let Err(error) = parser.parse_value(&mut tokens) {
            return (tokens, Some(error));
        }
        if tokens.len() > MAX_TOKENS {
            return (tokens, Some("json token limit".into()));
        }
        if !lenient {
            if let Err(error) = parser.skip_ws_comments() {
                return (tokens, Some(error));
            }
            if !parser.at_end() {
                return (tokens, Some("Did not consume the entire document".into()));
            }
            break;
        }
    }
    (tokens, None)
}

fn tokenize_json_with_limit(
    input: &str,
    lenient: bool,
    depth_limit: usize,
) -> std::result::Result<Vec<Token>, String> {
    let (tokens, error) = tokenize_json_with_limit_partial(input, lenient, depth_limit);
    match error {
        Some(error) => Err(error),
        None => Ok(tokens),
    }
}

struct TokenParser<'a> {
    input: &'a str,
    pos: usize,
    lenient: bool,
    depth: usize,
    depth_limit: usize,
}

impl<'a> TokenParser<'a> {
    fn at_end(&self) -> bool {
        self.pos >= self.input.len()
    }
    fn peek_char(&self) -> Option<char> {
        self.input[self.pos..].chars().next()
    }
    fn bump_char(&mut self) -> Option<char> {
        let c = self.peek_char()?;
        self.pos += c.len_utf8();
        Some(c)
    }
    fn starts_with(&self, text: &str) -> bool {
        self.input[self.pos..].starts_with(text)
    }
    fn skip_ws_comments(&mut self) -> std::result::Result<(), String> {
        loop {
            while let Some(c) = self.peek_char() {
                if c.is_whitespace() {
                    self.bump_char();
                } else {
                    break;
                }
            }
            if !self.lenient {
                break;
            }
            if self.starts_with("//") {
                while let Some(c) = self.bump_char() {
                    if c == '\n' {
                        break;
                    }
                }
                continue;
            }
            if self.starts_with("/*") {
                self.pos += 2;
                let mut closed = false;
                while let Some(c) = self.bump_char() {
                    if c == '*' && self.peek_char() == Some('/') {
                        self.bump_char();
                        closed = true;
                        break;
                    }
                }
                if !closed {
                    return Err("Unterminated comment".into());
                }
                continue;
            }
            if self.peek_char() == Some('#') {
                while let Some(c) = self.bump_char() {
                    if c == '\n' {
                        break;
                    }
                }
                continue;
            }
            break;
        }
        Ok(())
    }
    fn parse_value(&mut self, out: &mut Vec<Token>) -> std::result::Result<(), String> {
        self.skip_ws_comments()?;
        let Some(c) = self.peek_char() else {
            return Err("End of input".into());
        };
        match c {
            '{' => self.parse_object(out),
            '[' => self.parse_array(out),
            '"' => {
                self.bump_char();
                let text = self.parse_string_body('"')?;
                out.push(Token {
                    kind: TOKEN_STRING,
                    text,
                });
                Ok(())
            }
            '\'' if self.lenient => {
                self.bump_char();
                let text = self.parse_string_body('\'')?;
                out.push(Token {
                    kind: TOKEN_STRING,
                    text,
                });
                Ok(())
            }
            _ => self.parse_literal_or_number(out),
        }
    }
    fn parse_object(&mut self, out: &mut Vec<Token>) -> std::result::Result<(), String> {
        self.bump_char();
        self.depth += 1;
        if self.depth > self.depth_limit {
            return Err("json depth".into());
        }
        out.push(Token {
            kind: TOKEN_BEGIN_OBJECT,
            text: String::new(),
        });
        self.skip_ws_comments()?;
        if self.peek_char() == Some('}') {
            self.bump_char();
            self.depth -= 1;
            out.push(Token {
                kind: TOKEN_END_OBJECT,
                text: String::new(),
            });
            return Ok(());
        }
        loop {
            self.skip_ws_comments()?;
            if self.at_end() {
                return Err("Unterminated object".into());
            }
            let name = match self.peek_char() {
                Some('"') => {
                    self.bump_char();
                    self.parse_string_body('"')?
                }
                Some('\'') if self.lenient => {
                    self.bump_char();
                    self.parse_string_body('\'')?
                }
                _ if self.lenient => self.scan_unquoted(true)?,
                _ => return Err("Expected name".into()),
            };
            out.push(Token {
                kind: TOKEN_NAME,
                text: name,
            });
            self.skip_ws_comments()?;
            match self.peek_char() {
                Some(':') => {
                    self.bump_char();
                }
                Some('=') if self.lenient => {
                    self.bump_char();
                    if self.peek_char() == Some('>') {
                        self.bump_char();
                    }
                }
                _ => return Err("Expected ':'".into()),
            }
            self.parse_value(out)?;
            self.skip_ws_comments()?;
            match self.peek_char() {
                Some(',') => {
                    self.bump_char();
                }
                Some(';') if self.lenient => {
                    self.bump_char();
                }
                Some('}') => {
                    self.bump_char();
                    self.depth -= 1;
                    out.push(Token {
                        kind: TOKEN_END_OBJECT,
                        text: String::new(),
                    });
                    return Ok(());
                }
                _ => return Err("Unterminated object".into()),
            }
        }
    }
    fn parse_array(&mut self, out: &mut Vec<Token>) -> std::result::Result<(), String> {
        self.bump_char();
        self.depth += 1;
        if self.depth > self.depth_limit {
            return Err("json depth".into());
        }
        out.push(Token {
            kind: TOKEN_BEGIN_ARRAY,
            text: String::new(),
        });
        self.skip_ws_comments()?;
        if self.peek_char() == Some(']') {
            self.bump_char();
            self.depth -= 1;
            out.push(Token {
                kind: TOKEN_END_ARRAY,
                text: String::new(),
            });
            return Ok(());
        }
        let mut after_comma = false;
        loop {
            self.skip_ws_comments()?;
            if self.peek_char() == Some(']') {
                if after_comma {
                    out.push(Token {
                        kind: TOKEN_NULL,
                        text: String::new(),
                    });
                }
                self.bump_char();
                self.depth -= 1;
                out.push(Token {
                    kind: TOKEN_END_ARRAY,
                    text: String::new(),
                });
                return Ok(());
            }
            if self.at_end() {
                return Err("Unterminated array".into());
            }
            self.parse_value(out)?;
            self.skip_ws_comments()?;
            match self.peek_char() {
                Some(',') => {
                    self.bump_char();
                    after_comma = true;
                }
                Some(';') if self.lenient => {
                    self.bump_char();
                    after_comma = true;
                }
                Some(']') => {
                    self.bump_char();
                    self.depth -= 1;
                    out.push(Token {
                        kind: TOKEN_END_ARRAY,
                        text: String::new(),
                    });
                    return Ok(());
                }
                _ => return Err("Unterminated array".into()),
            }
        }
    }
    fn parse_string_body(&mut self, quote: char) -> std::result::Result<String, String> {
        let mut out = String::new();
        loop {
            let Some(c) = self.bump_char() else {
                return Err("Unterminated string".into());
            };
            if c == quote {
                return Ok(out);
            }
            if c == '\\' {
                let Some(escaped) = self.bump_char() else {
                    return Err("Unterminated escape sequence".into());
                };
                match escaped {
                    '"' => out.push('"'),
                    '\'' => out.push('\''),
                    '\\' => out.push('\\'),
                    '/' => out.push('/'),
                    'b' => out.push('\u{0008}'),
                    'f' => out.push('\u{000c}'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    'u' => {
                        let mut code = 0u32;
                        for _ in 0..4 {
                            let Some(hex) = self.bump_char() else {
                                return Err("Unterminated escape sequence".into());
                            };
                            let digit = hex.to_digit(16).ok_or_else(|| "Invalid escape sequence".to_string())?;
                            code = (code << 4) | digit;
                        }
                        if (0xD800..=0xDBFF).contains(&code) {
                            if self.starts_with("\\u") {
                                let saved = self.pos;
                                self.pos += 2;
                                let mut low = 0u32;
                                let mut ok = true;
                                for _ in 0..4 {
                                    match self.bump_char().and_then(|c| c.to_digit(16)) {
                                        Some(digit) => low = (low << 4) | digit,
                                        None => {
                                            ok = false;
                                            break;
                                        }
                                    }
                                }
                                if ok && (0xDC00..=0xDFFF).contains(&low) {
                                    let combined = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                                    if let Some(ch) = char::from_u32(combined) {
                                        out.push(ch);
                                        continue;
                                    }
                                }
                                self.pos = saved;
                            }
                            out.push('\u{FFFD}');
                        } else if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                        } else {
                            out.push('\u{FFFD}');
                        }
                    }
                    _ => return Err("Invalid escape sequence".into()),
                }
                continue;
            }
            if (c as u32) < 0x20 && !self.lenient {
                return Err("Unescaped control character".into());
            }
            out.push(c);
            if out.len() > JSON_LIMIT {
                return Err("json limit".into());
            }
        }
    }
    fn scan_unquoted(&mut self, name: bool) -> std::result::Result<String, String> {
        let start = self.pos;
        while let Some(c) = self.peek_char() {
            if c.is_whitespace() {
                break;
            }
            if name {
                if matches!(c, ':' | '=' | ',' | '}' | ']' | ';') {
                    break;
                }
            } else if matches!(c, ',' | ']' | '}' | ';') {
                break;
            }
            self.bump_char();
        }
        if self.pos == start {
            return Err("Expected value".into());
        }
        Ok(self.input[start..self.pos].to_owned())
    }
    fn parse_literal_or_number(&mut self, out: &mut Vec<Token>) -> std::result::Result<(), String> {
        let start = self.pos;
        let Some(c) = self.peek_char() else {
            return Err("Expected value".into());
        };
        if c == '-' || c == '+' || c.is_ascii_digit() || c == '.' {
            let number_start = self.pos;
            if let Some(number) = self.scan_json_number() {
                if self.at_end()
                    || self.peek_char().is_some_and(char::is_whitespace)
                    || self.is_value_delimiter()
                {
                    out.push(Token {
                        kind: TOKEN_NUMBER,
                        text: number,
                    });
                    return Ok(());
                }
            }
            self.pos = number_start;
            if self.lenient {
                let text = self.scan_unquoted(false)?;
                out.push(Token {
                    kind: TOKEN_STRING,
                    text,
                });
                return Ok(());
            }
            return Err("Malformed number".into());
        }
        if c.is_ascii_alphabetic() || c == '_' || c == '$' {
            let text = self.scan_unquoted(false)?;
            let lower = text.to_ascii_lowercase();
            if lower == "true" || lower == "false" {
                out.push(Token {
                    kind: TOKEN_BOOLEAN,
                    text: lower,
                });
                return Ok(());
            }
            if lower == "null" {
                out.push(Token {
                    kind: TOKEN_NULL,
                    text: String::new(),
                });
                return Ok(());
            }
            if self.lenient {
                out.push(Token {
                    kind: TOKEN_STRING,
                    text,
                });
                return Ok(());
            }
            return Err("Expected value".into());
        }
        if self.lenient {
            let text = self.scan_unquoted(false)?;
            out.push(Token {
                kind: TOKEN_STRING,
                text,
            });
            return Ok(());
        }
        self.pos = start;
        Err("Expected value".into())
    }
    fn is_value_delimiter(&self) -> bool {
        matches!(self.peek_char(), Some(',' | ']' | '}' | ';'))
    }
    fn scan_json_number(&mut self) -> Option<String> {
        let start = self.pos;
        if self.peek_char() == Some('-') {
            self.bump_char();
        }
        match self.peek_char() {
            Some('0') => {
                self.bump_char();
                if matches!(self.peek_char(), Some('0'..='9')) {
                    self.pos = start;
                    return None;
                }
            }
            Some('1'..='9') => {
                while matches!(self.peek_char(), Some('0'..='9')) {
                    self.bump_char();
                }
            }
            _ => {
                self.pos = start;
                return None;
            }
        }
        if self.peek_char() == Some('.') {
            self.bump_char();
            if !matches!(self.peek_char(), Some('0'..='9')) {
                self.pos = start;
                return None;
            }
            while matches!(self.peek_char(), Some('0'..='9')) {
                self.bump_char();
            }
        }
        if matches!(self.peek_char(), Some('e' | 'E')) {
            self.bump_char();
            if matches!(self.peek_char(), Some('+' | '-')) {
                self.bump_char();
            }
            if !matches!(self.peek_char(), Some('0'..='9')) {
                self.pos = start;
                return None;
            }
            while matches!(self.peek_char(), Some('0'..='9')) {
                self.bump_char();
            }
        }
        Some(self.input[start..self.pos].to_owned())
    }
}

// ---------------------------------------------------------------------------
// JsonReader / JsonWriter state helpers.
// ---------------------------------------------------------------------------

fn reader_tokens(vm: &Vm, reader: Value) -> Result<Vec<Token>> {
    decode_tokens(&vm.obj(reader)?.bytes)
}

fn ensure_reader_tokens(vm: &mut Vm, reader: Value) -> Result<()> {
    if vm.obj(reader)?.get("#tokenized").map_or(0, |v| v.int().unwrap_or(0)) != 0 {
        return Ok(());
    }
    let input = vm
        .obj(reader)?
        .get("#input")
        .map(|v| vm.text(v).map(str::to_owned))
        .transpose()?
        .unwrap_or_default();
    let lenient = vm.obj(reader)?.get("#lenient").map_or(0, |v| v.int().unwrap_or(0)) != 0;
    let nesting_limit = vm
        .obj(reader)?
        .get("#nestingLimit")
        .map_or(JSON_DEPTH as i32, |v| v.int().unwrap_or(JSON_DEPTH as i32))
        .clamp(1, JSON_DEPTH as i32) as usize;
    let (tokens, error) = tokenize_json_with_limit_partial(&input, lenient, nesting_limit);
    let bytes = encode_tokens(&tokens)?;
    vm.obj_mut(reader)?.bytes = bytes;
    vm.set(reader, "#tokenized", I(1))?;
    if let Some(message) = error {
        let error = vm.string(&message)?;
        vm.set(reader, "#error", error)?;
    } else {
        vm.set(reader, "#error", Null)?;
    }
    Ok(())
}

fn reader_peek_token(vm: &mut Vm, reader: Value) -> Result<Option<Token>> {
    ensure_reader_tokens(vm, reader)?;
    if vm.obj(reader)?.get("#closed").map_or(0, |v| v.int().unwrap_or(0)) != 0 {
        return Err(vm.exception("java/lang/IllegalStateException"));
    }
    let offset = vm.obj(reader)?.get("#offset").unwrap_or(I(0)).int()?.max(0) as usize;
    let next = {
        let bytes = &vm.obj(reader)?.bytes;
        decode_token_at(bytes, offset)
    };
    match next {
        Some((kind, text, _)) => Ok(Some(Token { kind, text })),
        None => {
            if let Some(error) = vm.obj(reader)?.get("#error") {
                if error != Null {
                    let _ = vm.text(error)?;
                    return Err(vm.exception(MALFORMED_JSON_EXCEPTION));
                }
            }
            Ok(None)
        }
    }
}

fn reader_consume_token(vm: &mut Vm, reader: Value) -> Result<Option<Token>> {
    ensure_reader_tokens(vm, reader)?;
    if vm.obj(reader)?.get("#closed").map_or(0, |v| v.int().unwrap_or(0)) != 0 {
        return Err(vm.exception("java/lang/IllegalStateException"));
    }
    let offset = vm.obj(reader)?.get("#offset").unwrap_or(I(0)).int()?.max(0) as usize;
    let index = vm.obj(reader)?.get("#index").unwrap_or(I(0)).int()?.max(0) as usize;
    let next = {
        let bytes = &vm.obj(reader)?.bytes;
        decode_token_at(bytes, offset)
    };
    let Some((kind, text, next_offset)) = next else {
        if let Some(error) = vm.obj(reader)?.get("#error") {
            if error != Null {
                let _ = vm.text(error)?;
                return Err(vm.exception(MALFORMED_JSON_EXCEPTION));
            }
        }
        return Ok(None);
    };
    let before = reader_path_at(vm, reader, index)?;
    vm.set(reader, "#offset", I(next_offset as i32))?;
    vm.set(reader, "#index", I((index + 1) as i32))?;
    let previous = if matches!(
        kind,
        TOKEN_STRING | TOKEN_NUMBER | TOKEN_BOOLEAN | TOKEN_NULL
    ) {
        before
    } else {
        reader_path_at(vm, reader, index + 1)?
    };
    vm.set(reader, "#previousPath", previous)?;
    Ok(Some(Token { kind, text }))
}

fn reader_path_at(vm: &mut Vm, reader: Value, index: usize) -> Result<Value> {
    let tokens = reader_tokens(vm, reader)?;
    let mut path = "$".to_owned();
    let mut stack: Vec<(u8, String, usize, String)> = Vec::new();
    for token in tokens.iter().take(index) {
        match token.kind {
            TOKEN_BEGIN_OBJECT => {
                let base = format!("{path}.");
                stack.push((0, base.clone(), 0, String::new()));
                path = base;
            }
            TOKEN_BEGIN_ARRAY => {
                let base = path.clone();
                stack.push((1, base.clone(), 0, String::new()));
                path = format!("{base}[0]");
            }
            TOKEN_NAME => {
                if let Some((kind, base, _, last_name)) = stack.last_mut() {
                    if *kind == 0 {
                        *last_name = token.text.clone();
                        path = format!("{base}{}", token.text);
                    }
                }
            }
            TOKEN_STRING | TOKEN_NUMBER | TOKEN_BOOLEAN | TOKEN_NULL => {
                if let Some((kind, base, idx, _)) = stack.last_mut() {
                    if *kind == 1 {
                        *idx += 1;
                        path = format!("{base}[{idx}]");
                    }
                }
            }
            TOKEN_END_OBJECT | TOKEN_END_ARRAY => {
                stack.pop();
                path = match stack.last() {
                    Some((0, base, _, last_name)) => format!("{base}{last_name}"),
                    Some((1, base, idx, _)) => format!("{base}[{idx}]"),
                    _ => "$".to_owned(),
                };
            }
            _ => {}
        }
    }
    vm.string(&path)
}
fn reader_token_value(vm: &mut Vm, kind: u8) -> Result<Value> {
    vm.intern(JSON_TOKEN, token_kind_name(kind))
}

fn reader_expect(vm: &mut Vm, reader: Value, expected: u8) -> Result<Token> {
    let Some(token) = reader_peek_token(vm, reader)? else {
        return Err(vm.exception("java/io/EOFException"));
    };
    if token.kind != expected {
        return Err(vm.exception("java/lang/IllegalStateException"));
    }
    reader_consume_token(vm, reader)?;
    Ok(token)
}

fn reader_skip_value(vm: &mut Vm, reader: Value) -> Result<()> {
    let Some(first) = reader_peek_token(vm, reader)? else {
        return Err(vm.exception("java/lang/IllegalStateException"));
    };
    if first.kind == TOKEN_NAME {
        reader_consume_token(vm, reader)?;
    }
    let Some(token) = reader_peek_token(vm, reader)? else {
        return Err(vm.exception("java/lang/IllegalStateException"));
    };
    match token.kind {
        TOKEN_BEGIN_OBJECT | TOKEN_BEGIN_ARRAY => {
            let mut depth = 0usize;
            loop {
                let Some(token) = reader_consume_token(vm, reader)? else {
                    return Err(vm.exception("java/io/EOFException"));
                };
                match token.kind {
                    TOKEN_BEGIN_OBJECT | TOKEN_BEGIN_ARRAY => depth += 1,
                    TOKEN_END_OBJECT | TOKEN_END_ARRAY => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
            }
        }
        TOKEN_END_OBJECT | TOKEN_END_ARRAY => {
            return Err(vm.exception("java/lang/IllegalStateException"));
        }
        _ => {
            reader_consume_token(vm, reader)?;
        }
    }
    Ok(())
}

fn reader_next_string(vm: &mut Vm, reader: Value) -> Result<String> {
    let Some(token) = reader_peek_token(vm, reader)? else {
        return Err(vm.exception("java/io/EOFException"));
    };
    let lenient = vm.obj(reader)?.get("#lenient").map_or(0, |v| v.int().unwrap_or(0)) != 0;
    let text = match token.kind {
        TOKEN_STRING | TOKEN_NUMBER => token.text,
        TOKEN_BOOLEAN if lenient => token.text,
        TOKEN_NULL if lenient => "null".to_owned(),
        _ => return Err(vm.exception("java/lang/IllegalStateException")),
    };
    reader_consume_token(vm, reader)?;
    Ok(text)
}

fn reader_next_boolean(vm: &mut Vm, reader: Value) -> Result<bool> {
    let Some(token) = reader_peek_token(vm, reader)? else {
        return Err(vm.exception("java/io/EOFException"));
    };
    let value = match token.kind {
        TOKEN_BOOLEAN => token.text == "true",
        TOKEN_STRING if token.text.eq_ignore_ascii_case("true") => true,
        TOKEN_STRING if token.text.eq_ignore_ascii_case("false") => false,
        _ => return Err(vm.exception("java/lang/IllegalStateException")),
    };
    reader_consume_token(vm, reader)?;
    Ok(value)
}

fn reader_next_number_text(vm: &mut Vm, reader: Value) -> Result<String> {
    let Some(token) = reader_peek_token(vm, reader)? else {
        return Err(vm.exception("java/io/EOFException"));
    };
    let text = match token.kind {
        TOKEN_NUMBER | TOKEN_STRING => token.text,
        _ => return Err(vm.exception("java/lang/IllegalStateException")),
    };
    reader_consume_token(vm, reader)?;
    Ok(text)
}

fn writer_append_text(vm: &mut Vm, writer: Value, text: &str) -> Result<()> {
    if text.is_empty() {
        return Ok(());
    }
    let current = vm.obj(writer)?.text.len();
    if current + text.len() > JSON_LIMIT {
        return Err(vm.exception(JSON_IO_EXCEPTION));
    }
    vm.reserve(text.len())?;
    vm.obj_mut(writer)?.text.push_str(text);
    Ok(())
}

fn writer_emit(vm: &mut Vm, writer: Value, text: &str) -> Result<()> {
    let target = vm.obj(writer)?.get("#writer").unwrap_or(Null);
    if target == Null {
        return writer_append_text(vm, writer, text);
    }
    let class = vm.kind(target)?.to_owned();
    if matches!(
        class.as_str(),
        "java/io/StringWriter"
            | "java/io/BufferedWriter"
            | "java/io/Writer"
            | "java/lang/StringBuilder"
            | "java/lang/StringBuffer"
    ) {
        let current = vm.obj(target)?.text.len();
        if current + text.len() > JSON_LIMIT {
            return Err(vm.exception(JSON_IO_EXCEPTION));
        }
        vm.reserve(text.len())?;
        vm.obj_mut(target)?.text.push_str(text);
        Ok(())
    } else {
        Err(vm.exception(JSON_IO_EXCEPTION))
    }
}

fn writer_flush_target(vm: &mut Vm, writer: Value) -> Result<()> {
    let target = vm.obj(writer)?.get("#writer").unwrap_or(Null);
    if target == Null {
        return Ok(());
    }
    let class = vm.kind(target)?.to_owned();
    if class == "java/io/BufferedWriter" {
        if let Some(path) = vm.obj(target)?.get("#path") {
            let path = vm.text(path)?.to_owned();
            let text = vm.obj(target)?.text.clone();
            let append = vm.obj(target)?.get("#append").map_or(0, |v| v.int().unwrap_or(0)) != 0;
            if append {
                let mut existing = vm.fs.read(&path).map_err(|_| "file read failed")?.unwrap_or_default();
                existing.extend_from_slice(text.as_bytes());
                vm.fs.write(&path, &existing).map_err(|_| "file write failed")?;
            } else {
                let position = vm.obj(target)?.get("#position").map_or(0, |v| v.long().unwrap_or(0)).max(0) as u64;
                vm.fs
                    .write_range(&path, position, text.as_bytes(), false)
                    .map_err(|_| "file write failed")?;
                let next = position + text.len() as u64;
                vm.set(target, "#position", J(next as i64))?;
            }
            vm.obj_mut(target)?.text.clear();
        }
    }
    Ok(())
}

fn writer_stack(vm: &Vm, writer: Value) -> Result<Vec<Value>> {
    Ok(vm.obj(writer)?.elements.clone())
}

fn writer_push(vm: &mut Vm, writer: Value, kind: i32) -> Result<()> {
    if vm.obj(writer)?.elements.len() >= JSON_DEPTH {
        return Err(vm.exception(JSON_IO_EXCEPTION));
    }
    let context = vm.alloc("java/lang/Object")?;
    vm.set(context, "#kind", I(kind))?;
    vm.set(context, "#first", I(1))?;
    vm.set(context, "#name", Null)?;
    vm.reserve(32)?;
    vm.obj_mut(writer)?.elements.push(context);
    Ok(())
}

fn writer_pop(vm: &mut Vm, writer: Value, expected: i32) -> Result<()> {
    let Some(context) = vm.obj(writer)?.elements.last().copied() else {
        return Err(vm.exception("java/lang/IllegalStateException"));
    };
    let kind = vm.obj(context)?.get("#kind").unwrap_or(I(-1)).int()?;
    if kind != expected {
        return Err(vm.exception("java/lang/IllegalStateException"));
    }
    if vm.obj(context)?.get("#name").unwrap_or(Null) != Null {
        return Err(vm.exception("java/lang/IllegalStateException"));
    }
    vm.obj_mut(writer)?.elements.pop();
    Ok(())
}

fn writer_indent(vm: &Vm, writer: Value) -> Result<String> {
    let indent = vm
        .obj(writer)?
        .get("#indent")
        .map(|v| vm.text(v).map(str::to_owned))
        .transpose()?
        .unwrap_or_default();
    Ok(indent)
}

fn writer_newline(vm: &Vm, writer: Value) -> Result<String> {
    let newline = vm
        .obj(writer)?
        .get("#newline")
        .map(|v| vm.text(v).map(str::to_owned))
        .transpose()?
        .unwrap_or_else(|| "\n".to_owned());
    Ok(newline)
}

fn writer_pretty(vm: &Vm, writer: Value) -> Result<bool> {
    Ok(!writer_indent(vm, writer)?.is_empty())
}

fn writer_before_value(vm: &mut Vm, writer: Value) -> Result<()> {
    if vm.obj(writer)?.get("#closed").map_or(0, |v| v.int().unwrap_or(0)) != 0 {
        return Err(vm.exception("java/lang/IllegalStateException"));
    }
    let stack = writer_stack(vm, writer)?;
    let Some(context) = stack.last().copied() else {
        return Ok(());
    };
    let kind = vm.obj(context)?.get("#kind").unwrap_or(I(-1)).int()?;
    let first = vm.obj(context)?.get("#first").unwrap_or(I(1)).int()? != 0;
    let pending = vm.obj(context)?.get("#name").unwrap_or(Null);
    let pretty = writer_pretty(vm, writer)?;
    let indent = writer_indent(vm, writer)?;
    let newline = writer_newline(vm, writer)?;
    if kind == 0 {
        if pending == Null {
            return Err(vm.exception("java/lang/IllegalStateException"));
        }
        if !first {
            writer_emit(vm, writer, ",")?;
        }
        if pretty {
            writer_emit(vm, writer, &newline)?;
            writer_emit(vm, writer, &indent.repeat(stack.len()))?;
        }
        let name = vm.text(pending)?.to_owned();
        let html_safe = vm.obj(writer)?.get("#htmlSafe").map_or(0, |v| v.int().unwrap_or(0)) != 0;
        let encoded = quote_json(&name, html_safe);
        writer_emit(vm, writer, &encoded)?;
        let space_after = vm.obj(writer)?.get("#spaceAfterSeparators").map_or(0, |v| v.int().unwrap_or(0)) != 0;
        let space = if pretty && space_after { " " } else { "" };
        writer_emit(vm, writer, &format!(":{space}"))?;
        vm.set(context, "#name", Null)?;
        vm.set(context, "#first", I(0))?;
    } else {
        if !first {
            writer_emit(vm, writer, ",")?;
        }
        if pretty {
            writer_emit(vm, writer, &newline)?;
            writer_emit(vm, writer, &indent.repeat(stack.len()))?;
        }
        vm.set(context, "#first", I(0))?;
    }
    Ok(())
}

fn writer_value_string(vm: &mut Vm, writer: Value, text: &str) -> Result<()> {
    writer_before_value(vm, writer)?;
    let html_safe = vm.obj(writer)?.get("#htmlSafe").map_or(0, |v| v.int().unwrap_or(0)) != 0;
    let encoded = quote_json(text, html_safe);
    writer_emit(vm, writer, &encoded)
}

fn writer_value_number(vm: &mut Vm, writer: Value, text: &str) -> Result<()> {
    writer_before_value(vm, writer)?;
    writer_emit(vm, writer, text)
}

fn writer_value_float(vm: &mut Vm, writer: Value, value: f64, single: bool) -> Result<()> {
    if !value.is_finite() {
        let lenient = vm.obj(writer)?.get("#lenient").map_or(0, |v| v.int().unwrap_or(0)) != 0;
        if !lenient {
            return Err(vm.exception("java/lang/IllegalArgumentException"));
        }
        let text = if value.is_nan() {
            "NaN"
        } else if value.is_sign_positive() {
            "Infinity"
        } else {
            "-Infinity"
        };
        return writer_value_number(vm, writer, text);
    }
    let text = if single {
        java_float_string(value as f32)
    } else {
        java_double_string(value)
    };
    writer_value_number(vm, writer, &text)
}

fn writer_null(vm: &mut Vm, writer: Value) -> Result<()> {
    let stack = writer_stack(vm, writer)?;
    if let Some(context) = stack.last().copied() {
        let kind = vm.obj(context)?.get("#kind").unwrap_or(I(-1)).int()?;
        let pending = vm.obj(context)?.get("#name").unwrap_or(Null);
        let serialize_nulls = vm.obj(writer)?.get("#serializeNulls").map_or(1, |v| v.int().unwrap_or(1)) != 0;
        if kind == 0 && pending != Null && !serialize_nulls {
            vm.set(context, "#name", Null)?;
            return Ok(());
        }
    }
    writer_before_value(vm, writer)?;
    writer_emit(vm, writer, "null")
}

fn writer_begin(vm: &mut Vm, writer: Value, kind: i32) -> Result<()> {
    writer_before_value(vm, writer)?;
    writer_emit(vm, writer, if kind == 0 { "{" } else { "[" })?;
    writer_push(vm, writer, kind)
}

fn writer_end(vm: &mut Vm, writer: Value, kind: i32) -> Result<()> {
    if vm.obj(writer)?.get("#closed").map_or(0, |v| v.int().unwrap_or(0)) != 0 {
        return Err(vm.exception("java/lang/IllegalStateException"));
    }
    let stack = writer_stack(vm, writer)?;
    let Some(context) = stack.last().copied() else {
        return Err(vm.exception("java/lang/IllegalStateException"));
    };
    let actual = vm.obj(context)?.get("#kind").unwrap_or(I(-1)).int()?;
    if actual != kind {
        return Err(vm.exception("java/lang/IllegalStateException"));
    }
    if vm.obj(context)?.get("#name").unwrap_or(Null) != Null {
        return Err(vm.exception("java/lang/IllegalStateException"));
    }
    let first = vm.obj(context)?.get("#first").unwrap_or(I(1)).int()? != 0;
    if !first && writer_pretty(vm, writer)? {
        let indent = writer_indent(vm, writer)?;
        let newline = writer_newline(vm, writer)?;
        writer_emit(vm, writer, &newline)?;
        writer_emit(vm, writer, &indent.repeat(stack.len() - 1))?;
    }
    writer_emit(vm, writer, if kind == 0 { "}" } else { "]" })?;
    writer_pop(vm, writer, kind)
}

fn writer_set_name(vm: &mut Vm, writer: Value, name: &str) -> Result<()> {
    if vm.obj(writer)?.get("#closed").map_or(0, |v| v.int().unwrap_or(0)) != 0 {
        return Err(vm.exception("java/lang/IllegalStateException"));
    }
    let stack = writer_stack(vm, writer)?;
    let Some(context) = stack.last().copied() else {
        return Err(vm.exception("java/lang/IllegalStateException"));
    };
    let kind = vm.obj(context)?.get("#kind").unwrap_or(I(-1)).int()?;
    if kind != 0 {
        return Err(vm.exception("java/lang/IllegalStateException"));
    }
    if vm.obj(context)?.get("#name").unwrap_or(Null) != Null {
        return Err(vm.exception("java/lang/IllegalStateException"));
    }
    let value = vm.string(name)?;
    vm.set(context, "#name", value)
}

fn writer_set_indent(vm: &mut Vm, writer: Value, indent: &str) -> Result<()> {
    let value = vm.string(indent)?;
    vm.set(writer, "#indent", value)?;
    let newline = vm.string("\n")?;
    vm.set(writer, "#newline", newline)?;
    vm.set(writer, "#spaceAfterSeparators", I(1))
}

fn writer_style(vm: &mut Vm, writer: Value) -> Result<Value> {
    let indent = vm
        .obj(writer)?
        .get("#indent")
        .map(|v| vm.text(v).map(str::to_owned))
        .transpose()?
        .unwrap_or_default();
    let newline = vm
        .obj(writer)?
        .get("#newline")
        .map(|v| vm.text(v).map(str::to_owned))
        .transpose()?
        .unwrap_or_else(|| "\n".to_owned());
    let space = vm.obj(writer)?.get("#spaceAfterSeparators").map_or(0, |v| v.int().unwrap_or(0)) != 0;
    formatting_style(vm, &indent, &newline, space)
}

fn writer_apply_style(vm: &mut Vm, writer: Value, style: Value) -> Result<()> {
    if style == Null {
        return Err(vm.exception("java/lang/NullPointerException"));
    }
    let indent = vm.obj(style)?.get("#indent").unwrap_or(Null);
    let newline = vm.obj(style)?.get("#newline").unwrap_or(Null);
    let space = vm.obj(style)?.get("#spaceAfterSeparators").unwrap_or(I(0));
    vm.set(writer, "#indent", indent)?;
    vm.set(writer, "#newline", newline)?;
    vm.set(writer, "#spaceAfterSeparators", space)?;
    Ok(())
}

fn formatting_style(vm: &mut Vm, indent: &str, newline: &str, space: bool) -> Result<Value> {
    let key = format!("{indent}\u{0}{newline}\u{0}{space}");
    let style = vm.intern(FORMATTING_STYLE, &key)?;
    if vm.obj(style)?.get("#indent").is_none() {
        let indent = vm.string(indent)?;
        let newline = vm.string(newline)?;
        vm.set(style, "#indent", indent)?;
        vm.set(style, "#newline", newline)?;
        vm.set(style, "#spaceAfterSeparators", I(space as i32))?;
    }
    Ok(style)
}

fn intern_enum(vm: &mut Vm, class: &str, name: &str, ordinal: usize) -> Result<Value> {
    let value = vm.intern(class, name)?;
    if vm.obj(value)?.get("#name").is_none() {
        let text = vm.string(name)?;
        vm.set(value, "#name", text)?;
        vm.set(value, "#ordinal", I(ordinal as i32))?;
    }
    Ok(value)
}

fn enum_ordinal(class: &str, name: &str) -> usize {
    let names: &[&str] = match class {
        STRICTNESS => &["LENIENT", "LEGACY_STRICT", "STRICT"],
        JSON_TOKEN => &[
            "BEGIN_ARRAY",
            "END_ARRAY",
            "BEGIN_OBJECT",
            "END_OBJECT",
            "NAME",
            "STRING",
            "NUMBER",
            "BOOLEAN",
            "NULL",
            "END_DOCUMENT",
        ],
        FIELD_NAMING_POLICY => &[
            "IDENTITY",
            "UPPER_CAMEL_CASE",
            "UPPER_CAMEL_CASE_WITH_SPACES",
            "UPPER_CASE_WITH_UNDERSCORES",
            "LOWER_CASE_WITH_UNDERSCORES",
            "LOWER_CASE_WITH_DASHES",
            "LOWER_CASE_WITH_DOTS",
        ],
        LONG_SERIALIZATION_POLICY => &["DEFAULT", "STRING"],
        TO_NUMBER_POLICY => &["DOUBLE", "LAZILY_PARSED_NUMBER", "LONG_OR_DOUBLE", "BIG_DECIMAL"],
        FILTER_RESULT => &["ALLOW", "INDECISIVE", "BLOCK_INACCESSIBLE", "BLOCK_ALL"],
        _ => &[],
    };
    names.iter().position(|candidate| *candidate == name).unwrap_or(0)
}

fn strictness_value(vm: &mut Vm, name: &str) -> Result<Value> {
    intern_enum(vm, STRICTNESS, name, enum_ordinal(STRICTNESS, name))
}

fn strictness_name(vm: &Vm, value: Value) -> Result<String> {
    if value == Null {
        return Ok("LEGACY_STRICT".into());
    }
    if vm.kind(value)? == STRICTNESS {
        return Ok(vm.text(value)?.to_owned());
    }
    Ok("LEGACY_STRICT".into())
}

fn json_reader_new(vm: &mut Vm, reader: Value) -> Result<Value> {
    let text = reader_content(vm, reader)?;
    let too_large = text.len() > JSON_LIMIT;
    let object = vm.alloc(JSON_READER)?;
    let input = vm.string(if too_large { "" } else { &text })?;
    vm.set(object, "#input", input)?;
    vm.set(object, "#tokenized", I(too_large as i32))?;
    vm.set(object, "#tokens", Null)?;
    vm.set(object, "#index", I(0))?;
    vm.set(object, "#offset", I(0))?;
    vm.set(object, "#lenient", I(0))?;
    let strict = strictness_value(vm, "LEGACY_STRICT")?;
    vm.set(object, "#strictness", strict)?;
    vm.set(object, "#nestingLimit", I(JSON_DEPTH as i32))?;
    vm.set(object, "#closed", I(0))?;
    if too_large {
        let error = vm.string("json limit")?;
        vm.set(object, "#error", error)?;
    } else {
        vm.set(object, "#error", Null)?;
    }
    let path = vm.string("$")?;
    vm.set(object, "#previousPath", path)?;
    Ok(object)
}

fn json_writer_new(vm: &mut Vm, writer: Value) -> Result<Value> {
    let object = vm.alloc(JSON_WRITER)?;
    vm.set(object, "#writer", writer)?;
    let empty = vm.string("")?;
    vm.set(object, "#indent", empty)?;
    let newline = vm.string("\n")?;
    vm.set(object, "#newline", newline)?;
    vm.set(object, "#spaceAfterSeparators", I(0))?;
    vm.set(object, "#serializeNulls", I(1))?;
    vm.set(object, "#htmlSafe", I(0))?;
    vm.set(object, "#lenient", I(0))?;
    let strict = strictness_value(vm, "LEGACY_STRICT")?;
    vm.set(object, "#strictness", strict)?;
    vm.set(object, "#closed", I(0))?;
    Ok(object)
}

fn reader_content(vm: &mut Vm, reader: Value) -> Result<String> {
    if reader == Null {
        return Err(vm.exception("java/lang/NullPointerException"));
    }
    if let Some(content) = vm.obj(reader)?.get("#content") {
        return Ok(vm.text(content)?.to_owned());
    }
    if vm.kind(reader)? == "java/lang/String" {
        return Ok(vm.text(reader)?.to_owned());
    }
    Ok(vm.obj(reader)?.text.clone())
}

// ---------------------------------------------------------------------------
// Binding dispatch for tree and streaming APIs.
// ---------------------------------------------------------------------------

pub(super) fn field(vm: &mut Vm, f: &Method) -> Result<Option<Value>> {
    let v = match (f.owner.as_str(), f.name.as_str()) {
        (JSON_NULL, "INSTANCE") => vm.intern(JSON_NULL, "null")?,
        (STRICTNESS, name) if matches!(name, "LENIENT" | "LEGACY_STRICT" | "STRICT") => {
            intern_enum(vm, STRICTNESS, name, enum_ordinal(STRICTNESS, name))?
        }
        (JSON_TOKEN, name)
            if matches!(
                name,
                "BEGIN_ARRAY"
                    | "END_ARRAY"
                    | "BEGIN_OBJECT"
                    | "END_OBJECT"
                    | "NAME"
                    | "STRING"
                    | "NUMBER"
                    | "BOOLEAN"
                    | "NULL"
                    | "END_DOCUMENT"
            ) =>
        {
            intern_enum(vm, JSON_TOKEN, name, enum_ordinal(JSON_TOKEN, name))?
        }
        (FIELD_NAMING_POLICY, name)
            if matches!(
                name,
                "IDENTITY"
                    | "UPPER_CAMEL_CASE"
                    | "UPPER_CAMEL_CASE_WITH_SPACES"
                    | "UPPER_CASE_WITH_UNDERSCORES"
                    | "LOWER_CASE_WITH_UNDERSCORES"
                    | "LOWER_CASE_WITH_DASHES"
                    | "LOWER_CASE_WITH_DOTS"
            ) =>
        {
            intern_enum(vm, FIELD_NAMING_POLICY, name, enum_ordinal(FIELD_NAMING_POLICY, name))?
        }
        (LONG_SERIALIZATION_POLICY, name) if matches!(name, "DEFAULT" | "STRING") => {
            intern_enum(vm, LONG_SERIALIZATION_POLICY, name, enum_ordinal(LONG_SERIALIZATION_POLICY, name))?
        }
        (TO_NUMBER_POLICY, name)
            if matches!(
                name,
                "DOUBLE" | "LAZILY_PARSED_NUMBER" | "LONG_OR_DOUBLE" | "BIG_DECIMAL"
            ) =>
        {
            intern_enum(vm, TO_NUMBER_POLICY, name, enum_ordinal(TO_NUMBER_POLICY, name))?
        }
        (FORMATTING_STYLE, "COMPACT") => formatting_style(vm, "", "\n", false)?,
        (FORMATTING_STYLE, "PRETTY") => formatting_style(vm, "  ", "\n", true)?,
        (FILTER_RESULT, name)
            if matches!(
                name,
                "ALLOW" | "INDECISIVE" | "BLOCK_INACCESSIBLE" | "BLOCK_ALL"
            ) =>
        {
            intern_enum(vm, FILTER_RESULT, name, enum_ordinal(FILTER_RESULT, name))?
        }
        (REFLECTION_ACCESS_FILTER, name)
            if matches!(
                name,
                "BLOCK_INACCESSIBLE_JAVA"
                    | "BLOCK_ALL_JAVA"
                    | "BLOCK_ALL_ANDROID"
                    | "BLOCK_ALL_PLATFORM"
            ) =>
        {
            let value = vm.intern(REFLECTION_ACCESS_FILTER, name)?;
            if vm.obj(value)?.get("#builtin").is_none() {
                let builtin = vm.string(name)?;
                vm.set(value, "#builtin", builtin)?;
            }
            value
        }
        _ => return Ok(None),
    };
    Ok(Some(v))
}

#[allow(unreachable_patterns)]
pub(super) fn binding(
    h: &mut Host,
    vm: &mut Vm,
    m: &Method,
    o: Value,
    a: &[Value],
) -> Result<Option<Value>> {
    if let Some(v) = gson_view_binding(h, vm, m, o, a)? {
        return Ok(Some(v));
    }
    let c = m.owner.as_str();
    let n = m.name.as_str();
    let v = match (c, n, a) {
        (JSON_OBJECT, "<init>", _) => {
            vm.obj_mut(o)?.text = "{}".into();
            Void
        }
        (JSON_OBJECT, "add", [key, value]) => {
            let key = vm.text(*key)?.to_owned();
            let json = json_text(vm, *value)?;
            let mut map = json_object_mut(vm, o)?;
            map.insert(key.clone(), json);
            json_set(vm, o, &Json::Object(map))?;
            if is_json_element_value(vm, *value) {
                json_refs_set(vm, o, &key, *value)?;
            } else {
                json_refs_remove(vm, o, &key)?;
            }
            if m.desc.ends_with(")V") { Void } else { o }
        }
        (JSON_OBJECT, "addProperty", [key, value]) => {
            let key = vm.text(*key)?.to_owned();
            let json = match value {
                I(v) => Json::Number((*v).into()),
                J(v) => Json::Number((*v).into()),
                F(v) => serde_json::Number::from_f64(f64::from(*v))
                    .map(Json::Number)
                    .unwrap_or(Json::Null),
                D(v) => serde_json::Number::from_f64(*v)
                    .map(Json::Number)
                    .unwrap_or(Json::Null),
                Null => Json::Null,
                Ref(_) if vm.kind(*value)? == "java/lang/Boolean" => {
                    Json::Bool(json_bool(vm, *value)?)
                }
                Ref(_) if vm.kind(*value)?.starts_with("com/google/gson/Json") => {
                    json_text(vm, *value)?
                }
                Ref(_) if matches!(
                    vm.kind(*value)?,
                    "java/lang/Integer"
                        | "java/lang/Long"
                        | "java/lang/Short"
                        | "java/lang/Byte"
                        | "java/lang/Float"
                        | "java/lang/Double"
                        | "java/math/BigDecimal"
                        | "java/math/BigInteger"
                        | LAZILY_PARSED_NUMBER
                ) => json_text(vm, *value)?,
                _ => Json::String(vm.display(*value)?),
            };
            let mut map = json_object_mut(vm, o)?;
            map.insert(key.clone(), json);
            json_set(vm, o, &Json::Object(map))?;
            json_refs_remove(vm, o, &key)?;
            if m.desc.ends_with(")V") { Void } else { o }
        }
        (JSON_OBJECT, "get", [key]) => {
            let key = vm.text(*key)?.to_owned();
            json_member_value(vm, o, &key)?
        }
        (JSON_OBJECT, "getAsJsonObject", []) => json_element_get_as_json_object(vm, o)?,
        (JSON_OBJECT, "getAsJsonObject", [key]) => {
            let key = vm.text(*key)?.to_owned();
            if let Some(child) = json_member_ref(vm, o, &key)? {
                if vm.kind(child).ok() == Some(JSON_OBJECT) {
                    child
                } else {
                    return Err(vm.exception("java/lang/ClassCastException"));
                }
            } else {
                match json_member(vm, o, &key)? {
                    Some(value @ Json::Object(_)) => json_vm(vm, &value)?,
                    Some(_) => return Err(vm.exception("java/lang/ClassCastException")),
                    None => Null,
                }
            }
        }
        (JSON_OBJECT, "getAsJsonArray", []) => json_element_get_as_json_array(vm, o)?,
        (JSON_OBJECT, "getAsJsonArray", [key]) => {
            let key = vm.text(*key)?.to_owned();
            if let Some(child) = json_member_ref(vm, o, &key)? {
                if vm.kind(child).ok() == Some(JSON_ARRAY) {
                    child
                } else {
                    return Err(vm.exception("java/lang/ClassCastException"));
                }
            } else {
                match json_member(vm, o, &key)? {
                    Some(value @ Json::Array(_)) => json_vm(vm, &value)?,
                    Some(_) => return Err(vm.exception("java/lang/ClassCastException")),
                    None => Null,
                }
            }
        }
        (JSON_OBJECT, "getAsJsonPrimitive", []) => json_element_get_as_json_primitive(vm, o)?,
        (JSON_OBJECT, "getAsJsonPrimitive", [key]) => {
            let key = vm.text(*key)?.to_owned();
            if let Some(child) = json_member_ref(vm, o, &key)? {
                if vm.kind(child).ok() == Some(JSON_PRIMITIVE) {
                    child
                } else {
                    return Err(vm.exception("java/lang/ClassCastException"));
                }
            } else {
                match json_member(vm, o, &key)? {
                    Some(value @ Json::String(_) | value @ Json::Number(_) | value @ Json::Bool(_)) => {
                        json_vm(vm, &value)?
                    }
                    Some(_) => return Err(vm.exception("java/lang/ClassCastException")),
                    None => Null,
                }
            }
        }
        (JSON_OBJECT, "getAsString", [key]) => {
            let key = vm.text(*key)?.to_owned();
            match json_member(vm, o, &key)? {
                Some(value) => vm.string(&json_scalar_from(&value)?)?,
                None => Null,
            }
        }
        (JSON_OBJECT, "getAsInt", [key]) => {
            let key = vm.text(*key)?.to_owned();
            match json_member(vm, o, &key)? {
                Some(value) => I(json_number_i64(&value).unwrap_or(0) as i32),
                None => I(0),
            }
        }
        (JSON_OBJECT, "getAsLong", [key]) => {
            let key = vm.text(*key)?.to_owned();
            match json_member(vm, o, &key)? {
                Some(value) => J(json_number_i64(&value).unwrap_or(0)),
                None => J(0),
            }
        }
        (JSON_OBJECT, "getAsDouble", [key]) => {
            let key = vm.text(*key)?.to_owned();
            match json_member(vm, o, &key)? {
                Some(value) => D(json_number_f64(&value).unwrap_or(0.0)),
                None => D(0.0),
            }
        }
        (JSON_OBJECT, "getAsFloat", [key]) => {
            let key = vm.text(*key)?.to_owned();
            match json_member(vm, o, &key)? {
                Some(value) => F(json_number_f64(&value).unwrap_or(0.0) as f32),
                None => F(0.0),
            }
        }
        (JSON_OBJECT, "getAsBoolean", [key]) => {
            let key = vm.text(*key)?.to_owned();
            match json_member(vm, o, &key)? {
                Some(value) => I(match value {
                    Json::Bool(b) => b,
                    Json::Number(n) => n.as_i64().unwrap_or(0) != 0,
                    Json::String(s) => s.eq_ignore_ascii_case("true"),
                    _ => false,
                } as i32),
                None => I(0),
            }
        }
        (JSON_OBJECT, "toString", []) => {
            let text = serde_json::to_string(&json_value(vm, o)?).map_err(|_| "json encode")?;
            vm.string(&text)?
        }
        (JSON_OBJECT, "size", []) => {
            let size = match json_value(vm, o)? {
                Json::Object(map) => map.len(),
                _ => 0,
            };
            I(size as i32)
        }
        (JSON_OBJECT, "isEmpty", []) => {
            let empty = match json_value(vm, o)? {
                Json::Object(map) => map.is_empty(),
                _ => true,
            };
            I(empty as i32)
        }
        (JSON_OBJECT, "has", [key]) => {
            let key = vm.text(*key)?.to_owned();
            I(json_member(vm, o, &key)?.is_some() as i32)
        }
        (JSON_OBJECT, "remove", [key]) => {
            let key = vm.text(*key)?.to_owned();
            let old_ref = json_member_ref(vm, o, &key)?;
            let mut map = json_object_mut(vm, o)?;
            let old = map.shift_remove(&key);
            json_set(vm, o, &Json::Object(map))?;
            json_refs_remove(vm, o, &key)?;
            if let Some(child) = old_ref {
                child
            } else {
                match old {
                    Some(value) => json_vm(vm, &value)?,
                    None => Null,
                }
            }
        }
        (JSON_OBJECT, "keySet", []) => view_set(vm, o, VIEW_KEY_SET)?,
        (JSON_OBJECT, "entrySet", []) => view_set(vm, o, VIEW_ENTRY_SET)?,
        (JSON_OBJECT, "asMap", []) => view_set(vm, o, VIEW_MAP)?,
        (JSON_OBJECT, "forEach", [consumer]) => {
            for key in view_keys(vm, o)? {
                if json_member(vm, o, &key)?.is_none() {
                    continue;
                }
                let key_value = vm.string(&key)?;
                let value = json_member_value(vm, o, &key)?;
                vm.apply(h, *consumer, &[key_value, value])?;
            }
            Void
        }
        (JSON_ARRAY, "<init>", _) => {
            vm.obj_mut(o)?.text = "[]".into();
            Void
        }
        (JSON_ARRAY, "add", [value]) => {
            let json = match value {
                Null => Json::Null,
                _ if vm.kind(*value)?.starts_with("com/google/gson/Json") => json_text(vm, *value)?,
                I(v) => Json::Number((*v).into()),
                J(v) => Json::Number((*v).into()),
                F(v) => serde_json::Number::from_f64(f64::from(*v))
                    .map(Json::Number)
                    .unwrap_or(Json::Null),
                D(v) => serde_json::Number::from_f64(*v)
                    .map(Json::Number)
                    .unwrap_or(Json::Null),
                Ref(_) if vm.kind(*value)? == "java/lang/Boolean" => {
                    Json::Bool(json_bool(vm, *value)?)
                }
                Ref(_) if matches!(
                    vm.kind(*value)?,
                    "java/lang/Integer"
                        | "java/lang/Long"
                        | "java/lang/Short"
                        | "java/lang/Byte"
                        | "java/lang/Float"
                        | "java/lang/Double"
                        | "java/math/BigDecimal"
                        | "java/math/BigInteger"
                        | LAZILY_PARSED_NUMBER
                ) => json_text(vm, *value)?,
                _ => Json::String(vm.display(*value)?),
            };
            let mut items = json_array_mut(vm, o)?;
            let index = items.len();
            items.push(json);
            json_set(vm, o, &Json::Array(items))?;
            if is_json_element_value(vm, *value) {
                json_refs_set(vm, o, &index.to_string(), *value)?;
            }
            if m.desc.ends_with(")Z") {
                I(1)
            } else if m.desc.ends_with(")V") {
                Void
            } else {
                o
            }
        }
        (JSON_ARRAY, "addAll", [other]) => {
            let other_refs = json_refs_get(vm, *other)?;
            let mut items = json_array_mut(vm, o)?;
            let offset = items.len();
            if let Json::Array(more) = json_text(vm, *other)? {
                items.extend(more);
            }
            json_set(vm, o, &Json::Array(items))?;
            for (key, child) in other_refs {
                if let Ok(index) = key.parse::<usize>() {
                    json_refs_set(vm, o, &(offset + index).to_string(), child)?;
                }
            }
            if m.desc.ends_with(")V") { Void } else { o }
        }
        (JSON_ARRAY, "get", [I(index)]) => {
            let index = usize::try_from(*index).map_err(|_| vm.exception("java/lang/IndexOutOfBoundsException"))?;
            let items = json_array_mut(vm, o)?;
            if index >= items.len() {
                return Err(vm.exception("java/lang/IndexOutOfBoundsException"));
            }
            if let Some(child) = json_array_ref(vm, o, index)? {
                child
            } else {
                json_vm(vm, &items[index])?
            }
        }
        (JSON_ARRAY, "set", [I(index), value]) => {
            let mut items = json_array_mut(vm, o)?;
            let index = usize::try_from(*index).map_err(|_| "json index")?;
            let old = items
                .get(index)
                .cloned()
                .ok_or_else(|| vm.exception("java/lang/IndexOutOfBoundsException"))?;
            let old_ref = json_array_ref(vm, o, index)?;
            items[index] = json_text(vm, *value)?;
            json_set(vm, o, &Json::Array(items))?;
            if is_json_element_value(vm, *value) {
                json_refs_set(vm, o, &index.to_string(), *value)?;
            } else {
                json_refs_remove(vm, o, &index.to_string())?;
            }
            if let Some(child) = old_ref {
                child
            } else {
                json_vm(vm, &old)?
            }
        }
        (JSON_ARRAY, "remove", [I(index)]) => {
            let mut items = json_array_mut(vm, o)?;
            let index = usize::try_from(*index).map_err(|_| "json index")?;
            if index >= items.len() {
                return Err(vm.exception("java/lang/IndexOutOfBoundsException"));
            }
            let old_ref = json_array_ref(vm, o, index)?;
            let old = items.remove(index);
            json_set(vm, o, &Json::Array(items))?;
            json_refs_shift(vm, o, index)?;
            if let Some(child) = old_ref {
                child
            } else {
                json_vm(vm, &old)?
            }
        }
        (JSON_ARRAY, "remove", [value]) => {
            let needle = json_text(vm, *value)?;
            let mut items = json_array_mut(vm, o)?;
            if let Some(pos) = items.iter().position(|item| json_equals(item, &needle)) {
                items.remove(pos);
                json_set(vm, o, &Json::Array(items))?;
                json_refs_shift(vm, o, pos)?;
                I(1)
            } else {
                I(0)
            }
        }
        (JSON_ARRAY, "contains", [value]) => {
            let needle = json_text(vm, *value)?;
            let items = json_array_mut(vm, o)?;
            I(items.iter().any(|item| json_equals(item, &needle)) as i32)
        }
        (JSON_ARRAY, "forEach", [consumer]) => {
            let items = json_array_mut(vm, o)?;
            for (index, item) in items.iter().enumerate() {
                let value = if let Some(child) = json_array_ref(vm, o, index)? {
                    child
                } else {
                    json_vm(vm, item)?
                };
                vm.apply(h, *consumer, &[value])?;
            }
            Void
        }
        (JSON_ARRAY, "iterator", []) => {
            let items = json_array_mut(vm, o)?;
            let mut values = Vec::new();
            for (index, item) in items.iter().enumerate() {
                let value = if let Some(child) = json_array_ref(vm, o, index)? {
                    child
                } else {
                    json_vm(vm, item)?
                };
                values.push(value);
            }
            let list = vm.sequence("java/util/ArrayList", &values)?;
            let it = vm.alloc("java/util/Iterator")?;
            vm.set(it, "#list", list)?;
            it
        }
        (JSON_ARRAY, "size", []) => {
            let size = json_array_mut(vm, o)?.len();
            I(size as i32)
        }
        (JSON_ARRAY, "isEmpty", []) => {
            I(json_array_mut(vm, o)?.is_empty() as i32)
        }
        (JSON_ARRAY, "asList", []) => {
            let items = json_array_mut(vm, o)?;
            let mut values = Vec::new();
            for (index, item) in items.iter().enumerate() {
                let value = if let Some(child) = json_array_ref(vm, o, index)? {
                    child
                } else {
                    json_vm(vm, item)?
                };
                values.push(value);
            }
            vm.sequence("java/util/ArrayList", &values)?
        }
        (JSON_ARRAY, "toString", []) => {
            let text = serde_json::to_string(&json_value(vm, o)?).map_err(|_| "json encode")?;
            vm.string(&text)?
        }
        (JSON_PRIMITIVE, "<init>", [value]) => {
            if *value == Null {
                return Err(vm.exception("java/lang/NullPointerException"));
            }
            let json = match value {
                I(v) => Json::Number((*v).into()),
                J(v) => Json::Number((*v).into()),
                F(v) => serde_json::Number::from_f64(f64::from(*v))
                    .map(Json::Number)
                    .unwrap_or(Json::Null),
                D(v) => serde_json::Number::from_f64(*v)
                    .map(Json::Number)
                    .unwrap_or(Json::Null),
                Ref(_) if vm.kind(*value)? == "java/lang/Boolean" => {
                    Json::Bool(json_bool(vm, *value)?)
                }
                Ref(_) if vm.kind(*value)? == "java/lang/Character" => {
                    let c = vm.obj(*value)?.get("#value").unwrap_or(I(0)).int()?;
                    Json::String(char::from_u32(c as u32).map(|c| c.to_string()).unwrap_or_default())
                }
                Ref(_) if vm.kind(*value)? == "java/lang/String" => {
                    Json::String(vm.text(*value)?.to_owned())
                }
                Ref(_) if vm.kind(*value)?.starts_with("com/google/gson/Json") => {
                    json_text(vm, *value)?
                }
                Ref(_) if matches!(
                    vm.kind(*value)?,
                    "java/lang/Integer"
                        | "java/lang/Long"
                        | "java/lang/Short"
                        | "java/lang/Byte"
                        | "java/lang/Float"
                        | "java/lang/Double"
                        | "java/math/BigDecimal"
                        | "java/math/BigInteger"
                        | LAZILY_PARSED_NUMBER
                ) => json_text(vm, *value)?,
                _ => Json::String(vm.display(*value)?),
            };
            json_set(vm, o, &json)?;
            let mut number_class = None;
            let mut number_text = None;
            let mut number_bits = None;
            match value {
                I(v) => {
                    number_class = Some("java/lang/Integer".to_owned());
                    number_text = Some(v.to_string());
                }
                J(v) => {
                    number_class = Some("java/lang/Long".to_owned());
                    number_text = Some(v.to_string());
                }
                F(v) => {
                    number_class = Some("java/lang/Float".to_owned());
                    number_text = Some(java_float_string(*v));
                    number_bits = Some(f64::from(*v).to_bits() as i64);
                }
                D(v) => {
                    number_class = Some("java/lang/Double".to_owned());
                    number_text = Some(java_double_string(*v));
                    number_bits = Some(v.to_bits() as i64);
                }
                Ref(_) => {
                    if let Ok(class) = vm.kind(*value).map(str::to_owned) {
                        if matches!(
                            class.as_str(),
                            "java/lang/Integer"
                                | "java/lang/Long"
                                | "java/lang/Short"
                                | "java/lang/Byte"
                                | "java/lang/Float"
                                | "java/lang/Double"
                                | "java/math/BigDecimal"
                                | "java/math/BigInteger"
                                | LAZILY_PARSED_NUMBER
                        ) {
                            number_text = Some(value_as_number_text(vm, *value)?);
                            if matches!(class.as_str(), "java/lang/Float" | "java/lang/Double") {
                                let value = value_as_f64(vm, *value)?;
                                let value = if class == "java/lang/Float" {
                                    f64::from(value as f32)
                                } else {
                                    value
                                };
                                number_bits = Some(value.to_bits() as i64);
                            }
                            number_class = Some(class);
                        }
                    }
                }
                _ => {}
            }
            if let Some(class) = number_class {
                let class_value = vm.string(&class)?;
                vm.set(o, "#number_class", class_value)?;
            }
            if let Some(text) = number_text {
                let text_value = vm.string(&text)?;
                vm.set(o, "#number_text", text_value)?;
            }
            if let Some(bits) = number_bits {
                vm.set(o, "#number_bits", J(bits))?;
            }
            Void
        }
        (JSON_PRIMITIVE, "isString", []) => I(json_primitive_is_string(&json_value(vm, o)?) as i32),
        (JSON_PRIMITIVE, "isNumber", []) => I(json_primitive_is_number(&json_value(vm, o)?) as i32),
        (JSON_PRIMITIVE, "isBoolean", []) => I(json_primitive_is_boolean(&json_value(vm, o)?) as i32),
        (JSON_PRIMITIVE, "getAsBoolean", []) => I(json_primitive_get_as_boolean(vm, o)? as i32),
        (JSON_PRIMITIVE, "getAsNumber", []) => json_primitive_get_as_number(vm, o)?,
        (JSON_PRIMITIVE, "getAsString", []) => json_primitive_get_as_string(vm, o)?,
        (JSON_PRIMITIVE, "getAsDouble", []) => D(json_element_get_as_double(vm, o)?),
        (JSON_PRIMITIVE, "getAsFloat", []) => F(json_element_get_as_double(vm, o)? as f32),
        (JSON_PRIMITIVE, "getAsLong", []) => J(json_element_get_as_long(vm, o)?),
        (JSON_PRIMITIVE, "getAsInt", []) => I(json_element_get_as_int(vm, o)?),
        (JSON_PRIMITIVE, "getAsShort", []) => I(json_element_get_as_int(vm, o)? as i16 as i32),
        (JSON_PRIMITIVE, "getAsByte", []) => I(json_element_get_as_int(vm, o)? as i8 as i32),
        (JSON_PRIMITIVE, "getAsCharacter", []) => I(json_primitive_get_as_char(vm, o)?),
        (JSON_PRIMITIVE, "getAsBigDecimal", []) => json_primitive_get_as_big_decimal(vm, o)?,
        (JSON_PRIMITIVE, "getAsBigInteger", []) => json_primitive_get_as_big_integer(vm, o)?,
        (JSON_PRIMITIVE, "equals", [other]) => {
            let left = json_value(vm, o)?;
            let right = json_value(vm, *other)?;
            I(json_primitive_equals(&left, &right) as i32)
        }
        (JSON_PRIMITIVE, "hashCode", []) => I(json_primitive_hash(vm, o)?),
        (JSON_PRIMITIVE, "deepCopy", []) => {
            let copy = vm.alloc(JSON_PRIMITIVE)?;
            let text = vm.obj(o)?.text.clone();
            vm.obj_mut(copy)?.text = text;
            let fields = vm.obj(o)?.fields.clone();
            for key in ["#number_class", "#number_text", "#number_bits", "#lazy_number"] {
                if let Some(value) = fields.get(key) {
                    vm.set(copy, key, *value)?;
                }
            }
            copy
        }
        (JSON_NULL, "<init>", _) => {
            vm.obj_mut(o)?.text = "null".into();
            Void
        }
        (JSON_NULL, "deepCopy", []) => o,
        (JSON_NULL, "equals", [other]) => I((*other != Null && vm.kind(*other).ok() == Some(JSON_NULL)) as i32),
        (JSON_NULL, "hashCode", []) => I(0),
        (JSON_NULL, "toString", []) => vm.string("null")?,
        (JSON_ELEMENT | JSON_OBJECT | JSON_ARRAY | JSON_PRIMITIVE | JSON_NULL, "deepCopy", []) => {
            let value = json_value(vm, o)?;
            json_vm(vm, &value)?
        }
        (JSON_ELEMENT | JSON_OBJECT | JSON_ARRAY | JSON_PRIMITIVE | JSON_NULL, "equals", [other]) => {
            let left = json_value(vm, o)?;
            let right = json_value(vm, *other)?;
            I(json_equals(&left, &right) as i32)
        }
        (JSON_ELEMENT | JSON_OBJECT | JSON_ARRAY | JSON_PRIMITIVE | JSON_NULL, "hashCode", []) => {
            I(json_hash(&json_value(vm, o)?))
        }
        (JSON_ELEMENT | JSON_OBJECT | JSON_ARRAY | JSON_PRIMITIVE | JSON_NULL, "toString", []) => {
            let text = serde_json::to_string(&json_value(vm, o)?).map_err(|_| "json encode")?;
            vm.string(&text)?
        }
        (JSON_ELEMENT | JSON_OBJECT | JSON_ARRAY | JSON_PRIMITIVE | JSON_NULL, "isJsonObject", []) => {
            I((vm.kind(o)? == JSON_OBJECT) as i32)
        }
        (JSON_ELEMENT | JSON_OBJECT | JSON_ARRAY | JSON_PRIMITIVE | JSON_NULL, "isJsonArray", []) => {
            I((vm.kind(o)? == JSON_ARRAY) as i32)
        }
        (JSON_ELEMENT | JSON_OBJECT | JSON_ARRAY | JSON_PRIMITIVE | JSON_NULL, "isJsonPrimitive", []) => {
            I((vm.kind(o)? == JSON_PRIMITIVE) as i32)
        }
        (JSON_ELEMENT | JSON_OBJECT | JSON_ARRAY | JSON_PRIMITIVE | JSON_NULL, "isJsonNull", []) => {
            I((vm.kind(o)? == JSON_NULL) as i32)
        }
        (JSON_ELEMENT | JSON_OBJECT | JSON_ARRAY | JSON_PRIMITIVE | JSON_NULL, "getAsJsonObject", []) => {
            json_element_get_as_json_object(vm, o)?
        }
        (JSON_ELEMENT | JSON_OBJECT | JSON_ARRAY | JSON_PRIMITIVE | JSON_NULL, "getAsJsonArray", []) => {
            json_element_get_as_json_array(vm, o)?
        }
        (JSON_ELEMENT | JSON_OBJECT | JSON_ARRAY | JSON_PRIMITIVE | JSON_NULL, "getAsJsonPrimitive", []) => {
            json_element_get_as_json_primitive(vm, o)?
        }
        (JSON_ELEMENT | JSON_OBJECT | JSON_ARRAY | JSON_PRIMITIVE | JSON_NULL, "getAsJsonNull", []) => {
            json_element_get_as_json_null(vm, o)?
        }
        (JSON_ELEMENT | JSON_OBJECT | JSON_ARRAY | JSON_PRIMITIVE | JSON_NULL, "getAsString", []) => {
            json_element_get_as_string(vm, o)?
        }
        (JSON_ELEMENT | JSON_OBJECT | JSON_ARRAY | JSON_PRIMITIVE | JSON_NULL, "getAsInt", []) => {
            I(json_element_get_as_int(vm, o)?)
        }
        (JSON_ELEMENT | JSON_OBJECT | JSON_ARRAY | JSON_PRIMITIVE | JSON_NULL, "getAsLong", []) => {
            J(json_element_get_as_long(vm, o)?)
        }
        (JSON_ELEMENT | JSON_OBJECT | JSON_ARRAY | JSON_PRIMITIVE | JSON_NULL, "getAsDouble", []) => {
            D(json_element_get_as_double(vm, o)?)
        }
        (JSON_ELEMENT | JSON_OBJECT | JSON_ARRAY | JSON_PRIMITIVE | JSON_NULL, "getAsFloat", []) => {
            F(json_element_get_as_double(vm, o)? as f32)
        }
        (JSON_ELEMENT | JSON_OBJECT | JSON_ARRAY | JSON_PRIMITIVE | JSON_NULL, "getAsBoolean", []) => {
            I(json_element_get_as_bool(vm, o)? as i32)
        }
        (JSON_ELEMENT | JSON_OBJECT | JSON_ARRAY | JSON_PRIMITIVE | JSON_NULL, "getAsByte", []) => {
            I(json_element_get_as_int(vm, o)? as i8 as i32)
        }
        (JSON_ELEMENT | JSON_OBJECT | JSON_ARRAY | JSON_PRIMITIVE | JSON_NULL, "getAsShort", []) => {
            I(json_element_get_as_int(vm, o)? as i16 as i32)
        }
        (JSON_ELEMENT | JSON_OBJECT | JSON_ARRAY | JSON_PRIMITIVE | JSON_NULL, "getAsCharacter", []) => {
            I(json_element_get_as_char(vm, o)?)
        }
        (JSON_ELEMENT | JSON_OBJECT | JSON_ARRAY | JSON_PRIMITIVE | JSON_NULL, "getAsNumber", []) => {
            json_element_get_as_number(vm, o)?
        }
        (JSON_ELEMENT | JSON_OBJECT | JSON_ARRAY | JSON_PRIMITIVE | JSON_NULL, "getAsBigDecimal", []) => {
            json_element_get_as_big_decimal(vm, o)?
        }
        (JSON_ELEMENT | JSON_OBJECT | JSON_ARRAY | JSON_PRIMITIVE | JSON_NULL, "getAsBigInteger", []) => {
            json_element_get_as_big_integer(vm, o)?
        }
        (JSON_PARSER, "parseString", [text]) => {
            let text = vm.text(*text)?.to_owned();
            json_parse_text(vm, &text)?
        }
        (JSON_PARSER, "parseReader", [reader]) if vm.kind(*reader).ok() == Some(JSON_READER) => {
            json_parse_reader_value(vm, *reader)?
        }
        (JSON_PARSER, "parseReader", [reader]) => {
            let text = reader_content(vm, *reader)?;
            json_parse_text(vm, &text)?
        }
        (JSON_PARSER, "parse", [text]) if vm.kind(*text).ok() == Some("java/lang/String") => {
            let text = vm.text(*text)?.to_owned();
            json_parse_text(vm, &text)?
        }
        (JSON_PARSER, "parse", [reader]) if vm.kind(*reader).ok() == Some(JSON_READER) => {
            json_parse_reader_value(vm, *reader)?
        }
        (JSON_PARSER, "parse", [reader]) => {
            let text = reader_content(vm, *reader)?;
            json_parse_text(vm, &text)?
        }
        (JSON_STREAM_PARSER, "<init>", [source]) => {
            let reader = if vm.kind(*source).ok() == Some(JSON_READER) {
                *source
            } else {
                let reader = json_reader_new(vm, *source)?;
                vm.set(reader, "#lenient", I(1))?;
                let lenient = strictness_value(vm, "LENIENT")?;
                vm.set(reader, "#strictness", lenient)?;
                reader
            };
            vm.set(o, "#reader", reader)?;
            Void
        }
        (JSON_STREAM_PARSER, "hasNext", []) => {
            let reader = vm.obj(o)?.get("#reader").unwrap_or(Null);
            match reader_peek_token(vm, reader) {
                Ok(Some(_)) => I(1),
                Ok(None) => I(0),
                Err(_) => I(0),
            }
        }
        (JSON_STREAM_PARSER, "next", []) => {
            let reader = vm.obj(o)?.get("#reader").unwrap_or(Null);
            if reader_peek_token(vm, reader)?.is_none() {
                return Err(vm.exception("java/util/NoSuchElementException"));
            }
            json_parse_reader_value(vm, reader)?
        }
        (JSON_STREAM_PARSER, "remove", []) => {
            return Err(vm.exception("java/lang/UnsupportedOperationException"));
        }
        (JSON_READER, "<init>", [reader]) => {
            let created = json_reader_new(vm, *reader)?;
            let input = vm.obj(created)?.get("#input").unwrap_or(Null);
            let strict = vm.obj(created)?.get("#strictness").unwrap_or(Null);
            let tokenized = vm.obj(created)?.get("#tokenized").unwrap_or(I(0));
            let error = vm.obj(created)?.get("#error").unwrap_or(Null);
            vm.obj_mut(o)?.text = vm.obj(created)?.text.clone();
            vm.set(o, "#input", input)?;
            vm.set(o, "#tokenized", tokenized)?;
            vm.set(o, "#tokens", Null)?;
            vm.set(o, "#index", I(0))?;
            vm.set(o, "#offset", I(0))?;
            vm.set(o, "#lenient", I(0))?;
            vm.set(o, "#strictness", strict)?;
            vm.set(o, "#nestingLimit", I(JSON_DEPTH as i32))?;
            vm.set(o, "#closed", I(0))?;
            vm.set(o, "#error", error)?;
            let path = vm.string("$")?;
            vm.set(o, "#previousPath", path)?;
            Void
        }
        (JSON_READER, "setLenient", [I(flag)]) => {
            vm.set(o, "#lenient", I((*flag != 0) as i32))?;
            let strict = strictness_value(vm, if *flag != 0 { "LENIENT" } else { "LEGACY_STRICT" })?;
            vm.set(o, "#strictness", strict)?;
            Void
        }
        (JSON_READER, "isLenient", []) => {
            I(vm.obj(o)?.get("#lenient").map_or(0, |v| v.int().unwrap_or(0)))
        }
        (JSON_READER, "setStrictness", [strict]) => {
            let name = strictness_name(vm, *strict)?;
            let value = strictness_value(vm, &name)?;
            vm.set(o, "#strictness", value)?;
            vm.set(o, "#lenient", I((name == "LENIENT") as i32))?;
            Void
        }
        (JSON_READER, "getStrictness", []) => {
            let strict = vm.obj(o)?.get("#strictness").unwrap_or(Null);
            if strict == Null {
                strictness_value(vm, "LEGACY_STRICT")?
            } else {
                strict
            }
        }
        (JSON_READER, "setNestingLimit", [I(limit)]) => {
            if *limit <= 0 {
                return Err(vm.exception("java/lang/IllegalArgumentException"));
            }
            vm.set(o, "#nestingLimit", I((*limit).min(JSON_DEPTH as i32)))?;
            Void
        }
        (JSON_READER, "getNestingLimit", []) => {
            vm.obj(o)?.get("#nestingLimit").unwrap_or(I(JSON_DEPTH as i32))
        }
        (JSON_READER, "peek", []) => match reader_peek_token(vm, o)? {
            Some(token) => reader_token_value(vm, token.kind)?,
            None => reader_token_value(vm, 255)?,
        },
        (JSON_READER, "beginObject", []) => {
            reader_expect(vm, o, TOKEN_BEGIN_OBJECT)?;
            Void
        }
        (JSON_READER, "endObject", []) => {
            reader_expect(vm, o, TOKEN_END_OBJECT)?;
            Void
        }
        (JSON_READER, "beginArray", []) => {
            reader_expect(vm, o, TOKEN_BEGIN_ARRAY)?;
            Void
        }
        (JSON_READER, "endArray", []) => {
            reader_expect(vm, o, TOKEN_END_ARRAY)?;
            Void
        }
        (JSON_READER, "hasNext", []) => match reader_peek_token(vm, o)? {
            Some(token) => I((!matches!(token.kind, TOKEN_END_OBJECT | TOKEN_END_ARRAY)) as i32),
            None => I(0),
        },
        (JSON_READER, "nextName", []) => {
            let token = reader_expect(vm, o, TOKEN_NAME)?;
            vm.string(&token.text)?
        }
        (JSON_READER, "nextString", []) => {
            let text = reader_next_string(vm, o)?;
            vm.string(&text)?
        }
        (JSON_READER, "nextBoolean", []) => I(reader_next_boolean(vm, o)? as i32),
        (JSON_READER, "nextNull", []) => {
            let Some(token) = reader_peek_token(vm, o)? else {
                return Err(vm.exception("java/io/EOFException"));
            };
            let lenient = vm.obj(o)?.get("#lenient").map_or(0, |v| v.int().unwrap_or(0)) != 0;
            if token.kind == TOKEN_NULL || (lenient && token.kind == TOKEN_STRING && token.text == "null") {
                reader_consume_token(vm, o)?;
                Void
            } else {
                return Err(vm.exception("java/lang/IllegalStateException"));
            }
        }
        (JSON_READER, "nextInt", []) => {
            let text = reader_next_number_text(vm, o)?;
            I(text.parse::<i32>().map_err(|_| vm.exception("java/lang/NumberFormatException"))?)
        }
        (JSON_READER, "nextLong", []) => {
            let text = reader_next_number_text(vm, o)?;
            J(text.parse::<i64>().map_err(|_| vm.exception("java/lang/NumberFormatException"))?)
        }
        (JSON_READER, "nextDouble", []) => {
            let text = reader_next_number_text(vm, o)?;
            D(text.parse::<f64>().map_err(|_| vm.exception("java/lang/NumberFormatException"))?)
        }
        (JSON_READER, "skipValue", []) => {
            reader_skip_value(vm, o)?;
            Void
        }
        (JSON_READER, "close", []) => {
            vm.set(o, "#closed", I(1))?;
            Void
        }
        (JSON_READER, "getPath", []) => {
            ensure_reader_tokens(vm, o)?;
            let index = vm.obj(o)?.get("#index").unwrap_or(I(0)).int()?.max(0) as usize;
            reader_path_at(vm, o, index)?
        }
        (JSON_READER, "getPreviousPath", []) => {
            vm.obj(o)?.get("#previousPath").unwrap_or(Null)
        }
        (JSON_READER, "toString", []) => {
            let class = vm.string(JSON_READER)?;
            vm.string(&format!("JsonReader({})", vm.text(class)?))?
        }
        (JSON_WRITER, "<init>", [writer]) => {
            let created = json_writer_new(vm, *writer)?;
            let target = vm.obj(created)?.get("#writer").unwrap_or(Null);
            vm.set(o, "#writer", target)?;
            let empty = vm.string("")?;
            vm.set(o, "#indent", empty)?;
            let newline = vm.string("\n")?;
            vm.set(o, "#newline", newline)?;
            vm.set(o, "#spaceAfterSeparators", I(0))?;
            vm.set(o, "#serializeNulls", I(1))?;
            vm.set(o, "#htmlSafe", I(0))?;
            vm.set(o, "#lenient", I(0))?;
            let strict = strictness_value(vm, "LEGACY_STRICT")?;
            vm.set(o, "#strictness", strict)?;
            vm.set(o, "#closed", I(0))?;
            Void
        }
        (JSON_WRITER, "setIndent", [indent]) => {
            let text = vm.text(*indent)?.to_owned();
            writer_set_indent(vm, o, &text)?;
            Void
        }
        (JSON_WRITER, "setFormattingStyle", [style]) => {
            writer_apply_style(vm, o, *style)?;
            Void
        }
        (JSON_WRITER, "getFormattingStyle", []) => writer_style(vm, o)?,
        (JSON_WRITER, "setLenient", [I(flag)]) => {
            vm.set(o, "#lenient", I((*flag != 0) as i32))?;
            let strict = strictness_value(vm, if *flag != 0 { "LENIENT" } else { "LEGACY_STRICT" })?;
            vm.set(o, "#strictness", strict)?;
            Void
        }
        (JSON_WRITER, "isLenient", []) => {
            I(vm.obj(o)?.get("#lenient").map_or(0, |v| v.int().unwrap_or(0)))
        }
        (JSON_WRITER, "setStrictness", [strict]) => {
            let name = strictness_name(vm, *strict)?;
            let value = strictness_value(vm, &name)?;
            vm.set(o, "#strictness", value)?;
            vm.set(o, "#lenient", I((name == "LENIENT") as i32))?;
            Void
        }
        (JSON_WRITER, "getStrictness", []) => {
            let strict = vm.obj(o)?.get("#strictness").unwrap_or(Null);
            if strict == Null {
                strictness_value(vm, "LEGACY_STRICT")?
            } else {
                strict
            }
        }
        (JSON_WRITER, "setHtmlSafe", [I(flag)]) => {
            vm.set(o, "#htmlSafe", I((*flag != 0) as i32))?;
            Void
        }
        (JSON_WRITER, "isHtmlSafe", []) => {
            I(vm.obj(o)?.get("#htmlSafe").map_or(0, |v| v.int().unwrap_or(0)))
        }
        (JSON_WRITER, "setSerializeNulls", [I(flag)]) => {
            vm.set(o, "#serializeNulls", I((*flag != 0) as i32))?;
            Void
        }
        (JSON_WRITER, "getSerializeNulls", []) => {
            I(vm.obj(o)?.get("#serializeNulls").map_or(1, |v| v.int().unwrap_or(1)))
        }
        (JSON_WRITER, "beginObject", []) => {
            writer_begin(vm, o, 0)?;
            o
        }
        (JSON_WRITER, "endObject", []) => {
            writer_end(vm, o, 0)?;
            o
        }
        (JSON_WRITER, "beginArray", []) => {
            writer_begin(vm, o, 1)?;
            o
        }
        (JSON_WRITER, "endArray", []) => {
            writer_end(vm, o, 1)?;
            o
        }
        (JSON_WRITER, "name", [name]) => {
            let text = vm.text(*name)?.to_owned();
            writer_set_name(vm, o, &text)?;
            o
        }
        (JSON_WRITER, "value", [value]) => {
            let desc = m.desc.as_str();
            match value {
                Null => writer_null(vm, o)?,
                Ref(_) => {
                    let class = vm.kind(*value)?.to_owned();
                    match class.as_str() {
                        "java/lang/String" => {
                            let text = vm.text(*value)?.to_owned();
                            writer_value_string(vm, o, &text)?;
                        }
                        "java/lang/Boolean" => {
                            let b = json_bool(vm, *value)?;
                            writer_value_number(vm, o, if b { "true" } else { "false" })?;
                        }
                        "java/lang/Float" => {
                            let n = vm.obj(*value)?.get("#value").map_or(0.0, |v| v.float().unwrap_or(0.0));
                            writer_value_float(vm, o, f64::from(n), true)?;
                        }
                        "java/lang/Double" => {
                            let n = vm.obj(*value)?.get("#value").map_or(0.0, |v| v.double().unwrap_or(0.0));
                            writer_value_float(vm, o, n, false)?;
                        }
                        "java/lang/Integer" | "java/lang/Long" | "java/lang/Short" | "java/lang/Byte" => {
                            let text = vm.display(*value)?;
                            writer_value_number(vm, o, &text)?;
                        }
                        "java/math/BigDecimal" | "java/math/BigInteger" | LAZILY_PARSED_NUMBER => {
                            let text = vm.display(*value)?;
                            writer_value_number(vm, o, &text)?;
                        }
                        _ if vm.is_assignable(h, &class, "java/lang/Number") => {
                            let text = vm.display(*value)?;
                            writer_value_number(vm, o, &text)?;
                        }
                        _ => {
                            let text = vm.display(*value)?;
                            writer_value_string(vm, o, &text)?;
                        }
                    }
                }
                I(v) => {
                    if desc.starts_with("(Z)") {
                        writer_value_number(vm, o, if *v != 0 { "true" } else { "false" })?;
                    } else {
                        writer_value_number(vm, o, &v.to_string())?;
                    }
                }
                J(v) => writer_value_number(vm, o, &v.to_string())?,
                F(v) => writer_value_float(vm, o, f64::from(*v), true)?,
                D(v) => writer_value_float(vm, o, *v, false)?,
                _ => {
                    let text = vm.display(*value)?;
                    writer_value_string(vm, o, &text)?;
                }
            }
            o
        }
        (JSON_WRITER, "nullValue", []) => {
            writer_null(vm, o)?;
            o
        }
        (JSON_WRITER, "jsonValue", [value]) => {
            if *value == Null {
                writer_null(vm, o)?;
                return Ok(Some(o));
            }
            let text = vm.text(*value)?.to_owned();
            writer_before_value(vm, o)?;
            writer_emit(vm, o, &text)?;
            o
        }
        (JSON_WRITER, "flush", []) => {
            writer_flush_target(vm, o)?;
            Void
        }
        (JSON_WRITER, "close", []) => {
            if !vm.obj(o)?.elements.is_empty() {
                return Err(vm.exception("java/io/IOException"));
            }
            writer_flush_target(vm, o)?;
            vm.set(o, "#closed", I(1))?;
            Void
        }
        (JSON_WRITER, "toString", []) => {
            let target = vm.obj(o)?.get("#writer").unwrap_or(Null);
            if target != Null {
                vm.string(&vm.obj(target)?.text.clone())?
            } else {
                vm.string(&vm.obj(o)?.text.clone())?
            }
        }
        (FORMATTING_STYLE, "withNewline", [newline]) => {
            let style = vm.alloc(FORMATTING_STYLE)?;
            let indent = vm.obj(o)?.get("#indent").unwrap_or(Null);
            let space = vm.obj(o)?.get("#spaceAfterSeparators").unwrap_or(I(0));
            vm.set(style, "#indent", indent)?;
            vm.set(style, "#newline", *newline)?;
            vm.set(style, "#spaceAfterSeparators", space)?;
            style
        }
        (FORMATTING_STYLE, "withIndent", [indent]) => {
            let style = vm.alloc(FORMATTING_STYLE)?;
            let newline = vm.obj(o)?.get("#newline").unwrap_or(Null);
            let space = vm.obj(o)?.get("#spaceAfterSeparators").unwrap_or(I(0));
            vm.set(style, "#indent", *indent)?;
            vm.set(style, "#newline", newline)?;
            vm.set(style, "#spaceAfterSeparators", space)?;
            style
        }
        (FORMATTING_STYLE, "withSpaceAfterSeparators", [I(flag)]) => {
            let style = vm.alloc(FORMATTING_STYLE)?;
            let indent = vm.obj(o)?.get("#indent").unwrap_or(Null);
            let newline = vm.obj(o)?.get("#newline").unwrap_or(Null);
            vm.set(style, "#indent", indent)?;
            vm.set(style, "#newline", newline)?;
            vm.set(style, "#spaceAfterSeparators", I((*flag != 0) as i32))?;
            style
        }
        (FORMATTING_STYLE, "getNewline", []) => vm.obj(o)?.get("#newline").unwrap_or(Null),
        (FORMATTING_STYLE, "getIndent", []) => vm.obj(o)?.get("#indent").unwrap_or(Null),
        (FORMATTING_STYLE, "equals", [other]) => {
            if *other == Null || vm.kind(*other).ok() != Some(FORMATTING_STYLE) {
                I(0)
            } else {
                let left_indent = vm.obj(o)?.get("#indent").unwrap_or(Null);
                let right_indent = vm.obj(*other)?.get("#indent").unwrap_or(Null);
                let left_newline = vm.obj(o)?.get("#newline").unwrap_or(Null);
                let right_newline = vm.obj(*other)?.get("#newline").unwrap_or(Null);
                let left_space = vm.obj(o)?.get("#spaceAfterSeparators").unwrap_or(I(0)).int()?;
                let right_space = vm.obj(*other)?.get("#spaceAfterSeparators").unwrap_or(I(0)).int()?;
                let same_indent = (left_indent == Null && right_indent == Null)
                    || (left_indent != Null
                        && right_indent != Null
                        && vm.text(left_indent)? == vm.text(right_indent)?);
                let same_newline = (left_newline == Null && right_newline == Null)
                    || (left_newline != Null
                        && right_newline != Null
                        && vm.text(left_newline)? == vm.text(right_newline)?);
                I((same_indent && same_newline && left_space == right_space) as i32)
            }
        }
        (FORMATTING_STYLE, "hashCode", []) => {
            let indent = vm.obj(o)?.get("#indent").unwrap_or(Null);
            let newline = vm.obj(o)?.get("#newline").unwrap_or(Null);
            let space = vm.obj(o)?.get("#spaceAfterSeparators").unwrap_or(I(0)).int()?;
            let mut hash = 1i32;
            if indent != Null {
                hash = hash.wrapping_mul(31).wrapping_add(java_string_hash(vm.text(indent)?));
            }
            if newline != Null {
                hash = hash.wrapping_mul(31).wrapping_add(java_string_hash(vm.text(newline)?));
            }
            hash = hash.wrapping_mul(31).wrapping_add(space);
            I(hash)
        }
        (FORMATTING_STYLE, "usesSpaceAfterSeparators", []) => {
            I(vm.obj(o)?.get("#spaceAfterSeparators").map_or(0, |v| v.int().unwrap_or(0)))
        }
        (STRICTNESS, "values", []) => {
            let values = [
                strictness_value(vm, "LENIENT")?,
                strictness_value(vm, "LEGACY_STRICT")?,
                strictness_value(vm, "STRICT")?,
            ];
            vm.sequence(&format!("[L{STRICTNESS};"), &values)?
        }
        (STRICTNESS, "valueOf", [name]) => {
            let name = vm.text(*name)?.to_owned();
            if !matches!(name.as_str(), "LENIENT" | "LEGACY_STRICT" | "STRICT") {
                return Err(vm.exception("java/lang/IllegalArgumentException"));
            }
            strictness_value(vm, &name)?
        }
        (JSON_TOKEN, "values", []) => {
            let names = [
                "BEGIN_ARRAY",
                "END_ARRAY",
                "BEGIN_OBJECT",
                "END_OBJECT",
                "NAME",
                "STRING",
                "NUMBER",
                "BOOLEAN",
                "NULL",
                "END_DOCUMENT",
            ];
            let mut values = Vec::new();
            for name in names {
                values.push(intern_enum(vm, JSON_TOKEN, name, enum_ordinal(JSON_TOKEN, name))?);
            }
            vm.sequence(&format!("[L{JSON_TOKEN};"), &values)?
        }
        (JSON_TOKEN, "valueOf", [name]) => {
            let name = vm.text(*name)?.to_owned();
            if !matches!(
                name.as_str(),
                "BEGIN_ARRAY"
                    | "END_ARRAY"
                    | "BEGIN_OBJECT"
                    | "END_OBJECT"
                    | "NAME"
                    | "STRING"
                    | "NUMBER"
                    | "BOOLEAN"
                    | "NULL"
                    | "END_DOCUMENT"
            ) {
                return Err(vm.exception("java/lang/IllegalArgumentException"));
            }
            intern_enum(vm, JSON_TOKEN, &name, enum_ordinal(JSON_TOKEN, &name))?
        }
        (FIELD_NAMING_POLICY, "values", []) => {
            let names = [
                "IDENTITY",
                "UPPER_CAMEL_CASE",
                "UPPER_CAMEL_CASE_WITH_SPACES",
                "UPPER_CASE_WITH_UNDERSCORES",
                "LOWER_CASE_WITH_UNDERSCORES",
                "LOWER_CASE_WITH_DASHES",
                "LOWER_CASE_WITH_DOTS",
            ];
            let mut values = Vec::new();
            for name in names {
                values.push(intern_enum(vm, FIELD_NAMING_POLICY, name, enum_ordinal(FIELD_NAMING_POLICY, name))?);
            }
            vm.sequence(&format!("[L{FIELD_NAMING_POLICY};"), &values)?
        }
        (FIELD_NAMING_POLICY, "valueOf", [name]) => {
            let name = vm.text(*name)?.to_owned();
            if !matches!(
                name.as_str(),
                "IDENTITY"
                    | "UPPER_CAMEL_CASE"
                    | "UPPER_CAMEL_CASE_WITH_SPACES"
                    | "UPPER_CASE_WITH_UNDERSCORES"
                    | "LOWER_CASE_WITH_UNDERSCORES"
                    | "LOWER_CASE_WITH_DASHES"
                    | "LOWER_CASE_WITH_DOTS"
            ) {
                return Err(vm.exception("java/lang/IllegalArgumentException"));
            }
            intern_enum(vm, FIELD_NAMING_POLICY, &name, enum_ordinal(FIELD_NAMING_POLICY, &name))?
        }
        (LONG_SERIALIZATION_POLICY, "values", []) => {
            let values = [
                intern_enum(vm, LONG_SERIALIZATION_POLICY, "DEFAULT", 0)?,
                intern_enum(vm, LONG_SERIALIZATION_POLICY, "STRING", 1)?,
            ];
            vm.sequence(&format!("[L{LONG_SERIALIZATION_POLICY};"), &values)?
        }
        (LONG_SERIALIZATION_POLICY, "valueOf", [name]) => {
            let name = vm.text(*name)?.to_owned();
            if !matches!(name.as_str(), "DEFAULT" | "STRING") {
                return Err(vm.exception("java/lang/IllegalArgumentException"));
            }
            intern_enum(vm, LONG_SERIALIZATION_POLICY, &name, enum_ordinal(LONG_SERIALIZATION_POLICY, &name))?
        }
        (TO_NUMBER_POLICY, "values", []) => {
            let names = ["DOUBLE", "LAZILY_PARSED_NUMBER", "LONG_OR_DOUBLE", "BIG_DECIMAL"];
            let mut values = Vec::new();
            for name in names {
                values.push(intern_enum(vm, TO_NUMBER_POLICY, name, enum_ordinal(TO_NUMBER_POLICY, name))?);
            }
            vm.sequence(&format!("[L{TO_NUMBER_POLICY};"), &values)?
        }
        (TO_NUMBER_POLICY, "valueOf", [name]) => {
            let name = vm.text(*name)?.to_owned();
            if !matches!(
                name.as_str(),
                "DOUBLE" | "LAZILY_PARSED_NUMBER" | "LONG_OR_DOUBLE" | "BIG_DECIMAL"
            ) {
                return Err(vm.exception("java/lang/IllegalArgumentException"));
            }
            intern_enum(vm, TO_NUMBER_POLICY, &name, enum_ordinal(TO_NUMBER_POLICY, &name))?
        }
        _ => return binding_gson(h, vm, m, o, a),
    };
    Ok(Some(v))
}

// ---------------------------------------------------------------------------
// Generic type model, TypeToken and reflection helpers.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
enum JType {
    Primitive(char),
    Class {
        name: String,
        args: Vec<JType>,
        owner: Option<Box<JType>>,
    },
    Array(Box<JType>),
    Var(String),
    Wildcard {
        upper: Option<Box<JType>>,
        lower: Option<Box<JType>>,
    },
}

impl JType {
    fn class(name: &str) -> Self {
        JType::Class {
            name: name.to_owned(),
            args: Vec::new(),
            owner: None,
        }
    }
    fn object() -> Self {
        JType::class("java/lang/Object")
    }
    fn signature(&self) -> String {
        match self {
            JType::Primitive(c) => c.to_string(),
            JType::Class { name, args, owner } => {
                let simple = name.rsplit('$').next().unwrap_or(name);
                let head = match owner {
                    Some(owner) => {
                        let outer = owner.signature();
                        let outer = outer
                            .strip_prefix('L')
                            .and_then(|s| s.strip_suffix(';'))
                            .unwrap_or(&outer);
                        format!("{outer}.{simple}")
                    }
                    None => name.clone(),
                };
                if args.is_empty() {
                    format!("L{head};")
                } else {
                    let args = args.iter().map(JType::signature).collect::<String>();
                    format!("L{head}<{args}>;")
                }
            }
            JType::Array(inner) => format!("[{}", inner.signature()),
            JType::Var(name) => format!("T{name};"),
            JType::Wildcard { upper, lower } => {
                if let Some(upper) = upper {
                    format!("+{}", upper.signature())
                } else if let Some(lower) = lower {
                    format!("-{}", lower.signature())
                } else {
                    "*".into()
                }
            }
        }
    }
    fn display(&self) -> String {
        match self {
            JType::Primitive(c) => match c {
                'Z' => "boolean",
                'B' => "byte",
                'S' => "short",
                'C' => "char",
                'I' => "int",
                'J' => "long",
                'F' => "float",
                'D' => "double",
                'V' => "void",
                _ => "?",
            }
            .to_owned(),
            JType::Class { name, args, .. } => {
                let base = name.replace('/', ".");
                if args.is_empty() {
                    base
                } else {
                    format!(
                        "{}<{}>",
                        base,
                        args.iter().map(JType::display).collect::<Vec<_>>().join(", ")
                    )
                }
            }
            JType::Array(inner) => format!("{}[]", inner.display()),
            JType::Var(name) => name.clone(),
            JType::Wildcard { upper, lower } => {
                if let Some(upper) = upper {
                    format!("? extends {}", upper.display())
                } else if let Some(lower) = lower {
                    format!("? super {}", lower.display())
                } else {
                    "?".into()
                }
            }
        }
    }
    fn raw_name(&self) -> String {
        match self {
            JType::Class { name, .. } => name.clone(),
            JType::Array(inner) => format!("[{}", inner.signature()),
            JType::Primitive(c) => match c {
                'Z' => "boolean",
                'B' => "byte",
                'S' => "short",
                'C' => "char",
                'I' => "int",
                'J' => "long",
                'F' => "float",
                'D' => "double",
                'V' => "void",
                _ => "java/lang/Object",
            }
            .to_owned(),
            JType::Var(_) | JType::Wildcard { .. } => "java/lang/Object".into(),
        }
    }
    fn raw_class_name(&self) -> String {
        match self {
            JType::Primitive(c) => match c {
                'Z' => "boolean",
                'B' => "byte",
                'S' => "short",
                'C' => "char",
                'I' => "int",
                'J' => "long",
                'F' => "float",
                'D' => "double",
                'V' => "void",
                _ => "java/lang/Object",
            }
            .to_owned(),
            JType::Class { name, .. } => name.clone(),
            JType::Array(inner) => format!("[{}", inner.signature()),
            JType::Var(_) | JType::Wildcard { .. } => "java/lang/Object".into(),
        }
    }
}

struct TypeSigParser<'a> {
    text: &'a str,
    pos: usize,
}

impl<'a> TypeSigParser<'a> {
    fn new(text: &'a str) -> Self {
        Self { text, pos: 0 }
    }
    fn peek(&self) -> Option<char> {
        self.text[self.pos..].chars().next()
    }
    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }
    fn expect(&mut self, expected: char) -> Result<()> {
        if self.bump() == Some(expected) {
            Ok(())
        } else {
            Err("invalid type signature".into())
        }
    }
    fn parse_type(&mut self, depth: usize) -> Result<JType> {
        if depth > 32 {
            return Err("type depth".into());
        }
        let Some(c) = self.bump() else {
            return Err("invalid type signature".into());
        };
        match c {
            'B' | 'C' | 'D' | 'F' | 'I' | 'J' | 'S' | 'Z' | 'V' => Ok(JType::Primitive(c)),
            '[' => Ok(JType::Array(Box::new(self.parse_type(depth + 1)?))),
            'T' => {
                let start = self.pos;
                while let Some(c) = self.peek() {
                    if c == ';' {
                        break;
                    }
                    self.bump();
                }
                let name = self.text[start..self.pos].to_owned();
                self.expect(';')?;
                if name.is_empty() {
                    return Err("empty type variable".into());
                }
                Ok(JType::Var(name))
            }
            'L' => self.parse_class_type(depth + 1),
            _ => Err("invalid type signature".into()),
        }
    }
    fn parse_type_args(&mut self, depth: usize) -> Result<Vec<JType>> {
        self.expect('<')?;
        let mut args = Vec::new();
        loop {
            match self.peek() {
                Some('>') => {
                    self.bump();
                    break;
                }
                Some('*') => {
                    self.bump();
                    args.push(JType::Wildcard {
                        upper: None,
                        lower: None,
                    });
                }
                Some('+') => {
                    self.bump();
                    args.push(JType::Wildcard {
                        upper: Some(Box::new(self.parse_type(depth + 1)?)),
                        lower: None,
                    });
                }
                Some('-') => {
                    self.bump();
                    args.push(JType::Wildcard {
                        upper: None,
                        lower: Some(Box::new(self.parse_type(depth + 1)?)),
                    });
                }
                Some(_) => args.push(self.parse_type(depth + 1)?),
                None => return Err("unterminated type arguments".into()),
            }
            if args.len() > 64 {
                return Err("type argument limit".into());
            }
        }
        Ok(args)
    }
    fn parse_class_type(&mut self, depth: usize) -> Result<JType> {
        let mut name = String::new();
        let mut owner: Option<Box<JType>> = None;
        let args;
        loop {
            let start = self.pos;
            while let Some(c) = self.peek() {
                if matches!(c, '<' | ';' | '.') {
                    break;
                }
                self.bump();
            }
            let segment = &self.text[start..self.pos];
            if segment.is_empty() {
                return Err("invalid class signature".into());
            }
            if name.is_empty() {
                name.push_str(segment);
            } else {
                name.push('$');
                name.push_str(segment);
            }
            let mut segment_args = Vec::new();
            if self.peek() == Some('<') {
                segment_args = self.parse_type_args(depth + 1)?;
            }
            match self.peek() {
                Some('.') => {
                    self.bump();
                    let outer = JType::Class {
                        name: name.clone(),
                        args: segment_args,
                        owner: owner.take(),
                    };
                    owner = Some(Box::new(outer));
                }
                Some(';') => {
                    self.bump();
                    args = segment_args;
                    break;
                }
                _ => return Err("invalid class signature".into()),
            }
        }
        Ok(JType::Class { name, args, owner })
    }
    fn parse_type_params(&mut self) -> Result<Vec<(String, Vec<JType>)>> {
        if self.peek() != Some('<') {
            return Ok(Vec::new());
        }
        self.bump();
        let mut names = Vec::new();
        loop {
            match self.peek() {
                Some('>') => {
                    self.bump();
                    break;
                }
                Some(_) => {
                    let start = self.pos;
                    while let Some(c) = self.peek() {
                        if c == ':' {
                            break;
                        }
                        self.bump();
                    }
                    let name = self.text[start..self.pos].to_owned();
                    if name.is_empty() {
                        return Err("invalid type parameter".into());
                    }
                    self.expect(':')?;
                    let mut bounds = Vec::new();
                    if matches!(self.peek(), Some('L' | 'T' | '[')) {
                        bounds.push(self.parse_type(1)?);
                    }
                    while self.peek() == Some(':') {
                        self.bump();
                        bounds.push(self.parse_type(1)?);
                    }
                    names.push((name, bounds));
                    if names.len() > 64 {
                        return Err("type parameter limit".into());
                    }
                }
                None => return Err("unterminated type parameters".into()),
            }
        }
        Ok(names)
    }
}

struct ClassSig {
    type_params: Vec<(String, Vec<JType>)>,
    super_type: JType,
    interfaces: Vec<JType>,
}

fn parse_class_signature(signature: &str) -> Result<ClassSig> {
    let mut parser = TypeSigParser::new(signature);
    let type_params = parser.parse_type_params()?;
    let super_type = parser.parse_type(0)?;
    let mut interfaces = Vec::new();
    while parser.pos < signature.len() {
        interfaces.push(parser.parse_type(0)?);
        if interfaces.len() > 64 {
            return Err("interface limit".into());
        }
    }
    Ok(ClassSig {
        type_params,
        super_type,
        interfaces,
    })
}

fn parse_field_signature(signature: &str) -> Result<JType> {
    let mut parser = TypeSigParser::new(signature);
    let ty = parser.parse_type(0)?;
    if parser.pos != signature.len() {
        return Err("trailing field signature".into());
    }
    Ok(ty)
}

fn parse_type_text(text: &str) -> Result<JType> {
    if text.is_empty() {
        return Err("empty type".into());
    }
    if text == "*" {
        return Ok(JType::Wildcard {
            upper: None,
            lower: None,
        });
    }
    if let Some(rest) = text.strip_prefix('+') {
        return Ok(JType::Wildcard {
            upper: Some(Box::new(parse_type_text(rest)?)),
            lower: None,
        });
    }
    if let Some(rest) = text.strip_prefix('-') {
        return Ok(JType::Wildcard {
            upper: None,
            lower: Some(Box::new(parse_type_text(rest)?)),
        });
    }
    if let Some(primitive) = match text {
        "boolean" => Some('Z'),
        "byte" => Some('B'),
        "short" => Some('S'),
        "char" => Some('C'),
        "int" => Some('I'),
        "long" => Some('J'),
        "float" => Some('F'),
        "double" => Some('D'),
        "void" => Some('V'),
        _ => None,
    } {
        return Ok(JType::Primitive(primitive));
    }
    let mut parser = TypeSigParser::new(text);
    let ty = parser
        .parse_type(0)
        .map_err(|_| Error::new(format!("invalid type signature: {text}")))?;
    if parser.pos != text.len() {
        return Err(Error::new(format!("trailing type text: {text}")));
    }
    Ok(ty)
}

fn descriptor_type(descriptor: &str) -> Result<JType> {
    parse_type_text(descriptor)
}

fn type_from_class_name(name: &str) -> JType {
    match name {
        "boolean" => JType::Primitive('Z'),
        "byte" => JType::Primitive('B'),
        "short" => JType::Primitive('S'),
        "char" => JType::Primitive('C'),
        "int" => JType::Primitive('I'),
        "long" => JType::Primitive('J'),
        "float" => JType::Primitive('F'),
        "double" => JType::Primitive('D'),
        "void" => JType::Primitive('V'),
        _ if name.starts_with('[') => descriptor_type(name).unwrap_or_else(|_| JType::class("java/lang/Object")),
        _ => JType::class(name),
    }
}

fn resolve_type(ty: &JType, vars: &HashMap<String, JType>) -> JType {
    match ty {
        JType::Var(name) => vars.get(name).cloned().unwrap_or_else(JType::object),
        JType::Class { name, args, owner } => JType::Class {
            name: name.clone(),
            args: args.iter().map(|arg| resolve_type(arg, vars)).collect(),
            owner: owner.as_ref().map(|owner| Box::new(resolve_type(owner, vars))),
        },
        JType::Array(inner) => JType::Array(Box::new(resolve_type(inner, vars))),
        JType::Wildcard { upper, lower } => JType::Wildcard {
            upper: upper.as_ref().map(|v| Box::new(resolve_type(v, vars))),
            lower: lower.as_ref().map(|v| Box::new(resolve_type(v, vars))),
        },
        other => other.clone(),
    }
}

fn find_type_mapping(
    vm: &Vm,
    target: &str,
    current: &str,
    context: &JType,
    depth: usize,
) -> Option<HashMap<String, JType>> {
    if depth > 64 {
        return None;
    }
    let signature = vm
        .classes
        .class_signature(current)
        .and_then(|sig| parse_class_signature(sig).ok());
    let type_params = signature
        .as_ref()
        .map(|sig| sig.type_params.clone())
        .unwrap_or_default();
    let mut mapping = HashMap::new();
    if let JType::Class { name, args, .. } = context {
        if name == current && !type_params.is_empty() && args.len() == type_params.len() {
            for ((name, _), arg) in type_params.iter().zip(args) {
                mapping.insert(name.clone(), arg.clone());
            }
        }
    }
    if current == target {
        return Some(mapping);
    }
    let mut parents = Vec::new();
    if let Some(sig) = signature {
        parents.push(resolve_type(&sig.super_type, &mapping));
        for interface in &sig.interfaces {
            parents.push(resolve_type(interface, &mapping));
        }
    } else if let Some(file) = vm.classes.file(current) {
        if !file.super_name.is_empty() && file.super_name != "java/lang/Object" {
            parents.push(JType::class(&file.super_name));
        }
        if let Some(interfaces) = vm.classes.interfaces(current) {
            for interface in interfaces {
                parents.push(JType::class(interface));
            }
        }
    }
    for parent in parents {
        let parent_name = parent.raw_name();
        if parent_name == current {
            continue;
        }
        if let Some(found) = find_type_mapping(vm, target, &parent_name, &parent, depth + 1) {
            return Some(found);
        }
    }
    None
}

fn class_type_mapping(vm: &Vm, target: &str, context: &JType) -> HashMap<String, JType> {
    let current = context.raw_name();
    find_type_mapping(vm, target, &current, context, 0).unwrap_or_default()
}

fn type_to_value(vm: &mut Vm, ty: &JType) -> Result<Value> {
    match ty {
        JType::Primitive(c) => {
            let name = match c {
                'Z' => "boolean",
                'B' => "byte",
                'S' => "short",
                'C' => "char",
                'I' => "int",
                'J' => "long",
                'F' => "float",
                'D' => "double",
                'V' => "void",
                _ => "java/lang/Object",
            };
            vm.intern("java/lang/Class", name)
        }
        JType::Class { name, args, owner } if args.is_empty() && owner.is_none() => {
            vm.intern("java/lang/Class", name)
        }
        JType::Class { name, args, owner } => {
            let object = vm.alloc(PARAMETERIZED_TYPE_IMPL)?;
            let text = vm.string(&ty.signature())?;
            vm.set(object, "#type_text", text)?;
            let raw = vm.intern("java/lang/Class", name)?;
            vm.set(object, "#raw", raw)?;
            let mut values = Vec::new();
            for arg in args {
                values.push(type_to_value(vm, arg)?);
            }
            let args_value = vm.sequence("[Ljava/lang/reflect/Type;", &values)?;
            vm.set(object, "#args", args_value)?;
            let owner_value = match owner {
                Some(owner) => type_to_value(vm, owner)?,
                None => Null,
            };
            vm.set(object, "#owner", owner_value)?;
            Ok(object)
        }
        JType::Array(inner) => {
            let object = vm.alloc(GENERIC_ARRAY_TYPE_IMPL)?;
            let text = vm.string(&ty.signature())?;
            vm.set(object, "#type_text", text)?;
            let component = type_to_value(vm, inner)?;
            vm.set(object, "#component", component)?;
            Ok(object)
        }
        JType::Var(name) => {
            let object = vm.alloc(TYPE_VARIABLE)?;
            let text = vm.string(&ty.signature())?;
            vm.set(object, "#type_text", text)?;
            let name_value = vm.string(name)?;
            vm.set(object, "#name", name_value)?;
            let object_class = vm.intern("java/lang/Class", "java/lang/Object")?;
            let bounds = vm.sequence("[Ljava/lang/reflect/Type;", &[object_class])?;
            vm.set(object, "#bounds", bounds)?;
            Ok(object)
        }
        JType::Wildcard { upper, lower } => {
            let object = vm.alloc(WILDCARD_TYPE_IMPL)?;
            let text = vm.string(&ty.signature())?;
            vm.set(object, "#type_text", text)?;
            let upper_value = match upper {
                Some(upper) => type_to_value(vm, upper)?,
                None => vm.intern("java/lang/Class", "java/lang/Object")?,
            };
            let upper_array = vm.sequence("[Ljava/lang/reflect/Type;", &[upper_value])?;
            vm.set(object, "#upper", upper_array)?;
            let mut lower_values = Vec::new();
            if let Some(lower) = lower {
                lower_values.push(type_to_value(vm, lower)?);
            }
            let lower_array = vm.sequence("[Ljava/lang/reflect/Type;", &lower_values)?;
            vm.set(object, "#lower", lower_array)?;
            Ok(object)
        }
    }
}

fn type_from_value(vm: &mut Vm, value: Value) -> Result<JType> {
    if value == Null {
        return Err(vm.exception("java/lang/NullPointerException"));
    }
    let class = vm.kind(value)?.to_owned();
    if class != TYPE_TOKEN
        && vm.obj(value)?.get("#type").is_some()
        && vm.obj(value)?.get("#type_text").is_some()
    {
        if let Some(text) = vm.obj(value)?.get("#type_text") {
            if text != Null {
                return parse_type_text(vm.text(text)?);
            }
        }
    }
    match class.as_str() {
        "java/lang/Class" => Ok(type_from_class_name(vm.text(value)?)),
        TYPE_TOKEN => {
            if let Some(text) = vm.obj(value)?.get("#type_text") {
                if text != Null {
                    return parse_type_text(vm.text(text)?);
                }
            }
            if let Some(inner) = vm.obj(value)?.get("#type") {
                return type_from_value(vm, inner);
            }
            Err("invalid TypeToken".into())
        }
        PARAMETERIZED_TYPE_IMPL | PARAMETERIZED_TYPE => {
            if let Some(text) = vm.obj(value)?.get("#type_text") {
                if text != Null {
                    return parse_type_text(vm.text(text)?);
                }
            }
            let raw = vm.obj(value)?.get("#raw").unwrap_or(Null);
            if raw == Null {
                return Err("invalid parameterized type".into());
            }
            let name = type_from_value(vm, raw)?.raw_name();
            let args_value = vm.obj(value)?.get("#args").unwrap_or(Null);
            let mut args = Vec::new();
            if args_value != Null {
                let elements = vm.obj(args_value)?.elements.clone();
                for element in elements {
                    args.push(type_from_value(vm, element)?);
                }
            }
            let owner_value = vm.obj(value)?.get("#owner").unwrap_or(Null);
            let owner = if owner_value == Null {
                None
            } else {
                Some(Box::new(type_from_value(vm, owner_value)?))
            };
            Ok(JType::Class { name, args, owner })
        }
        GENERIC_ARRAY_TYPE_IMPL | GENERIC_ARRAY_TYPE => {
            if let Some(text) = vm.obj(value)?.get("#type_text") {
                if text != Null {
                    return parse_type_text(vm.text(text)?);
                }
            }
            let component = vm.obj(value)?.get("#component").unwrap_or(Null);
            if component == Null {
                return Err("invalid generic array type".into());
            }
            Ok(JType::Array(Box::new(type_from_value(vm, component)?)))
        }
        WILDCARD_TYPE_IMPL | WILDCARD_TYPE => {
            if let Some(text) = vm.obj(value)?.get("#type_text") {
                if text != Null {
                    return parse_type_text(vm.text(text)?);
                }
            }
            let upper = vm.obj(value)?.get("#upper").unwrap_or(Null);
            let lower = vm.obj(value)?.get("#lower").unwrap_or(Null);
            let mut upper_type = None;
            if upper != Null {
                if let Some(first) = vm.obj(upper)?.elements.first().copied() {
                    upper_type = Some(Box::new(type_from_value(vm, first)?));
                }
            }
            let mut lower_type = None;
            if lower != Null {
                if let Some(first) = vm.obj(lower)?.elements.first().copied() {
                    lower_type = Some(Box::new(type_from_value(vm, first)?));
                }
            }
            Ok(JType::Wildcard {
                upper: upper_type,
                lower: lower_type,
            })
        }
        TYPE_VARIABLE => {
            if let Some(text) = vm.obj(value)?.get("#type_text") {
                if text != Null {
                    return parse_type_text(vm.text(text)?);
                }
            }
            let name = vm.obj(value)?.get("#name").unwrap_or(Null);
            if name == Null {
                return Err("invalid type variable".into());
            }
            Ok(JType::Var(vm.text(name)?.to_owned()))
        }
        "java/lang/String" => parse_type_text(vm.text(value)?),
        _ => Err(Error::new(format!("unsupported type: {class}"))),
    }
}

fn type_token_new(vm: &mut Vm, ty: &JType) -> Result<Value> {
    let token = vm.alloc(TYPE_TOKEN)?;
    let type_value = type_to_value(vm, ty)?;
    vm.set(token, "#type", type_value)?;
    let text = vm.string(&ty.signature())?;
    vm.set(token, "#type_text", text)?;
    Ok(token)
}

fn type_token_type(vm: &mut Vm, value: Value) -> Result<JType> {
    if value == Null {
        return Err(vm.exception("java/lang/NullPointerException"));
    }
    if vm.kind(value)? == TYPE_TOKEN
        || (vm.obj(value)?.get("#type").is_some() && vm.obj(value)?.get("#type_text").is_some())
    {
        if let Some(text) = vm.obj(value)?.get("#type_text") {
            if text != Null {
                return parse_type_text(vm.text(text)?);
            }
        }
        let inner = vm.obj(value)?.get("#type").unwrap_or(Null);
        return type_from_value(vm, inner);
    }
    type_from_value(vm, value)
}

fn type_token_raw_class(vm: &mut Vm, ty: &JType) -> Result<Value> {
    let name = ty.raw_class_name();
    vm.intern("java/lang/Class", &name)
}

fn type_token_assignable(h: &Host, vm: &Vm, target: &JType, source: &JType) -> bool {
    let target_name = target.raw_class_name();
    let source_name = source.raw_class_name();
    vm.is_assignable(h, &source_name, &target_name)
}

fn type_token_from_anonymous(vm: &mut Vm, object: Value) -> Result<JType> {
    let class = vm.kind(object)?.to_owned();
    if let Some(signature) = vm.classes.class_signature(&class) {
        if let Ok(sig) = parse_class_signature(signature) {
            if let JType::Class { name, args, .. } = &sig.super_type {
                if name == TYPE_TOKEN {
                    if let Some(arg) = args.first() {
                        return Ok(arg.clone());
                    }
                }
            }
        }
    }
    Ok(JType::object())
}

fn field_meta(vm: &Vm, class: &str, index: usize) -> Option<FieldMeta> {
    let file = vm.classes.file(class)?;
    let field = file.fields.get(index)?;
    Some(FieldMeta {
        declaring: class.to_owned(),
        name: field.name.clone(),
        access: field.access,
        descriptor: field.descriptor.clone(),
        signature: vm.classes.field_signature(class, index).map(str::to_owned),
        annotations: vm
            .classes
            .field_annotations(class, index)
            .unwrap_or_default()
            .to_vec(),
    })
}

#[derive(Clone)]
struct FieldMeta {
    declaring: String,
    name: String,
    access: u16,
    descriptor: String,
    signature: Option<String>,
    annotations: Vec<Annotation>,
}

impl FieldMeta {
    fn ty(&self, vm: &Vm, context: &JType) -> JType {
        let ty = self
            .signature
            .as_deref()
            .and_then(|sig| parse_field_signature(sig).ok())
            .unwrap_or_else(|| descriptor_type(&self.descriptor).unwrap_or_else(|_| JType::object()));
        let mapping = class_type_mapping(vm, &self.declaring, context);
        resolve_type(&ty, &mapping)
    }
    fn annotation(&self, kind: &str) -> Option<&Annotation> {
        self.annotations
            .iter()
            .find(|annotation| class_name(&annotation.kind) == kind)
    }
}

fn class_fields_meta(vm: &Vm, class: &str) -> Vec<FieldMeta> {
    let mut out = Vec::new();
    let mut current = class.to_owned();
    for _ in 0..32 {
        let Some(file) = vm.classes.file(&current) else {
            break;
        };
        for (index, field) in file.fields.iter().enumerate() {
            if out.iter().any(|meta: &FieldMeta| meta.name == field.name) {
                continue;
            }
            if let Some(meta) = field_meta(vm, &current, index) {
                out.push(meta);
            }
        }
        if file.super_name.is_empty() || file.super_name == "java/lang/Object" {
            break;
        }
        current = file.super_name.clone();
    }
    out
}

fn annotation_value_string(annotation: &Annotation, key: &str) -> Option<String> {
    match annotation.raw.get(key) {
        Some(AnnotationValue::String(s)) => Some(s.clone()),
        Some(AnnotationValue::Class(s)) => Some(class_name(s).to_owned()),
        _ => None,
    }
}

fn annotation_value_bool(annotation: &Annotation, key: &str, default: bool) -> bool {
    match annotation.raw.get(key) {
        Some(AnnotationValue::Boolean(b)) => *b,
        _ => default,
    }
}

fn annotation_value_double(annotation: &Annotation, key: &str) -> Option<f64> {
    match annotation.raw.get(key) {
        Some(AnnotationValue::Double(v)) => Some(*v),
        Some(AnnotationValue::Float(v)) => Some(f64::from(*v)),
        Some(AnnotationValue::Int(v)) => Some(f64::from(*v)),
        Some(AnnotationValue::Long(v)) => Some(*v as f64),
        _ => None,
    }
}

fn annotation_value_strings(annotation: &Annotation, key: &str) -> Vec<String> {
    fn collect(value: &AnnotationValue, out: &mut Vec<String>) {
        match value {
            AnnotationValue::String(s) => out.push(s.clone()),
            AnnotationValue::Array(values) => {
                for value in values {
                    collect(value, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    if let Some(value) = annotation.raw.get(key) {
        collect(value, &mut out);
    }
    out
}

fn annotation_value_class(annotation: &Annotation, key: &str) -> Option<String> {
    match annotation.raw.get(key) {
        Some(AnnotationValue::Class(desc)) => Some(class_name(desc).to_owned()),
        Some(AnnotationValue::String(s)) => Some(class_name(s).to_owned()),
        _ => None,
    }
}

fn class_annotation(vm: &Vm, class: &str, kind: &str) -> Option<Annotation> {
    vm.classes
        .class_annotations(class)
        .unwrap_or_default()
        .iter()
        .find(|annotation| class_name(&annotation.kind) == kind)
        .cloned()
}

fn annotation_value_to_vm(vm: &mut Vm, value: &AnnotationValue) -> Result<Value> {
    Ok(match value {
        AnnotationValue::String(s) => vm.string(s)?,
        AnnotationValue::Boolean(b) => I(*b as i32),
        AnnotationValue::Byte(v) => I(i32::from(*v)),
        AnnotationValue::Short(v) => I(i32::from(*v)),
        AnnotationValue::Char(v) => I(i32::from(*v)),
        AnnotationValue::Int(v) => I(*v),
        AnnotationValue::Long(v) => J(*v),
        AnnotationValue::Float(v) => F(*v),
        AnnotationValue::Double(v) => D(*v),
        AnnotationValue::Class(desc) => vm.intern("java/lang/Class", class_name(desc))?,
        AnnotationValue::Enum { kind, name } => vm.intern(class_name(kind), name)?,
        AnnotationValue::Array(values) => {
            let mut out = Vec::new();
            for value in values {
                out.push(annotation_value_to_vm(vm, value)?);
            }
            let class = if out.is_empty() {
                "[Ljava/lang/Object;"
            } else if out.iter().all(|v| vm.kind(*v).ok() == Some("java/lang/String")) {
                "[Ljava/lang/String;"
            } else if out.iter().all(|v| vm.kind(*v).ok() == Some("java/lang/Class")) {
                "[Ljava/lang/Class;"
            } else {
                "[Ljava/lang/Object;"
            };
            vm.sequence(class, &out)?
        }
        AnnotationValue::Annotation(nested) => annotation_object_value(vm, nested)?,
    })
}
fn annotation_object_value(vm: &mut Vm, annotation: &Annotation) -> Result<Value> {
    let class = class_name(&annotation.kind).to_owned();
    let object = vm.alloc(&class)?;
    let kind = vm.string(&annotation.kind)?;
    vm.set(object, "#kind", kind)?;
    for (key, value) in &annotation.raw {
        let value = annotation_value_to_vm(vm, value)?;
        vm.set(object, key, value)?;
    }
    Ok(object)
}

fn separate_camel_case(name: &str, separator: char) -> String {
    let mut out = String::new();
    for (index, c) in name.chars().enumerate() {
        if index > 0 && c.is_uppercase() {
            out.push(separator);
        }
        out.push(c);
    }
    out
}

fn upper_case_first_letter(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if first.is_lowercase() => {
            let mut out = first.to_uppercase().collect::<String>();
            out.push_str(chars.as_str());
            out
        }
        Some(_) => name.to_owned(),
        None => String::new(),
    }
}

fn apply_field_naming_policy(policy: &str, name: &str) -> String {
    match policy {
        "UPPER_CAMEL_CASE" => upper_case_first_letter(name),
        "UPPER_CAMEL_CASE_WITH_SPACES" => {
            upper_case_first_letter(&separate_camel_case(name, ' '))
        }
        "UPPER_CASE_WITH_UNDERSCORES" => {
            separate_camel_case(name, '_').to_ascii_uppercase()
        }
        "LOWER_CASE_WITH_UNDERSCORES" => {
            separate_camel_case(name, '_').to_ascii_lowercase()
        }
        "LOWER_CASE_WITH_DASHES" => separate_camel_case(name, '-').to_ascii_lowercase(),
        "LOWER_CASE_WITH_DOTS" => separate_camel_case(name, '.').to_ascii_lowercase(),
        _ => name.to_owned(),
    }
}

fn java_modifiers_string(modifiers: i32) -> String {
    let flags = [
        (0x0001, "public"),
        (0x0004, "protected"),
        (0x0002, "private"),
        (0x0400, "abstract"),
        (0x0008, "static"),
        (0x0010, "final"),
        (0x0080, "transient"),
        (0x0040, "volatile"),
        (0x0020, "synchronized"),
        (0x0100, "native"),
        (0x0800, "strictfp"),
    ];
    let mut out = Vec::new();
    for (bit, name) in flags {
        if modifiers & bit != 0 {
            out.push(name);
        }
    }
    out.join(" ")
}

fn java_type_class_name(ty: &JType) -> String {
    match ty {
        JType::Primitive(c) => match c {
            'Z' => "boolean",
            'B' => "byte",
            'S' => "short",
            'C' => "char",
            'I' => "int",
            'J' => "long",
            'F' => "float",
            'D' => "double",
            'V' => "void",
            _ => "java.lang.Object",
        }
        .to_owned(),
        JType::Class { name, .. } => name.replace('/', "."),
        JType::Array(inner) => match inner.as_ref() {
            JType::Primitive(c) => format!("[{}", c),
            JType::Class { name, .. } => format!("[L{};", name.replace('/', ".")),
            other => format!("[{}", java_type_class_name(other)),
        },
        JType::Var(_) | JType::Wildcard { .. } => "java.lang.Object".into(),
    }
}

fn field_object_name(vm: &mut Vm, field: Value) -> Result<String> {
    if field == Null {
        return Err(vm.exception("java/lang/NullPointerException"));
    }
    let name = vm.obj(field)?.get("#name").unwrap_or(Null);
    if name == Null {
        return Err("invalid field".into());
    }
    Ok(vm.text(name)?.to_owned())
}

fn field_object_type(vm: &mut Vm, field: Value) -> Result<JType> {
    if field == Null {
        return Err(vm.exception("java/lang/NullPointerException"));
    }
    if let Some(signature) = vm.obj(field)?.get("#signature") {
        if signature != Null {
            if let Ok(ty) = parse_field_signature(vm.text(signature)?) {
                return Ok(ty);
            }
        }
    }
    let descriptor = vm
        .obj(field)?
        .get("#descriptor")
        .map(|v| vm.text(v).map(str::to_owned))
        .transpose()?
        .unwrap_or_else(|| "Ljava/lang/Object;".into());
    descriptor_type(&descriptor)
}

fn field_object_annotations(vm: &Vm, field: Value) -> Result<Vec<Value>> {
    let annotations = vm.obj(field)?.get("#annotations").unwrap_or(Null);
    if annotations == Null {
        return Ok(Vec::new());
    }
    Ok(vm.obj(annotations)?.elements.clone())
}

fn annotation_field(vm: &Vm, annotation: Value, key: &str) -> Result<Value> {
    Ok(vm.obj(annotation)?.get(key).unwrap_or(Null))
}

fn annotation_string_array(vm: &mut Vm, annotation: Value, key: &str) -> Result<Value> {
    let value = annotation_field(vm, annotation, key)?;
    if value == Null {
        return vm.sequence("[Ljava/lang/String;", &[]);
    }
    if vm.kind(value)? == "[Ljava/lang/String;" {
        return Ok(value);
    }
    let mut out = Vec::new();
    if vm.kind(value)?.starts_with('[') {
        for item in &vm.obj(value)?.elements {
            out.push(*item);
        }
    } else {
        out.push(value);
    }
    vm.sequence("[Ljava/lang/String;", &out)
}

fn field_attributes_object(vm: &mut Vm, field: Value) -> Result<Value> {
    if field == Null {
        return Err(vm.exception("java/lang/NullPointerException"));
    }
    let attributes = vm.alloc(FIELD_ATTRIBUTES)?;
    vm.set(attributes, "#field", field)?;
    Ok(attributes)
}

fn binding_gson(
    h: &mut Host,
    vm: &mut Vm,
    m: &Method,
    o: Value,
    a: &[Value],
) -> Result<Option<Value>> {
    let c = m.owner.as_str();
    let n = m.name.as_str();
    let v = match (c, n, a) {
        (TYPE_TOKEN, "<init>", []) => {
            let ty = type_token_from_anonymous(vm, o)?;
            let type_value = type_to_value(vm, &ty)?;
            vm.set(o, "#type", type_value)?;
            let text = vm.string(&ty.signature())?;
            vm.set(o, "#type_text", text)?;
            Void
        }
        (TYPE_TOKEN, "get", [value]) => {
            if vm.kind(*value).ok() == Some(TYPE_TOKEN) {
                *value
            } else {
                let ty = type_from_value(vm, *value)?;
                type_token_new(vm, &ty)?
            }
        }
        (TYPE_TOKEN, "getParameterized", [raw, args]) => {
            let raw_ty = type_from_value(vm, *raw)?;
            let name = raw_ty.raw_name();
            let mut type_args = Vec::new();
            if *args != Null {
                let elements = vm.obj(*args)?.elements.clone();
                for element in elements {
                    type_args.push(type_from_value(vm, element)?);
                }
            }
            let ty = JType::Class {
                name,
                args: type_args,
                owner: None,
            };
            type_token_new(vm, &ty)?
        }
        (TYPE_TOKEN, "getArray", [component]) => {
            let component = type_from_value(vm, *component)?;
            let ty = JType::Array(Box::new(component));
            type_token_new(vm, &ty)?
        }
        (TYPE_TOKEN, "getRawType", []) => {
            let ty = type_token_type(vm, o)?;
            type_token_raw_class(vm, &ty)?
        }
        (TYPE_TOKEN, "getType", []) => vm.obj(o)?.get("#type").unwrap_or(Null),
        (TYPE_TOKEN, "isAssignableFrom", [other]) => {
            let target = type_token_type(vm, o)?;
            let source = if vm.kind(*other).ok() == Some("java/lang/Class") {
                type_from_class_name(vm.text(*other)?)
            } else {
                type_token_type(vm, *other)?
            };
            I(type_token_assignable(h, vm, &target, &source) as i32)
        }
        (TYPE_TOKEN, "hashCode", []) => {
            let ty = type_token_type(vm, o)?;
            I(java_string_hash(&ty.signature()))
        }
        (TYPE_TOKEN, "equals", [other]) => {
            let left = type_token_type(vm, o)?;
            let right = if *other == Null {
                JType::object()
            } else if vm.kind(*other).ok() == Some(TYPE_TOKEN) {
                type_token_type(vm, *other)?
            } else {
                type_from_value(vm, *other)?
            };
            I((left.signature() == right.signature()) as i32)
        }
        (TYPE_TOKEN, "toString", []) => {
            let ty = type_token_type(vm, o)?;
            vm.string(&ty.display())?
        }
        (PARAMETERIZED_TYPE_IMPL | PARAMETERIZED_TYPE, "getRawType", []) => {
            let ty = type_from_value(vm, o)?;
            type_token_raw_class(vm, &ty)?
        }
        (PARAMETERIZED_TYPE_IMPL | PARAMETERIZED_TYPE, "getActualTypeArguments", []) => {
            let ty = type_from_value(vm, o)?;
            let args = match ty {
                JType::Class { args, .. } => args,
                _ => Vec::new(),
            };
            let mut values = Vec::new();
            for arg in &args {
                values.push(type_to_value(vm, arg)?);
            }
            vm.sequence("[Ljava/lang/reflect/Type;", &values)?
        }
        (PARAMETERIZED_TYPE_IMPL | PARAMETERIZED_TYPE, "getOwnerType", []) => {
            let ty = type_from_value(vm, o)?;
            match ty {
                JType::Class { owner: Some(owner), .. } => type_to_value(vm, &owner)?,
                _ => Null,
            }
        }
        (PARAMETERIZED_TYPE_IMPL | PARAMETERIZED_TYPE, "getTypeName" | "toString", []) => {
            let ty = type_from_value(vm, o)?;
            vm.string(&ty.display())?
        }
        ("java/lang/reflect/Type", "getTypeName", []) => {
            let ty = type_from_value(vm, o)?;
            vm.string(&ty.display())?
        }
        (PARAMETERIZED_TYPE_IMPL | PARAMETERIZED_TYPE, "equals", [other]) => {
            let left = type_from_value(vm, o)?;
            let right = type_from_value(vm, *other)?;
            I((left.signature() == right.signature()) as i32)
        }
        (PARAMETERIZED_TYPE_IMPL | PARAMETERIZED_TYPE, "hashCode", []) => {
            let ty = type_from_value(vm, o)?;
            I(java_string_hash(&ty.signature()))
        }
        (GENERIC_ARRAY_TYPE_IMPL | GENERIC_ARRAY_TYPE, "getGenericComponentType", []) => {
            let ty = type_from_value(vm, o)?;
            match ty {
                JType::Array(inner) => type_to_value(vm, &inner)?,
                _ => Null,
            }
        }
        (GENERIC_ARRAY_TYPE_IMPL | GENERIC_ARRAY_TYPE, "getTypeName" | "toString", []) => {
            let ty = type_from_value(vm, o)?;
            vm.string(&ty.display())?
        }
        (GENERIC_ARRAY_TYPE_IMPL | GENERIC_ARRAY_TYPE, "equals", [other]) => {
            let left = type_from_value(vm, o)?;
            let right = type_from_value(vm, *other)?;
            I((left.signature() == right.signature()) as i32)
        }
        (GENERIC_ARRAY_TYPE_IMPL | GENERIC_ARRAY_TYPE, "hashCode", []) => {
            let ty = type_from_value(vm, o)?;
            I(java_string_hash(&ty.signature()))
        }
        (WILDCARD_TYPE_IMPL | WILDCARD_TYPE, "getUpperBounds", []) => {
            let ty = type_from_value(vm, o)?;
            let upper = match ty {
                JType::Wildcard { upper: Some(upper), .. } => *upper,
                _ => JType::object(),
            };
            let value = type_to_value(vm, &upper)?;
            vm.sequence("[Ljava/lang/reflect/Type;", &[value])?
        }
        (WILDCARD_TYPE_IMPL | WILDCARD_TYPE, "getLowerBounds", []) => {
            let ty = type_from_value(vm, o)?;
            let mut values = Vec::new();
            if let JType::Wildcard { lower: Some(lower), .. } = ty {
                values.push(type_to_value(vm, &lower)?);
            }
            vm.sequence("[Ljava/lang/reflect/Type;", &values)?
        }
        (WILDCARD_TYPE_IMPL | WILDCARD_TYPE, "getTypeName" | "toString", []) => {
            let ty = type_from_value(vm, o)?;
            vm.string(&ty.display())?
        }
        (WILDCARD_TYPE_IMPL | WILDCARD_TYPE, "equals", [other]) => {
            let left = type_from_value(vm, o)?;
            let right = type_from_value(vm, *other)?;
            I((left.signature() == right.signature()) as i32)
        }
        (WILDCARD_TYPE_IMPL | WILDCARD_TYPE, "hashCode", []) => {
            let ty = type_from_value(vm, o)?;
            I(java_string_hash(&ty.signature()))
        }
        (TYPE_VARIABLE, "getName", []) => vm.obj(o)?.get("#name").unwrap_or(Null),
        (TYPE_VARIABLE, "getBounds", []) => vm.obj(o)?.get("#bounds").unwrap_or(Null),
        (TYPE_VARIABLE, "getGenericDeclaration", []) => Null,
        (TYPE_VARIABLE, "getTypeName" | "toString", []) => {
            let ty = type_from_value(vm, o)?;
            vm.string(&ty.display())?
        }
        (TYPE_VARIABLE, "equals", [other]) => {
            let left = type_from_value(vm, o)?;
            let right = type_from_value(vm, *other)?;
            I((left.signature() == right.signature()) as i32)
        }
        (TYPE_VARIABLE, "hashCode", []) => {
            let ty = type_from_value(vm, o)?;
            I(java_string_hash(&ty.signature()))
        }
        ("java/lang/Class", "getGenericSuperclass", []) => {
            let class = vm.text(o)?.to_owned();
            if vm.classes.class_access(&class).is_some_and(|access| access & 0x200 != 0) {
                Null
            } else if let Some(signature) = vm.classes.class_signature(&class) {
                if let Ok(sig) = parse_class_signature(signature) {
                    if sig.super_type.raw_name() == "java/lang/Object" {
                        vm.intern("java/lang/Class", "java/lang/Object")?
                    } else {
                        type_to_value(vm, &sig.super_type)?
                    }
                } else {
                    Null
                }
            } else if let Some(super_name) = vm.classes.file(&class).map(|file| file.super_name.clone()) {
                if super_name.is_empty() {
                    Null
                } else {
                    vm.intern("java/lang/Class", &super_name)?
                }
            } else {
                Null
            }
        }
        ("java/lang/Class", "getGenericInterfaces", []) => {
            let class = vm.text(o)?.to_owned();
            let mut values = Vec::new();
            if let Some(signature) = vm.classes.class_signature(&class) {
                if let Ok(sig) = parse_class_signature(signature) {
                    for interface in &sig.interfaces {
                        values.push(type_to_value(vm, interface)?);
                    }
                }
            } else if let Some(interfaces) = vm.classes.interfaces(&class).map(|v| v.to_vec()) {
                for interface in interfaces {
                    values.push(vm.intern("java/lang/Class", &interface)?);
                }
            }
            vm.sequence("[Ljava/lang/reflect/Type;", &values)?
        }
        ("java/lang/Class", "getTypeParameters", []) => {
            let class = vm.text(o)?.to_owned();
            let mut values = Vec::new();
            if let Some(signature) = vm.classes.class_signature(&class) {
                if let Ok(sig) = parse_class_signature(signature) {
                    for (name, bounds) in sig.type_params {
                        let object = vm.alloc(TYPE_VARIABLE)?;
                        let text = vm.string(&name)?;
                        vm.set(object, "#name", text)?;
                        let mut bound_values = Vec::new();
                        for bound in &bounds {
                            bound_values.push(type_to_value(vm, bound)?);
                        }
                        if bound_values.is_empty() {
                            bound_values.push(vm.intern("java/lang/Class", "java/lang/Object")?);
                        }
                        let bounds_value = vm.sequence("[Ljava/lang/reflect/Type;", &bound_values)?;
                        vm.set(object, "#bounds", bounds_value)?;
                        values.push(object);
                    }
                }
            }
            vm.sequence("[Ljava/lang/reflect/TypeVariable;", &values)?
        }
        ("java/lang/reflect/Field", "getGenericType" | "getAnnotatedType", []) => {
            let ty = field_object_type(vm, o)?;
            type_to_value(vm, &ty)?
        }
        (FIELD_ATTRIBUTES, "<init>", [field]) => {
            let attributes = field_attributes_object(vm, *field)?;
            let field_ref = vm.obj(attributes)?.get("#field").unwrap_or(Null);
            vm.set(o, "#field", field_ref)?;
            Void
        }
        (FIELD_ATTRIBUTES, "getDeclaringClass", []) => {
            let field = vm.obj(o)?.get("#field").unwrap_or(Null);
            if field == Null {
                Null
            } else {
                vm.obj(field)?.get("#declaringClass").unwrap_or(Null)
            }
        }
        (FIELD_ATTRIBUTES, "getName", []) => {
            let field = vm.obj(o)?.get("#field").unwrap_or(Null);
            if field == Null {
                Null
            } else {
                vm.obj(field)?.get("#name").unwrap_or(Null)
            }
        }
        (FIELD_ATTRIBUTES, "getDeclaredType", []) => {
            let field = vm.obj(o)?.get("#field").unwrap_or(Null);
            let ty = field_object_type(vm, field)?;
            type_to_value(vm, &ty)?
        }
        (FIELD_ATTRIBUTES, "getDeclaredClass", []) => {
            let field = vm.obj(o)?.get("#field").unwrap_or(Null);
            let ty = field_object_type(vm, field)?;
            type_token_raw_class(vm, &ty)?
        }
        (FIELD_ATTRIBUTES, "getAnnotation", [annotation_class]) => {
            let field = vm.obj(o)?.get("#field").unwrap_or(Null);
            let wanted = vm.text(*annotation_class)?.to_owned();
            let annotations = field_object_annotations(vm, field)?;
            annotations
                .into_iter()
                .find(|annotation| vm.kind(*annotation).ok() == Some(wanted.as_str()))
                .unwrap_or(Null)
        }
        (FIELD_ATTRIBUTES, "getAnnotations", []) => {
            let field = vm.obj(o)?.get("#field").unwrap_or(Null);
            let annotations = field_object_annotations(vm, field)?;
            vm.sequence("java/util/ArrayList", &annotations)?
        }
        (FIELD_ATTRIBUTES, "hasModifier", [I(modifier)]) => {
            let field = vm.obj(o)?.get("#field").unwrap_or(Null);
            let modifiers = if field == Null {
                0
            } else {
                vm.obj(field)?.get("#modifiers").unwrap_or(I(0)).int()?
            };
            I(((modifiers & modifier) != 0) as i32)
        }
        (FIELD_ATTRIBUTES, "toString", []) => {
            let field = vm.obj(o)?.get("#field").unwrap_or(Null);
            if field == Null {
                vm.string("")?
            } else {
                let name = field_object_name(vm, field)?;
                let modifiers = vm.obj(field)?.get("#modifiers").unwrap_or(I(0)).int()?;
                let ty = field_object_type(vm, field)?;
                let declaring = vm
                    .obj(field)?
                    .get("#declaringClass")
                    .map(|v| vm.text(v).map(str::to_owned))
                    .transpose()?
                    .unwrap_or_default();
                let declaring = declaring.replace('/', ".");
                let modifier_text = java_modifiers_string(modifiers);
                let type_name = java_type_class_name(&ty);
                let text = if modifier_text.is_empty() {
                    format!("{type_name} {declaring}.{name}")
                } else {
                    format!("{modifier_text} {type_name} {declaring}.{name}")
                };
                vm.string(&text)?
            }
        }
        (FIELD_NAMING_POLICY, "translateName", [field]) => {
            let name = field_object_name(vm, *field)?;
            let policy = vm.text(o)?.to_owned();
            let translated = apply_field_naming_policy(&policy, &name);
            vm.string(&translated)?
        }
        (FIELD_NAMING_POLICY, "alternateNames", [_]) => vm.sequence("java/util/List", &[])?,
        (FIELD_NAMING_STRATEGY, "alternateNames", [_]) => vm.sequence("java/util/List", &[])?,
        (LONG_SERIALIZATION_POLICY, "serialize", [value]) => {
            let number = if *value == Null {
                0
            } else if let Ref(_) = value {
                vm.obj(*value)?.get("#value").unwrap_or(J(0)).long()?
            } else {
                value.long()?
            };
            let policy = vm.text(o)?.to_owned();
            let json = if policy == "STRING" {
                Json::String(number.to_string())
            } else {
                Json::Number(number.into())
            };
            json_vm(vm, &json)?
        }
        (TO_NUMBER_POLICY, "readNumber", [reader]) => {
            let policy = vm.text(o)?.to_owned();
            let text = reader_next_number_text(vm, *reader)?;
            match policy.as_str() {
                "DOUBLE" => {
                    let value = text.parse::<f64>().map_err(|_| vm.exception(JSON_SYNTAX_EXCEPTION))?;
                    boxed_value(vm, "java/lang/Double", D(value))?
                }
                "LAZILY_PARSED_NUMBER" => {
                    let number = vm.named(LAZILY_PARSED_NUMBER, &text)?;
                    let text_value = vm.string(&text)?;
                    vm.set(number, "#value", text_value)?;
                    number
                }
                "LONG_OR_DOUBLE" => {
                    if let Ok(value) = text.parse::<i64>() {
                        boxed_value(vm, "java/lang/Long", J(value))?
                    } else {
                        let value = text.parse::<f64>().map_err(|_| vm.exception(JSON_SYNTAX_EXCEPTION))?;
                        boxed_value(vm, "java/lang/Double", D(value))?
                    }
                }
                "BIG_DECIMAL" => {
                    let number = vm.named("java/math/BigDecimal", &text)?;
                    let text_value = vm.string(&text)?;
                    vm.set(number, "#value", text_value)?;
                    number
                }
                _ => return Err("unknown number policy".into()),
            }
        }
        (SERIALIZED_NAME, "value", []) => annotation_field(vm, o, "value")?,
        (SERIALIZED_NAME, "alternate", []) => annotation_string_array(vm, o, "alternate")?,
        (EXPOSE, "serialize", []) => annotation_field(vm, o, "serialize")?,
        (EXPOSE, "deserialize", []) => annotation_field(vm, o, "deserialize")?,
        (SINCE, "value", []) => annotation_field(vm, o, "value")?,
        (UNTIL, "value", []) => annotation_field(vm, o, "value")?,
        (JSON_ADAPTER, "value", []) => annotation_field(vm, o, "value")?,
        (JSON_ADAPTER, "nullSafe", []) => annotation_field(vm, o, "nullSafe")?,
        (SERIALIZED_NAME | EXPOSE | SINCE | UNTIL | JSON_ADAPTER, "annotationType", []) => {
            vm.intern("java/lang/Class", c)?
        }
        (SERIALIZED_NAME | EXPOSE | SINCE | UNTIL | JSON_ADAPTER, "toString", []) => {
            vm.string(&format!("@{}", c.replace('/', ".")))?
        }
        _ => return binding_gson_extra(h, vm, m, o, a),
    };
    Ok(Some(v))
}

// ---------------------------------------------------------------------------
// Gson configuration, guest invocation and reflective field helpers.
// ---------------------------------------------------------------------------

fn quote_json(text: &str, html_safe: bool) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            '<' | '>' | '&' | '=' | '\'' if html_safe => {
                out.push_str(&format!("\\u{:04x}", c as u32))
            }
            '\u{2028}' | '\u{2029}' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn list_get(vm: &Vm, object: Value, key: &str) -> Vec<Value> {
    let Some(value) = vm.obj(object).ok().and_then(|obj| obj.get(key)) else {
        return Vec::new();
    };
    if value == Null {
        return Vec::new();
    }
    vm.obj(value)
        .map(|obj| obj.elements.clone())
        .unwrap_or_default()
}

fn list_set(vm: &mut Vm, object: Value, key: &str, values: &[Value]) -> Result<()> {
    let list = vm.sequence("java/util/ArrayList", values)?;
    vm.set(object, key, list)
}

fn list_push(vm: &mut Vm, object: Value, key: &str, value: Value) -> Result<()> {
    let mut values = list_get(vm, object, key);
    values.push(value);
    list_set(vm, object, key, &values)
}

fn list_push_pair(vm: &mut Vm, object: Value, key: &str, first: Value, second: Value) -> Result<()> {
    let mut values = list_get(vm, object, key);
    values.push(first);
    values.push(second);
    list_set(vm, object, key, &values)
}

fn list_push_triple(
    vm: &mut Vm,
    object: Value,
    key: &str,
    first: Value,
    second: Value,
    third: Value,
) -> Result<()> {
    let mut values = list_get(vm, object, key);
    values.push(first);
    values.push(second);
    values.push(third);
    list_set(vm, object, key, &values)
}

fn copy_list_field(vm: &mut Vm, from: Value, to: Value, key: &str) -> Result<()> {
    let values = list_get(vm, from, key);
    list_set(vm, to, key, &values)
}

fn factory_identity_object(vm: &mut Vm, class: &str, key: &str, fresh: bool) -> Result<Value> {
    let object = if fresh {
        vm.alloc(class)?
    } else {
        vm.intern(class, key)?
    };
    let hash = vm.identity_hash(object)?;
    let display = format!("{}@{}", class.replace('/', "."), format!("{hash:x}"));
    let text = vm.string(&display)?;
    vm.set(object, "#display", text)?;
    Ok(object)
}

fn factory_display_object(
    vm: &mut Vm,
    class: &str,
    key: &str,
    fresh: bool,
    display: &str,
) -> Result<Value> {
    let object = if fresh {
        vm.alloc(class)?
    } else {
        vm.intern(class, key)?
    };
    let text = vm.string(display)?;
    vm.set(object, "#display", text)?;
    Ok(object)
}

fn static_adapter(vm: &mut Vm, class: &str, key: &str) -> Result<Value> {
    factory_identity_object(vm, class, key, false)
}

fn static_factory(vm: &mut Vm, class: &str, key: &str) -> Result<Value> {
    factory_identity_object(vm, class, key, false)
}

fn fresh_factory(vm: &mut Vm, class: &str) -> Result<Value> {
    factory_identity_object(vm, class, "", true)
}

fn static_wrapper(vm: &mut Vm, class: &str, key: &str, display: &str) -> Result<Value> {
    factory_display_object(vm, class, key, false, display)
}

fn fresh_wrapper(vm: &mut Vm, class: &str, display: &str) -> Result<Value> {
    factory_display_object(vm, class, "", true, display)
}

fn java_class_to_string(vm: &Vm, name: &str) -> String {
    if matches!(
        name,
        "boolean" | "byte" | "short" | "char" | "int" | "long" | "float" | "double" | "void"
    ) {
        return name.to_owned();
    }
    if name.starts_with('[') {
        return format!("class {}", name.replace('/', "."));
    }
    let interface = vm
        .classes
        .class_access(name)
        .is_some_and(|access| access & 0x0200 != 0)
        || matches!(
            name,
            "java/util/List"
                | "java/util/Map"
                | "java/util/Set"
                | "java/util/Collection"
                | "java/lang/Iterable"
                | "java/lang/Comparable"
                | "java/io/Serializable"
                | "java/lang/CharSequence"
                | "java/lang/Runnable"
                | "java/lang/reflect/Type"
                | "java/lang/reflect/ParameterizedType"
                | "java/lang/reflect/GenericArrayType"
                | "java/lang/reflect/WildcardType"
                | "java/lang/reflect/TypeVariable"
        );
    format!(
        "{} {}",
        if interface { "interface" } else { "class" },
        name.replace('/', ".")
    )
}

fn java_to_string(h: &mut Host, vm: &mut Vm, value: Value) -> Result<String> {
    if value == Null {
        return Ok("null".into());
    }
    if let Ok(obj) = vm.obj(value) {
        if let Some(display) = obj.get("#display") {
            if let Ok(text) = vm.text(display) {
                return Ok(text.to_owned());
            }
        }
    }
    let class = vm.kind(value)?.to_owned();
    match class.as_str() {
        "java/lang/String" => return Ok(vm.text(value)?.to_owned()),
        "java/lang/Class" => {
            let name = vm.text(value)?.to_owned();
            return Ok(java_class_to_string(vm, &name));
        }
        PARAMETERIZED_TYPE_IMPL
        | PARAMETERIZED_TYPE
        | GENERIC_ARRAY_TYPE_IMPL
        | GENERIC_ARRAY_TYPE
        | WILDCARD_TYPE_IMPL
        | WILDCARD_TYPE
        | TYPE_VARIABLE => {
            if let Ok(ty) = type_from_value(vm, value) {
                return Ok(ty.display());
            }
        }
        _ => {}
    }
    if vm.is_assignable(h, &class, "java/lang/Enum") {
        return enum_name_of(vm, value);
    }
    if let Some(desc) = find_method_desc(vm, &class, "toString", 0, None, Some(")Ljava/lang/String;")) {
        let result = vm.call(h, value, &Method::new(&class, "toString", &desc), &[])?;
        if result != Null && vm.kind(result).ok() == Some("java/lang/String") {
            return Ok(vm.text(result)?.to_owned());
        }
    }
    if let Ok(text) = vm.display(value) {
        return Ok(text);
    }
    let hash = vm.identity_hash(value)?;
    Ok(format!("{}@{hash:x}", class.replace('/', ".")))
}

fn us_date_time_pattern(date_style: i32, time_style: i32) -> String {
    let date = match date_style {
        0 => "EEEE, MMMM d, y",
        1 => "MMMM d, y",
        2 => "MMM d, y",
        3 => "M/d/yy",
        _ => "MMM d, y",
    };
    let time = match time_style {
        0 => "h:mm:ss\u{202f}a zzzz",
        1 => "h:mm:ss\u{202f}a z",
        2 => "h:mm:ss\u{202f}a",
        3 => "h:mm\u{202f}a",
        _ => "h:mm:ss\u{202f}a",
    };
    format!("{date}, {time}")
}

fn push_factory_wrapper(
    vm: &mut Vm,
    list: &mut Vec<Value>,
    class: &str,
    key: &str,
    display: &str,
    fresh: bool,
) -> Result<()> {
    let object = if fresh {
        fresh_wrapper(vm, class, display)?
    } else {
        static_wrapper(vm, class, key, display)?
    };
    list.push(object);
    Ok(())
}

fn push_type_factory(
    vm: &mut Vm,
    list: &mut Vec<Value>,
    adapter_class: &str,
    adapter_key: &str,
    type_name: &str,
    null_safe: bool,
    hierarchy: bool,
) -> Result<()> {
    let adapter = static_adapter(vm, adapter_class, adapter_key)?;
    let adapter_text = vm.display(adapter)?;
    let adapter_text = if null_safe {
        format!("NullSafeTypeAdapter[{adapter_text}]")
    } else {
        adapter_text
    };
    let display = if hierarchy {
        format!("Factory[typeHierarchy={type_name},adapter={adapter_text}]")
    } else {
        format!("Factory[type={type_name},adapter={adapter_text}]")
    };
    let key = format!("FACTORY:{type_name}:{adapter_key}:{null_safe}:{hierarchy}");
    push_factory_wrapper(
        vm,
        list,
        "com/google/gson/internal/bind/TypeAdapters$Factory",
        &key,
        &display,
        false,
    )
}

fn build_factory_list(h: &mut Host, vm: &mut Vm, gson: Value, default: bool) -> Result<()> {
    let mut list: Vec<Value> = Vec::new();
    let object_number = config_value(vm, gson, "#objectToNumberStrategy");
    let object_number_name = enum_name_of(vm, object_number).unwrap_or_else(|_| "DOUBLE".into());
    let number_number = config_value(vm, gson, "#numberToNumberStrategy");
    let number_number_name =
        enum_name_of(vm, number_number).unwrap_or_else(|_| "LAZILY_PARSED_NUMBER".into());
    let long_policy = config_value(vm, gson, "#longSerializationPolicy");
    let long_policy_name = enum_name_of(vm, long_policy).unwrap_or_else(|_| "DEFAULT".into());
    let special = config_int(vm, gson, "#serializeSpecialFloatingPointValues", 0) != 0;
    let expose = config_int(vm, gson, "#excludeFieldsWithoutExpose", 0) != 0;
    let modifiers = config_int(vm, gson, "#excludeModifiers", 0x88);
    let custom_excluder = config_int(vm, gson, "#customExcluder", 0) != 0;

    let json_element_adapter = static_adapter(
        vm,
        "com/google/gson/internal/bind/JsonElementTypeAdapter",
        "JsonElementTypeAdapter",
    )?;
    let json_element_text = vm.display(json_element_adapter)?;
    push_factory_wrapper(
        vm,
        &mut list,
        "com/google/gson/internal/bind/TypeAdapters$Factory",
        "FACTORY:JSON_ELEMENT",
        &format!("Factory[typeHierarchy=com.google.gson.JsonElement,adapter={json_element_text}]"),
        false,
    )?;

    let object_factory = if object_number_name == "DOUBLE" {
        static_factory(
            vm,
            "com/google/gson/internal/bind/ObjectTypeAdapter$1",
            "DOUBLE_FACTORY",
        )?
    } else {
        fresh_factory(vm, "com/google/gson/internal/bind/ObjectTypeAdapter$1")?
    };
    list.push(object_factory);

    let excluder = if !expose && !custom_excluder && modifiers == 0x88 {
        static_factory(vm, "com/google/gson/internal/Excluder", "DEFAULT")?
    } else {
        fresh_factory(vm, "com/google/gson/internal/Excluder")?
    };
    list.push(excluder);

    let factory_order = list_get(vm, gson, "#factoryOrder");
    for entry in factory_order.chunks_exact(3).rev() {
        let kind = vm.text(entry[0]).unwrap_or("factory");
        let ty = entry[1];
        let object = entry[2];
        if object == Null {
            continue;
        }
        match kind {
            "factory" => list.push(object),
            "adapter" => {
                let class = vm.kind(object)?.to_owned();
                if vm.is_assignable(h, &class, TYPE_ADAPTER) {
                    let wrapper = if default {
                        static_factory(
                            vm,
                            "com/google/gson/internal/bind/TypeAdapters$29",
                            &format!("ADAPTER:{}", ty.id().unwrap_or(0)),
                        )?
                    } else {
                        fresh_factory(vm, "com/google/gson/internal/bind/TypeAdapters$29")?
                    };
                    list.push(wrapper);
                } else if vm.is_assignable(h, &class, JSON_SERIALIZER)
                    || vm.is_assignable(h, &class, JSON_DESERIALIZER)
                {
                    let wrapper = if default {
                        static_factory(
                            vm,
                            "com/google/gson/internal/bind/TreeTypeAdapter$SingleTypeFactory",
                            &format!("SERDESER:{}", ty.id().unwrap_or(0)),
                        )?
                    } else {
                        fresh_factory(
                            vm,
                            "com/google/gson/internal/bind/TreeTypeAdapter$SingleTypeFactory",
                        )?
                    };
                    list.push(wrapper);
                } else {
                    list.push(object);
                }
            }
            "hierarchy_adapter" => {
                let class = vm.kind(object)?.to_owned();
                let base = type_from_value(vm, ty)
                    .map(|ty| ty.display())
                    .unwrap_or_else(|_| "java.lang.Object".into());
                if vm.is_assignable(h, &class, TYPE_ADAPTER) {
                    let adapter_text = java_to_string(h, vm, object)?;
                    let display = format!("Factory[typeHierarchy={base},adapter={adapter_text}]");
                    push_factory_wrapper(
                        vm,
                        &mut list,
                        "com/google/gson/internal/bind/TypeAdapters$Factory",
                        &format!("HIER:{base}:{}", object.id().unwrap_or(0)),
                        &display,
                        false,
                    )?;
                } else if vm.is_assignable(h, &class, JSON_SERIALIZER)
                    || vm.is_assignable(h, &class, JSON_DESERIALIZER)
                {
                    let wrapper = if default {
                        static_factory(
                            vm,
                            "com/google/gson/internal/bind/TreeTypeAdapter$SingleTypeFactory",
                            &format!("HIER_SERDESER:{}", ty.id().unwrap_or(0)),
                        )?
                    } else {
                        fresh_factory(
                            vm,
                            "com/google/gson/internal/bind/TreeTypeAdapter$SingleTypeFactory",
                        )?
                    };
                    list.push(wrapper);
                } else {
                    list.push(object);
                }
            }
            _ => list.push(object),
        }
    }
    let hierarchy_order = list_get(vm, gson, "#hierarchyOrder");
    for entry in hierarchy_order.chunks_exact(3).rev() {
        let ty = entry[1];
        let object = entry[2];
        if object == Null {
            continue;
        }
        let class = vm.kind(object)?.to_owned();
        if vm.is_assignable(h, &class, TYPE_ADAPTER) {
            let base = type_from_value(vm, ty)
                .map(|ty| ty.display())
                .unwrap_or_else(|_| "java.lang.Object".into());
            let adapter_text = java_to_string(h, vm, object)?;
            let display = format!("Factory[typeHierarchy={base},adapter={adapter_text}]");
            push_factory_wrapper(
                vm,
                &mut list,
                "com/google/gson/internal/bind/TypeAdapters$Factory",
                &format!("HIER:{base}:{}", object.id().unwrap_or(0)),
                &display,
                false,
            )?;
        } else if vm.is_assignable(h, &class, JSON_SERIALIZER)
            || vm.is_assignable(h, &class, JSON_DESERIALIZER)
        {
            let wrapper = if default {
                static_factory(
                    vm,
                    "com/google/gson/internal/bind/TreeTypeAdapter$SingleTypeFactory",
                    &format!("HIER_SERDESER:{}", ty.id().unwrap_or(0)),
                )?
            } else {
                fresh_factory(
                    vm,
                    "com/google/gson/internal/bind/TreeTypeAdapter$SingleTypeFactory",
                )?
            };
            list.push(wrapper);
        } else {
            list.push(object);
        }
    }

    let pattern = config_value(vm, gson, "#datePattern");
    let date_style = config_int(vm, gson, "#dateStyle", -1);
    let time_style = config_int(vm, gson, "#timeStyle", -1);
    let custom_date = if pattern != Null {
        let pattern_text = vm.text(pattern)?.to_owned();
        if pattern_text.trim().is_empty() {
            None
        } else {
            Some(pattern_text)
        }
    } else if date_style >= 0 || time_style >= 0 {
        let ds = if date_style < 0 { 2 } else { date_style };
        let ts = if time_style < 0 { 2 } else { time_style };
        if ds != 2 || ts != 2 {
            Some(us_date_time_pattern(ds, ts))
        } else {
            None
        }
    } else {
        None
    };
    if let Some(pattern_text) = custom_date {
        for type_name in ["java.util.Date", "java.sql.Timestamp", "java.sql.Date"] {
            let display = format!(
                "Factory[type={type_name},adapter=DefaultDateTypeAdapter({pattern_text})]"
            );
            push_factory_wrapper(
                vm,
                &mut list,
                "com/google/gson/internal/bind/TypeAdapters$Factory",
                &format!("DATE:{type_name}:{pattern_text}"),
                &display,
                false,
            )?;
        }
    }

    push_type_factory(
        vm,
        &mut list,
        "com/google/gson/internal/bind/TypeAdapters$16",
        "STRING",
        "java.lang.String",
        false,
        false,
    )?;
    push_type_factory(
        vm,
        &mut list,
        "com/google/gson/internal/bind/TypeAdapters$7",
        "INTEGER",
        "java.lang.Integer+int",
        false,
        false,
    )?;
    push_type_factory(
        vm,
        &mut list,
        "com/google/gson/internal/bind/TypeAdapters$3",
        "BOOLEAN",
        "java.lang.Boolean+boolean",
        false,
        false,
    )?;
    push_type_factory(
        vm,
        &mut list,
        "com/google/gson/internal/bind/TypeAdapters$5",
        "BYTE",
        "java.lang.Byte+byte",
        false,
        false,
    )?;
    push_type_factory(
        vm,
        &mut list,
        "com/google/gson/internal/bind/TypeAdapters$6",
        "SHORT",
        "java.lang.Short+short",
        false,
        false,
    )?;
    let (long_class, long_key) = if long_policy_name == "STRING" {
        ("com/google/gson/internal/bind/TypeAdapters$14", "LONG_STRING")
    } else {
        ("com/google/gson/internal/bind/TypeAdapters$13", "LONG")
    };
    push_type_factory(
        vm,
        &mut list,
        long_class,
        long_key,
        "java.lang.Long+long",
        false,
        false,
    )?;
    let (double_key, float_key) = if special {
        ("DOUBLE", "FLOAT")
    } else {
        ("DOUBLE_STRICT", "FLOAT_STRICT")
    };
    push_type_factory(
        vm,
        &mut list,
        "com/google/gson/internal/bind/TypeAdapters$DoubleAdapter",
        double_key,
        "java.lang.Double+double",
        false,
        false,
    )?;
    push_type_factory(
        vm,
        &mut list,
        "com/google/gson/internal/bind/TypeAdapters$FloatAdapter",
        float_key,
        "java.lang.Float+float",
        false,
        false,
    )?;
    let number_factory = if number_number_name == "LAZILY_PARSED_NUMBER" {
        static_factory(
            vm,
            "com/google/gson/internal/bind/NumberTypeAdapter$1",
            "LAZILY_PARSED_NUMBER",
        )?
    } else {
        fresh_factory(vm, "com/google/gson/internal/bind/NumberTypeAdapter$1")?
    };
    list.push(number_factory);

    for (class, key, type_name, null_safe) in [
        (
            "com/google/gson/internal/bind/TypeAdapters$8",
            "ATOMIC_INTEGER",
            "java.util.concurrent.atomic.AtomicInteger",
            true,
        ),
        (
            "com/google/gson/internal/bind/TypeAdapters$10",
            "ATOMIC_BOOLEAN",
            "java.util.concurrent.atomic.AtomicBoolean",
            true,
        ),
        (
            "com/google/gson/internal/bind/TypeAdapters$9",
            "ATOMIC_LONG",
            "java.util.concurrent.atomic.AtomicLong",
            true,
        ),
        (
            "com/google/gson/internal/bind/TypeAdapters$12",
            "ATOMIC_LONG_ARRAY",
            "java.util.concurrent.atomic.AtomicLongArray",
            true,
        ),
        (
            "com/google/gson/internal/bind/TypeAdapters$11",
            "ATOMIC_INTEGER_ARRAY",
            "java.util.concurrent.atomic.AtomicIntegerArray",
            true,
        ),
        (
            "com/google/gson/internal/bind/TypeAdapters$15",
            "CHARACTER",
            "java.lang.Character+char",
            false,
        ),
        (
            "com/google/gson/internal/bind/TypeAdapters$20",
            "STRING_BUILDER",
            "java.lang.StringBuilder",
            false,
        ),
        (
            "com/google/gson/internal/bind/TypeAdapters$21",
            "STRING_BUFFER",
            "java.lang.StringBuffer",
            false,
        ),
        (
            "com/google/gson/internal/bind/TypeAdapters$17",
            "BIG_DECIMAL",
            "java.math.BigDecimal",
            false,
        ),
        (
            "com/google/gson/internal/bind/TypeAdapters$18",
            "BIG_INTEGER",
            "java.math.BigInteger",
            false,
        ),
        (
            "com/google/gson/internal/bind/TypeAdapters$19",
            "LAZILY_PARSED_NUMBER",
            "com.google.gson.internal.LazilyParsedNumber",
            false,
        ),
        (
            "com/google/gson/internal/bind/TypeAdapters$22",
            "URL",
            "java.net.URL",
            false,
        ),
        (
            "com/google/gson/internal/bind/TypeAdapters$23",
            "URI",
            "java.net.URI",
            false,
        ),
        (
            "com/google/gson/internal/bind/TypeAdapters$25",
            "UUID",
            "java.util.UUID",
            false,
        ),
        (
            "com/google/gson/internal/bind/TypeAdapters$26",
            "CURRENCY",
            "java.util.Currency",
            true,
        ),
        (
            "com/google/gson/internal/bind/TypeAdapters$28",
            "LOCALE",
            "java.util.Locale",
            false,
        ),
    ] {
        push_type_factory(vm, &mut list, class, key, type_name, null_safe, false)?;
    }
    push_type_factory(
        vm,
        &mut list,
        "com/google/gson/internal/bind/TypeAdapters$24",
        "INET_ADDRESS",
        "java.net.InetAddress",
        false,
        true,
    )?;
    push_type_factory(
        vm,
        &mut list,
        "com/google/gson/internal/bind/TypeAdapters$2",
        "BIT_SET",
        "java.util.BitSet",
        true,
        false,
    )?;
    list.push(static_wrapper(
        vm,
        "com/google/gson/internal/bind/DefaultDateTypeAdapter$1",
        "DEFAULT_STYLE_FACTORY",
        "DefaultDateTypeAdapter#DEFAULT_STYLE_FACTORY",
    )?);
    push_type_factory(
        vm,
        &mut list,
        "com/google/gson/internal/bind/TypeAdapters$27",
        "CALENDAR",
        "java.util.Calendar+java.util.GregorianCalendar",
        false,
        false,
    )?;
    list.push(static_factory(
        vm,
        "com/google/gson/internal/bind/JavaTimeTypeAdapters$14",
        "JAVA_TIME",
    )?);
    list.push(static_factory(
        vm,
        "com/google/gson/internal/sql/SqlTimeTypeAdapter$1",
        "SQL_TIME",
    )?);
    list.push(static_factory(
        vm,
        "com/google/gson/internal/sql/SqlDateTypeAdapter$1",
        "SQL_DATE",
    )?);
    list.push(static_factory(
        vm,
        "com/google/gson/internal/sql/SqlTimestampTypeAdapter$1",
        "SQL_TIMESTAMP",
    )?);
    list.push(static_factory(
        vm,
        "com/google/gson/internal/bind/ArrayTypeAdapter$1",
        "ARRAY",
    )?);
    push_type_factory(
        vm,
        &mut list,
        "com/google/gson/internal/bind/TypeAdapters$1",
        "CLASS",
        "java.lang.Class",
        true,
        false,
    )?;
    let fresh_tail = !default;
    for class in [
        "com/google/gson/internal/bind/CollectionTypeAdapterFactory",
        "com/google/gson/internal/bind/MapTypeAdapterFactory",
        "com/google/gson/internal/bind/JsonAdapterAnnotationTypeAdapterFactory",
    ] {
        let object = if fresh_tail {
            fresh_factory(vm, class)?
        } else {
            static_factory(vm, class, "DEFAULT")?
        };
        list.push(object);
    }
    list.push(static_factory(
        vm,
        "com/google/gson/internal/bind/EnumTypeAdapter$1",
        "ENUM",
    )?);
    let reflective = if fresh_tail {
        fresh_factory(vm, "com/google/gson/internal/bind/ReflectiveTypeAdapterFactory")?
    } else {
        static_factory(
            vm,
            "com/google/gson/internal/bind/ReflectiveTypeAdapterFactory",
            "DEFAULT",
        )?
    };
    list.push(reflective);

    let list_value = vm.sequence("java/util/ArrayList", &list)?;
    vm.set(gson, "#factoryList", list_value)?;
    Ok(())
}

fn gson_defaults(vm: &mut Vm, object: Value) -> Result<()> {
    let empty = vm.string("")?;
    let newline = vm.string("\n")?;
    let strict = strictness_value(vm, "LEGACY_STRICT")?;
    let long_policy = intern_enum(vm, LONG_SERIALIZATION_POLICY, "DEFAULT", 0)?;
    let object_number = intern_enum(vm, TO_NUMBER_POLICY, "DOUBLE", 0)?;
    let number_number = intern_enum(vm, TO_NUMBER_POLICY, "LAZILY_PARSED_NUMBER", 1)?;
    let identity = intern_enum(vm, FIELD_NAMING_POLICY, "IDENTITY", 0)?;
    vm.set(object, "#pretty", I(0))?;
    vm.set(object, "#indent", empty)?;
    vm.set(object, "#newline", newline)?;
    vm.set(object, "#spaceAfterSeparators", I(0))?;
    vm.set(object, "#serializeNulls", I(0))?;
    vm.set(object, "#htmlSafe", I(1))?;
    vm.set(object, "#complexMapKeySerialization", I(0))?;
    vm.set(object, "#generateNonExecutableJson", I(0))?;
    vm.set(object, "#serializeSpecialFloatingPointValues", I(0))?;
    vm.set(object, "#lenient", I(0))?;
    vm.set(object, "#strictness", strict)?;
    vm.set(object, "#version", D(0.0))?;
    vm.set(object, "#excludeFieldsWithoutExpose", I(0))?;
    vm.set(object, "#excludeModifiers", I(0x88))?;
    vm.set(object, "#customExcluder", I(0))?;
    vm.set(object, "#fieldNamingStrategy", identity)?;
    vm.set(object, "#datePattern", Null)?;
    vm.set(object, "#dateStyle", I(-1))?;
    vm.set(object, "#timeStyle", I(-1))?;
    vm.set(object, "#longSerializationPolicy", long_policy)?;
    vm.set(object, "#objectToNumberStrategy", object_number)?;
    vm.set(object, "#numberToNumberStrategy", number_number)?;
    vm.set(object, "#useJdkUnsafe", I(1))?;
    vm.set(object, "#disableInnerClassSerialization", I(0))?;
    for key in [
        "#serExclusions",
        "#deserExclusions",
        "#instanceCreators",
        "#factories",
        "#adapters",
        "#hierarchyAdapters",
        "#reflectionFilters",
        "#factoryList",
        "#factoryOrder",
        "#hierarchyOrder",
    ] {
        let list = vm.sequence("java/util/ArrayList", &[])?;
        vm.set(object, key, list)?;
    }
    Ok(())
}

fn copy_config(vm: &mut Vm, from: Value, to: Value) -> Result<()> {
    for key in [
        "#pretty",
        "#indent",
        "#newline",
        "#spaceAfterSeparators",
        "#serializeNulls",
        "#htmlSafe",
        "#complexMapKeySerialization",
        "#generateNonExecutableJson",
        "#serializeSpecialFloatingPointValues",
        "#lenient",
        "#strictness",
        "#version",
        "#excludeFieldsWithoutExpose",
        "#excludeModifiers",
        "#customExcluder",
        "#fieldNamingStrategy",
        "#datePattern",
        "#dateStyle",
        "#timeStyle",
        "#longSerializationPolicy",
        "#objectToNumberStrategy",
        "#numberToNumberStrategy",
        "#useJdkUnsafe",
        "#disableInnerClassSerialization",
    ] {
        if let Some(value) = vm.obj(from)?.get(key) {
            vm.set(to, key, value)?;
        }
    }
    for key in [
        "#serExclusions",
        "#deserExclusions",
        "#instanceCreators",
        "#factories",
        "#adapters",
        "#hierarchyAdapters",
        "#reflectionFilters",
        "#factoryOrder",
        "#hierarchyOrder",
    ] {
        copy_list_field(vm, from, to, key)?;
    }
    Ok(())
}

fn config_int(vm: &Vm, object: Value, key: &str, default: i32) -> i32 {
    vm.obj(object)
        .ok()
        .and_then(|obj| obj.get(key))
        .map_or(default, |value| value.int().unwrap_or(default))
}

fn config_double(vm: &Vm, object: Value, key: &str, default: f64) -> f64 {
    vm.obj(object)
        .ok()
        .and_then(|obj| obj.get(key))
        .map_or(default, |value| value.double().unwrap_or(default))
}

fn config_value(vm: &Vm, object: Value, key: &str) -> Value {
    vm.obj(object)
        .ok()
        .and_then(|obj| obj.get(key))
        .unwrap_or(Null)
}

fn find_method_desc(
    vm: &Vm,
    class: &str,
    name: &str,
    arity: usize,
    first_arg_prefix: Option<&str>,
    prefer: Option<&str>,
) -> Option<String> {
    let mut current = class.to_owned();
    let mut fallback = None;
    for _ in 0..64 {
        let file = vm.classes.file(&current)?;
        for method in &file.methods {
            if method.name != name {
                continue;
            }
            let Ok(sig) = Signature::parse(&method.descriptor) else {
                continue;
            };
            if sig.args.len() != arity {
                continue;
            }
            if let Some(prefix) = first_arg_prefix {
                if !sig.args.first().is_some_and(|arg| arg.starts_with(prefix)) {
                    continue;
                }
            }
            if prefer.is_some_and(|needle| method.descriptor.contains(needle)) {
                return Some(method.descriptor.clone());
            }
            if fallback.is_none() {
                fallback = Some(method.descriptor.clone());
            }
        }
        if file.super_name.is_empty() || file.super_name == "java/lang/Object" {
            break;
        }
        current = file.super_name.clone();
    }
    fallback
}

fn adapt_argument(vm: &mut Vm, value: Value, desc: &str) -> Result<Value> {
    if value.matches(desc) {
        return Ok(value);
    }
    if desc.starts_with('L') || desc.starts_with('[') {
        if value == Null || matches!(value, Ref(_)) {
            return Ok(value);
        }
        let (class, primitive) = match (desc, value) {
            ("Ljava/lang/Boolean;", I(v)) => ("java/lang/Boolean", I(v)),
            ("Ljava/lang/Byte;", I(v)) => ("java/lang/Byte", I(v)),
            ("Ljava/lang/Short;", I(v)) => ("java/lang/Short", I(v)),
            ("Ljava/lang/Character;", I(v)) => ("java/lang/Character", I(v)),
            ("Ljava/lang/Integer;", I(v)) => ("java/lang/Integer", I(v)),
            ("Ljava/lang/Long;", J(v)) => ("java/lang/Long", J(v)),
            ("Ljava/lang/Float;", F(v)) => ("java/lang/Float", F(v)),
            ("Ljava/lang/Double;", D(v)) => ("java/lang/Double", D(v)),
            (_, I(v)) => ("java/lang/Integer", I(v)),
            (_, J(v)) => ("java/lang/Long", J(v)),
            (_, F(v)) => ("java/lang/Float", F(v)),
            (_, D(v)) => ("java/lang/Double", D(v)),
            _ => return Ok(value),
        };
        return boxed_value(vm, class, primitive);
    }
    if let Ref(_) = value {
        if let Some(inner) = vm.obj(value)?.get("#value") {
            if inner.matches(desc) {
                return Ok(inner);
            }
        }
    }
    if value == Null {
        return Value::default_for(desc);
    }
    Ok(value)
}

fn box_for_descriptor(vm: &mut Vm, value: Value, descriptor: &str) -> Result<Value> {
    if value == Null || matches!(value, Ref(_)) {
        return Ok(value);
    }
    let class = match descriptor {
        "Z" => "java/lang/Boolean",
        "B" => "java/lang/Byte",
        "S" => "java/lang/Short",
        "C" => "java/lang/Character",
        "I" => "java/lang/Integer",
        "J" => "java/lang/Long",
        "F" => "java/lang/Float",
        "D" => "java/lang/Double",
        _ => return Ok(value),
    };
    boxed_value(vm, class, value)
}

fn box_raw_primitive(vm: &mut Vm, value: Value) -> Result<Value> {
    match value {
        I(v) => boxed_value(vm, "java/lang/Integer", I(v)),
        J(v) => boxed_value(vm, "java/lang/Long", J(v)),
        F(v) => boxed_value(vm, "java/lang/Float", F(v)),
        D(v) => boxed_value(vm, "java/lang/Double", D(v)),
        _ => Ok(value),
    }
}

fn invoke_guest_adapter_write(
    h: &mut Host,
    vm: &mut Vm,
    adapter: Value,
    writer: Value,
    value: Value,
) -> Result<()> {
    let class = vm.kind(adapter)?.to_owned();
    let desc = find_method_desc(
        vm,
        &class,
        "write",
        2,
        Some("Lcom/google/gson/stream/JsonWriter;"),
        Some("Ljava/lang/Object;)V"),
    )
    .ok_or_else(|| Error::new("missing TypeAdapter.write"))?;
    let sig = Signature::parse(&desc)?;
    let value = adapt_argument(vm, value, sig.args[1])?;
    vm.call(h, adapter, &Method::new(&class, "write", &desc), &[writer, value])?;
    Ok(())
}

fn invoke_guest_adapter_read(
    h: &mut Host,
    vm: &mut Vm,
    adapter: Value,
    reader: Value,
) -> Result<Value> {
    let class = vm.kind(adapter)?.to_owned();
    let desc = find_method_desc(
        vm,
        &class,
        "read",
        1,
        Some("Lcom/google/gson/stream/JsonReader;"),
        Some(")Ljava/lang/Object;"),
    )
    .ok_or_else(|| Error::new("missing TypeAdapter.read"))?;
    let value = vm.call(h, adapter, &Method::new(&class, "read", &desc), &[reader])?;
    box_raw_primitive(vm, value)
}

fn invoke_guest_factory_create(
    h: &mut Host,
    vm: &mut Vm,
    factory: Value,
    gson: Value,
    token: Value,
) -> Result<Value> {
    let class = vm.kind(factory)?.to_owned();
    let desc = find_method_desc(
        vm,
        &class,
        "create",
        2,
        Some("Lcom/google/gson/Gson;"),
        Some("Lcom/google/gson/reflect/TypeToken;)Lcom/google/gson/TypeAdapter;"),
    )
    .unwrap_or_else(|| {
        "(Lcom/google/gson/Gson;Lcom/google/gson/reflect/TypeToken;)Lcom/google/gson/TypeAdapter;".into()
    });
    vm.call(h, factory, &Method::new(&class, "create", &desc), &[gson, token])
}

fn invoke_guest_serializer(
    h: &mut Host,
    vm: &mut Vm,
    serializer: Value,
    value: Value,
    ty: &JType,
    context: Value,
) -> Result<Value> {
    let class = vm.kind(serializer)?.to_owned();
    let desc = find_method_desc(
        vm,
        &class,
        "serialize",
        3,
        Some("Ljava/lang/Object;"),
        Some("Ljava/lang/Object;Ljava/lang/reflect/Type;"),
    )
    .unwrap_or_else(|| {
        "(Ljava/lang/Object;Ljava/lang/reflect/Type;Lcom/google/gson/JsonSerializationContext;)Lcom/google/gson/JsonElement;".into()
    });
    let sig = Signature::parse(&desc)?;
    let value = adapt_argument(vm, value, sig.args[0])?;
    let type_value = type_to_value(vm, ty)?;
    vm.call(
        h,
        serializer,
        &Method::new(&class, "serialize", &desc),
        &[value, type_value, context],
    )
}

fn invoke_guest_deserializer(
    h: &mut Host,
    vm: &mut Vm,
    deserializer: Value,
    json: Value,
    ty: &JType,
    context: Value,
) -> Result<Value> {
    let class = vm.kind(deserializer)?.to_owned();
    let desc = find_method_desc(
        vm,
        &class,
        "deserialize",
        3,
        Some("Lcom/google/gson/JsonElement;"),
        Some(")Ljava/lang/Object;"),
    )
    .unwrap_or_else(|| {
        "(Lcom/google/gson/JsonElement;Ljava/lang/reflect/Type;Lcom/google/gson/JsonDeserializationContext;)Ljava/lang/Object;".into()
    });
    let type_value = type_to_value(vm, ty)?;
    let value = vm.call(
        h,
        deserializer,
        &Method::new(&class, "deserialize", &desc),
        &[json, type_value, context],
    )?;
    box_raw_primitive(vm, value)
}

fn invoke_guest_instance_creator(
    h: &mut Host,
    vm: &mut Vm,
    creator: Value,
    ty: &JType,
) -> Result<Value> {
    let class = vm.kind(creator)?.to_owned();
    let desc = find_method_desc(
        vm,
        &class,
        "createInstance",
        1,
        Some("Ljava/lang/reflect/Type;"),
        Some(")Ljava/lang/Object;"),
    )
    .unwrap_or_else(|| "(Ljava/lang/reflect/Type;)Ljava/lang/Object;".into());
    let type_value = type_to_value(vm, ty)?;
    vm.call(h, creator, &Method::new(&class, "createInstance", &desc), &[type_value])
}

fn invoke_guest_field_naming(
    h: &mut Host,
    vm: &mut Vm,
    strategy: Value,
    field: Value,
) -> Result<String> {
    let class = vm.kind(strategy)?.to_owned();
    let desc = find_method_desc(
        vm,
        &class,
        "translateName",
        1,
        Some("Ljava/lang/reflect/Field;"),
        Some(")Ljava/lang/String;"),
    )
    .ok_or_else(|| Error::new("missing FieldNamingStrategy.translateName"))?;
    let value = vm.call(h, strategy, &Method::new(&class, "translateName", &desc), &[field])?;
    Ok(vm.text(value)?.to_owned())
}

fn invoke_guest_field_naming_alternates(
    h: &mut Host,
    vm: &mut Vm,
    strategy: Value,
    field: Value,
) -> Result<Vec<String>> {
    let class = vm.kind(strategy)?.to_owned();
    let Some(desc) = find_method_desc(
        vm,
        &class,
        "alternateNames",
        1,
        Some("Ljava/lang/reflect/Field;"),
        Some(")Ljava/util/List;"),
    ) else {
        return Ok(Vec::new());
    };
    let value = vm.call(h, strategy, &Method::new(&class, "alternateNames", &desc), &[field])?;
    if value == Null {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for item in vm.obj(value)?.elements.clone() {
        if item != Null {
            out.push(vm.text(item)?.to_owned());
        }
    }
    Ok(out)
}

fn invoke_guest_exclusion_field(
    h: &mut Host,
    vm: &mut Vm,
    strategy: Value,
    attributes: Value,
) -> Result<bool> {
    let class = vm.kind(strategy)?.to_owned();
    let desc = find_method_desc(
        vm,
        &class,
        "shouldSkipField",
        1,
        Some("Lcom/google/gson/FieldAttributes;"),
        Some(")Z"),
    )
    .ok_or_else(|| Error::new("missing ExclusionStrategy.shouldSkipField"))?;
    let value = vm.call(
        h,
        strategy,
        &Method::new(&class, "shouldSkipField", &desc),
        &[attributes],
    )?;
    Ok(value.boolean()?)
}

fn invoke_guest_exclusion_class(
    h: &mut Host,
    vm: &mut Vm,
    strategy: Value,
    class_value: Value,
) -> Result<bool> {
    let class = vm.kind(strategy)?.to_owned();
    let desc = find_method_desc(
        vm,
        &class,
        "shouldSkipClass",
        1,
        Some("Ljava/lang/Class;"),
        Some(")Z"),
    )
    .ok_or_else(|| Error::new("missing ExclusionStrategy.shouldSkipClass"))?;
    let value = vm.call(
        h,
        strategy,
        &Method::new(&class, "shouldSkipClass", &desc),
        &[class_value],
    )?;
    Ok(value.boolean()?)
}

fn field_object(vm: &mut Vm, meta: &FieldMeta) -> Result<Value> {
    let field = vm.alloc("java/lang/reflect/Field")?;
    let name = vm.string(&meta.name)?;
    vm.set(field, "#name", name)?;
    vm.set(field, "#modifiers", I(i32::from(meta.access)))?;
    let declaring = vm.intern("java/lang/Class", &meta.declaring)?;
    vm.set(field, "#declaringClass", declaring)?;
    let descriptor = vm.string(&meta.descriptor)?;
    vm.set(field, "#descriptor", descriptor)?;
    let mut annotations = Vec::new();
    for annotation in &meta.annotations {
        annotations.push(annotation_object_value(vm, annotation)?);
    }
    let annotations = vm.sequence("[Ljava/lang/annotation/Annotation;", &annotations)?;
    vm.set(field, "#annotations", annotations)?;
    if let Some(signature) = &meta.signature {
        let signature = vm.string(signature)?;
        vm.set(field, "#signature", signature)?;
    }
    Ok(field)
}

fn field_attributes_for(vm: &mut Vm, meta: &FieldMeta) -> Result<Value> {
    let field = field_object(vm, meta)?;
    field_attributes_object(vm, field)
}

fn is_type_value(vm: &Vm, value: Value) -> bool {
    value != Null
        && vm.kind(value).ok().is_some_and(|class| {
            matches!(
                class,
                "java/lang/Class"
                    | TYPE_TOKEN
                    | PARAMETERIZED_TYPE
                    | PARAMETERIZED_TYPE_IMPL
                    | GENERIC_ARRAY_TYPE
                    | GENERIC_ARRAY_TYPE_IMPL
                    | WILDCARD_TYPE
                    | WILDCARD_TYPE_IMPL
                    | TYPE_VARIABLE
            )
        })
}

fn is_json_element_value(vm: &Vm, value: Value) -> bool {
    value != Null
        && vm
            .kind(value)
            .ok()
            .is_some_and(|class| class.starts_with("com/google/gson/Json"))
}

// ---------------------------------------------------------------------------
// Adapter resolution and host wrappers.
// ---------------------------------------------------------------------------

fn host_adapter(vm: &mut Vm, gson: Value, builtin: &str, ty: &JType) -> Result<Value> {
    let adapter = vm.alloc(TYPE_ADAPTER)?;
    let builtin = vm.string(builtin)?;
    vm.set(adapter, "#builtin", builtin)?;
    let text = vm.string(&ty.signature())?;
    vm.set(adapter, "#type_text", text)?;
    vm.set(adapter, "#gson", gson)?;
    Ok(adapter)
}

fn wrap_null_safe(vm: &mut Vm, gson: Value, ty: &JType, delegate: Value) -> Result<Value> {
    if delegate != Null && vm.kind(delegate).ok() == Some(TYPE_ADAPTER) {
        if vm.obj(delegate)?.get("#nullSafe").is_some_and(|v| v.int().unwrap_or(0) != 0) {
            return Ok(delegate);
        }
    }
    let adapter = vm.alloc(TYPE_ADAPTER)?;
    vm.set(adapter, "#gson", gson)?;
    let text = vm.string(&ty.signature())?;
    vm.set(adapter, "#type_text", text)?;
    vm.set(adapter, "#delegate", delegate)?;
    vm.set(adapter, "#nullSafe", I(1))?;
    Ok(adapter)
}

fn wrap_registered_adapter(
    h: &mut Host,
    vm: &mut Vm,
    gson: Value,
    ty: &JType,
    object: Value,
) -> Result<Option<Value>> {
    if object == Null {
        return Ok(None);
    }
    let class = vm.kind(object)?.to_owned();
    if vm.is_assignable(h, &class, TYPE_ADAPTER) {
        return Ok(Some(object));
    }
    let serializer = vm.is_assignable(h, &class, JSON_SERIALIZER);
    let deserializer = vm.is_assignable(h, &class, JSON_DESERIALIZER);
    if serializer || deserializer {
        let adapter = vm.alloc(TYPE_ADAPTER)?;
        vm.set(adapter, "#gson", gson)?;
        let text = vm.string(&ty.signature())?;
        vm.set(adapter, "#type_text", text)?;
        vm.set(adapter, "#serializer", if serializer { object } else { Null })?;
        vm.set(adapter, "#deserializer", if deserializer { object } else { Null })?;
        let delegate = resolve_default_adapter(h, vm, gson, ty)?;
        vm.set(adapter, "#delegate", delegate)?;
        return Ok(Some(adapter));
    }
    if vm.is_assignable(h, &class, TYPE_ADAPTER_FACTORY) {
        let token = type_token_new(vm, ty)?;
        let result = invoke_guest_factory_create(h, vm, object, gson, token)?;
        if result != Null {
            return Ok(Some(result));
        }
    }
    Ok(None)
}

fn instantiate_json_adapter(
    h: &mut Host,
    vm: &mut Vm,
    gson: Value,
    adapter_class: &str,
    ty: &JType,
    null_safe: bool,
) -> Result<Option<Value>> {
    if !vm.classes.contains(adapter_class) {
        return Err(Error::new(format!("missing @JsonAdapter class {adapter_class}")));
    }
    let instance = vm.construct(h, adapter_class, "()V", &[])?;
    let adapter = if vm.is_assignable(h, adapter_class, TYPE_ADAPTER_FACTORY) {
        let token = type_token_new(vm, ty)?;
        let result = invoke_guest_factory_create(h, vm, instance, gson, token)?;
        if result == Null {
            return Ok(None);
        }
        result
    } else if vm.is_assignable(h, adapter_class, TYPE_ADAPTER) {
        instance
    } else {
        return Err(Error::new("invalid @JsonAdapter class"));
    };
    if null_safe {
        Ok(Some(wrap_null_safe(vm, gson, ty, adapter)?))
    } else {
        Ok(Some(adapter))
    }
}

fn builtin_kind(h: &Host, vm: &Vm, ty: &JType) -> &'static str {
    match ty {
        JType::Primitive(c) => match c {
            'Z' => "boolean",
            'B' => "byte",
            'S' => "short",
            'C' => "char",
            'I' => "int",
            'J' => "long",
            'F' => "float",
            'D' => "double",
            _ => "object",
        },
        JType::Array(_) => "array",
        JType::Var(_) | JType::Wildcard { .. } => "object",
        JType::Class { name, .. } => match name.as_str() {
            "java/lang/Object" => "object",
            "java/lang/String" => "string",
            "java/lang/Boolean" => "boolean",
            "java/lang/Byte" => "byte",
            "java/lang/Short" => "short",
            "java/lang/Character" => "char",
            "java/lang/Integer" => "int",
            "java/lang/Long" => "long",
            "java/lang/Float" => "float",
            "java/lang/Double" => "double",
            "java/lang/Number" => "number",
            "java/math/BigDecimal" => "bigdecimal",
            "java/math/BigInteger" => "biginteger",
            LAZILY_PARSED_NUMBER => "lazilyparsednumber",
            JSON_ELEMENT => "json_element",
            JSON_OBJECT => "json_object",
            JSON_ARRAY => "json_array",
            JSON_PRIMITIVE => "json_primitive",
            JSON_NULL => "json_null",
            "java/lang/StringBuilder" => "string_builder",
            "java/lang/StringBuffer" => "string_buffer",
            "java/util/UUID" => "uuid",
            "java/net/URL" => "url",
            "java/net/URI" => "uri",
            "java/util/Locale" => "locale",
            "java/util/Date" => "date",
            "java/util/Calendar" | "java/util/GregorianCalendar" => "calendar",
            "java/util/Currency" => "currency",
            "java/util/BitSet" => "bitset",
            "java/util/concurrent/atomic/AtomicInteger" => "atomic_integer",
            "java/util/concurrent/atomic/AtomicLong" => "atomic_long",
            "java/util/concurrent/atomic/AtomicBoolean" => "atomic_boolean",
            "java/util/concurrent/atomic/AtomicIntegerArray" => "atomic_integer_array",
            "java/util/concurrent/atomic/AtomicLongArray" => "atomic_long_array",
            "java/lang/Class" => "class",
            _ if vm
                .classes
                .class_access(name)
                .is_some_and(|access| access & 0x4000 != 0)
                || vm
                    .classes
                    .file(name)
                    .is_some_and(|file| file.super_name == "java/lang/Enum") =>
            {
                "enum"
            }
            _ if is_list_class(name)
                || vm.is_assignable(h, name, "java/util/Collection")
                || vm.is_assignable(h, name, "java/lang/Iterable") =>
            {
                "collection"
            }
            _ if is_map_class(name) || vm.is_assignable(h, name, "java/util/Map") => "map",
            _ => "reflective",
        },
    }
}

fn builtin_filter_result(name: &str, class_name: &str) -> &'static str {
    let java = class_name.starts_with("java.") || class_name.starts_with("javax.");
    let android = class_name.starts_with("android.") || class_name.starts_with("androidx.");
    let platform = android
        || class_name.starts_with("kotlin.")
        || class_name.starts_with("kotlinx.")
        || class_name.starts_with("scala.");
    match name {
        "BLOCK_INACCESSIBLE_JAVA" => {
            if java { "BLOCK_INACCESSIBLE" } else { "INDECISIVE" }
        }
        "BLOCK_ALL_JAVA" => {
            if java { "BLOCK_ALL" } else { "INDECISIVE" }
        }
        "BLOCK_ALL_ANDROID" => {
            if java || android { "BLOCK_ALL" } else { "INDECISIVE" }
        }
        "BLOCK_ALL_PLATFORM" => {
            if platform { "BLOCK_ALL" } else { "INDECISIVE" }
        }
        _ => "INDECISIVE",
    }
}

fn reflection_filter_result(
    h: &mut Host,
    vm: &mut Vm,
    gson: Value,
    class_name: &str,
) -> Result<u8> {
    let filters = list_get(vm, gson, "#reflectionFilters");
    for filter in filters {
        if filter == Null {
            continue;
        }
        let builtin = vm
            .obj(filter)?
            .get("#builtin")
            .and_then(|value| vm.text(value).ok())
            .map(str::to_owned);
        let result_name = if let Some(name) = builtin {
            builtin_filter_result(&name, class_name).to_owned()
        } else {
            let class = vm.kind(filter)?.to_owned();
            let desc = find_method_desc(
                vm,
                &class,
                "check",
                1,
                Some("Ljava/lang/Class;"),
                Some(")Lcom/google/gson/ReflectionAccessFilter$FilterResult;"),
            )
            .unwrap_or_else(|| {
                "(Ljava/lang/Class;)Lcom/google/gson/ReflectionAccessFilter$FilterResult;".into()
            });
            let class_value = vm.intern("java/lang/Class", class_name)?;
            let result = vm.call(
                h,
                filter,
                &Method::new(&class, "check", &desc),
                &[class_value],
            )?;
            enum_name_of(vm, result)?
        };
        match result_name.as_str() {
            "INDECISIVE" => continue,
            "ALLOW" => return Ok(0),
            "BLOCK_INACCESSIBLE" => return Ok(1),
            "BLOCK_ALL" => return Ok(2),
            _ => return Err(Error::new(format!("invalid ReflectionAccessFilter result {result_name}"))),
        }
    }
    Ok(0)
}

fn class_is_public(vm: &Vm, class: &str) -> bool {
    let mut current = class.to_owned();
    for _ in 0..32 {
        let Some(access) = vm.classes.class_access(&current) else {
            return false;
        };
        if access & 0x0001 == 0 {
            return false;
        }
        match vm.classes.enclosing_class(&current) {
            Some(enclosing) if !enclosing.is_empty() => current = enclosing.to_owned(),
            _ => return true,
        }
    }
    false
}

fn field_is_accessible(vm: &Vm, meta: &FieldMeta) -> bool {
    meta.access & 0x0001 != 0 && class_is_public(vm, &meta.declaring)
}

fn constructor_is_accessible(vm: &Vm, class: &str) -> bool {
    if !class_is_public(vm, class) {
        return false;
    }
    vm.classes.file(class).is_some_and(|file| {
        file.methods
            .iter()
            .any(|method| method.name == "<init>" && method.descriptor == "()V" && method.access & 0x0001 != 0)
    })
}

fn resolve_default_adapter(
    h: &mut Host,
    vm: &mut Vm,
    gson: Value,
    ty: &JType,
) -> Result<Value> {
    let kind = builtin_kind(h, vm, ty);
    if kind == "reflective" {
        let filter = reflection_filter_result(h, vm, gson, &ty.raw_name())?;
        if filter == 2 {
            return Err(vm.exception(JSON_IO_EXCEPTION));
        }
        let adapter = host_adapter(vm, gson, kind, ty)?;
        if filter == 1 {
            vm.set(adapter, "#block_inaccessible", I(1))?;
        }
        return Ok(adapter);
    }
    host_adapter(vm, gson, kind, ty)
}

fn resolve_adapter_with_skip(
    h: &mut Host,
    vm: &mut Vm,
    gson: Value,
    ty: &JType,
    skip_factory: Option<Value>,
) -> Result<Value> {
    let adapters = list_get(vm, gson, "#adapters");
    let mut exact: Vec<Value> = Vec::new();
    for pair in adapters.chunks_exact(2) {
        if let Ok(registered) = type_from_value(vm, pair[0]) {
            if registered.signature() == ty.signature() {
                exact.push(pair[1]);
            }
        }
    }
    if !exact.is_empty() {
        let mut serializer = Null;
        let mut deserializer = Null;
        let mut direct = Null;
        let mut factory_result = Null;
        let mut serializer_index = None;
        let mut deserializer_index = None;
        let mut direct_index = None;
        for (index, object) in exact.iter().copied().enumerate() {
            if object == Null {
                continue;
            }
            let class = vm.kind(object)?.to_owned();
            if vm.is_assignable(h, &class, TYPE_ADAPTER) {
                direct = object;
                direct_index = Some(index);
            } else if vm.is_assignable(h, &class, JSON_SERIALIZER)
                || vm.is_assignable(h, &class, JSON_DESERIALIZER)
            {
                if vm.is_assignable(h, &class, JSON_SERIALIZER) {
                    serializer = object;
                    serializer_index = Some(index);
                }
                if vm.is_assignable(h, &class, JSON_DESERIALIZER) {
                    deserializer = object;
                    deserializer_index = Some(index);
                }
            } else if vm.is_assignable(h, &class, TYPE_ADAPTER_FACTORY) {
                let token = type_token_new(vm, ty)?;
                let result = invoke_guest_factory_create(h, vm, object, gson, token)?;
                if result != Null {
                    factory_result = result;
                }
            }
        }
        let tree_index = serializer_index.into_iter().chain(deserializer_index).max();
        if direct != Null && tree_index.is_none_or(|tree| direct_index.is_some_and(|direct| direct > tree)) {
            return Ok(direct);
        }
        if serializer != Null || deserializer != Null {
            let adapter = vm.alloc(TYPE_ADAPTER)?;
            vm.set(adapter, "#gson", gson)?;
            let text = vm.string(&ty.signature())?;
            vm.set(adapter, "#type_text", text)?;
            vm.set(adapter, "#serializer", serializer)?;
            vm.set(adapter, "#deserializer", deserializer)?;
            let delegate = if direct != Null {
                direct
            } else {
                resolve_default_adapter(h, vm, gson, ty)?
            };
            vm.set(adapter, "#delegate", delegate)?;
            return Ok(adapter);
        }
        if direct != Null {
            return Ok(direct);
        }
        if factory_result != Null {
            return Ok(factory_result);
        }
    }
    let hierarchy = list_get(vm, gson, "#hierarchyAdapters");
    for pair in hierarchy.chunks_exact(2) {
        if let Ok(registered) = type_from_value(vm, pair[0]) {
            if type_token_assignable(h, vm, &registered, ty) {
                if let Some(adapter) = wrap_registered_adapter(h, vm, gson, ty, pair[1])? {
                    return Ok(adapter);
                }
            }
        }
    }
    let factories = list_get(vm, gson, "#factories");
    for factory in factories.iter().rev().copied() {
        if skip_factory.is_some_and(|skip| skip == factory) {
            continue;
        }
        let token = type_token_new(vm, ty)?;
        let result = invoke_guest_factory_create(h, vm, factory, gson, token)?;
        if result != Null {
            return Ok(result);
        }
    }
    let raw = ty.raw_name();
    if let Some(annotation) = class_annotation(vm, &raw, JSON_ADAPTER) {
        if let Some(adapter_class) = annotation_value_class(&annotation, "value") {
            let null_safe = annotation_value_bool(&annotation, "nullSafe", true);
            if let Some(adapter) =
                instantiate_json_adapter(h, vm, gson, &adapter_class, ty, null_safe)?
            {
                return Ok(adapter);
            }
        }
    }
    resolve_default_adapter(h, vm, gson, ty)
}

fn resolve_adapter(h: &mut Host, vm: &mut Vm, gson: Value, ty: &JType) -> Result<Value> {
    resolve_adapter_with_skip(h, vm, gson, ty, None)
}

fn adapter_for_field(
    h: &mut Host,
    vm: &mut Vm,
    gson: Value,
    meta: &FieldMeta,
    ty: &JType,
) -> Result<Value> {
    if let Some(annotation) = meta.annotation(JSON_ADAPTER) {
        if let Some(adapter_class) = annotation_value_class(annotation, "value") {
            let null_safe = annotation_value_bool(annotation, "nullSafe", true);
            if let Some(adapter) =
                instantiate_json_adapter(h, vm, gson, &adapter_class, ty, null_safe)?
            {
                return Ok(adapter);
            }
        }
    }
    resolve_adapter(h, vm, gson, ty)
}

fn adapter_is_reflective(vm: &Vm, adapter: Value) -> bool {
    adapter != Null
        && vm.kind(adapter).ok() == Some(TYPE_ADAPTER)
        && vm
            .obj(adapter)
            .ok()
            .and_then(|obj| obj.get("#builtin"))
            .and_then(|v| vm.text(v).ok())
            == Some("reflective")
}

fn serialization_context(vm: &mut Vm, gson: Value) -> Result<Value> {
    let context = vm.alloc(JSON_SERIALIZATION_CONTEXT)?;
    vm.set(context, "#gson", gson)?;
    Ok(context)
}

fn deserialization_context(vm: &mut Vm, gson: Value) -> Result<Value> {
    let context = vm.alloc(JSON_DESERIALIZATION_CONTEXT)?;
    vm.set(context, "#gson", gson)?;
    Ok(context)
}

fn reader_next_json_value(vm: &mut Vm, reader: Value) -> Result<Option<Json>> {
    ensure_reader_tokens(vm, reader)?;
    let tokens = reader_tokens(vm, reader)?;
    let index = vm.obj(reader)?.get("#index").unwrap_or(I(0)).int()?.max(0) as usize;
    if index >= tokens.len() {
        return Ok(None);
    }
    let mut at = index;
    let value = parse_token_value(vm, &tokens, &mut at)?;
    vm.set(reader, "#index", I(at as i32))?;
    vm.set(reader, "#offset", I(token_offset(&tokens, at) as i32))?;
    Ok(Some(value))
}

fn write_json_tree(vm: &mut Vm, writer: Value, value: &Json) -> Result<()> {
    match value {
        Json::Null => writer_null(vm, writer),
        Json::Bool(b) => writer_value_number(vm, writer, if *b { "true" } else { "false" }),
        Json::Number(n) => writer_value_number(vm, writer, &n.to_string()),
        Json::String(s) => writer_value_string(vm, writer, s),
        Json::Array(items) => {
            writer_begin(vm, writer, 1)?;
            for item in items {
                write_json_tree(vm, writer, item)?;
            }
            writer_end(vm, writer, 1)
        }
        Json::Object(map) => {
            writer_begin(vm, writer, 0)?;
            for (key, item) in map {
                writer_set_name(vm, writer, key)?;
                write_json_tree(vm, writer, item)?;
            }
            writer_end(vm, writer, 0)
        }
    }
}

fn adapter_write(
    h: &mut Host,
    vm: &mut Vm,
    gson: Value,
    adapter: Value,
    ty: &JType,
    writer: Value,
    value: Value,
) -> Result<()> {
    if adapter == Null {
        return Err(Error::new("null TypeAdapter"));
    }
    let class = vm.kind(adapter)?.to_owned();
    if class == TYPE_ADAPTER {
        let obj = vm.obj(adapter)?;
        if obj.get("#nullSafe").is_some_and(|v| v.int().unwrap_or(0) != 0) {
            if value == Null {
                return writer_null(vm, writer);
            }
            let delegate = obj.get("#delegate").unwrap_or(Null);
            return adapter_write(h, vm, gson, delegate, ty, writer, value);
        }
        if let Some(builtin) = obj.get("#builtin") {
            let builtin = vm.text(builtin)?.to_owned();
            if value == Null {
                return writer_null(vm, writer);
            }
            return builtin_write(h, vm, gson, adapter, &builtin, ty, writer, value);
        }
        if obj.get("#serializer").is_some() || obj.get("#deserializer").is_some() {
            if value == Null {
                return writer_null(vm, writer);
            }
            let serializer = obj.get("#serializer").unwrap_or(Null);
            if serializer != Null {
                let context = serialization_context(vm, gson)?;
                let json = invoke_guest_serializer(h, vm, serializer, value, ty, context)?;
                if json == Null {
                    return writer_null(vm, writer);
                }
                let tree = json_value(vm, json)?;
                return write_json_tree(vm, writer, &tree);
            }
            let delegate = obj.get("#delegate").unwrap_or(Null);
            return adapter_write(h, vm, gson, delegate, ty, writer, value);
        }
    }
    invoke_guest_adapter_write(h, vm, adapter, writer, value)
}

fn adapter_read(
    h: &mut Host,
    vm: &mut Vm,
    gson: Value,
    adapter: Value,
    ty: &JType,
    reader: Value,
) -> Result<Value> {
    if adapter == Null {
        return Err(Error::new("null TypeAdapter"));
    }
    let class = vm.kind(adapter)?.to_owned();
    if class == TYPE_ADAPTER {
        let (null_safe, delegate, builtin, has_serializer, deserializer) = {
            let obj = vm.obj(adapter)?;
            (
                obj.get("#nullSafe").is_some_and(|v| v.int().unwrap_or(0) != 0),
                obj.get("#delegate").unwrap_or(Null),
                obj.get("#builtin"),
                obj.get("#serializer").is_some(),
                obj.get("#deserializer").unwrap_or(Null),
            )
        };
        if null_safe {
            if let Some(token) = reader_peek_token(vm, reader)? {
                if token.kind == TOKEN_NULL {
                    reader_consume_token(vm, reader)?;
                    return Ok(Null);
                }
            }
            return adapter_read(h, vm, gson, delegate, ty, reader);
        }
        if let Some(builtin) = builtin {
            let builtin = vm.text(builtin)?.to_owned();
            return builtin_read(h, vm, gson, adapter, &builtin, ty, reader);
        }
        if has_serializer || deserializer != Null {
            if deserializer != Null {
                let json = match reader_next_json_value(vm, reader)? {
                    Some(json) => json,
                    None => return Ok(Null),
                };
                let json_value = json_vm(vm, &json)?;
                let context = deserialization_context(vm, gson)?;
                return invoke_guest_deserializer(h, vm, deserializer, json_value, ty, context);
            }
            return adapter_read(h, vm, gson, delegate, ty, reader);
        }
    }
    invoke_guest_adapter_read(h, vm, adapter, reader)
}

// ---------------------------------------------------------------------------
// Built-in adapters and reflective object binding.
// ---------------------------------------------------------------------------

fn value_as_i64(vm: &mut Vm, value: Value) -> Result<i64> {
    match value {
        I(v) => Ok(i64::from(v)),
        J(v) => Ok(v),
        F(v) => Ok(v as i64),
        D(v) => Ok(v as i64),
        Ref(_) => {
            if let Some(inner) = vm.obj(value)?.get("#value") {
                return value_as_i64(vm, inner);
            }
            let text = vm.display(value)?;
            text.parse::<i64>()
                .map_err(|_| vm.exception("java/lang/NumberFormatException"))
        }
        Null => Err(vm.exception("java/lang/NullPointerException")),
        Void => Err("void value".into()),
    }
}

fn value_as_f64(vm: &mut Vm, value: Value) -> Result<f64> {
    match value {
        I(v) => Ok(f64::from(v)),
        J(v) => Ok(v as f64),
        F(v) => Ok(f64::from(v)),
        D(v) => Ok(v),
        Ref(_) => {
            if let Some(inner) = vm.obj(value)?.get("#value") {
                return value_as_f64(vm, inner);
            }
            let text = vm.display(value)?;
            text.parse::<f64>()
                .map_err(|_| vm.exception("java/lang/NumberFormatException"))
        }
        Null => Err(vm.exception("java/lang/NullPointerException")),
        Void => Err("void value".into()),
    }
}

fn value_as_bool(vm: &mut Vm, value: Value) -> Result<bool> {
    match value {
        I(v) => Ok(v != 0),
        Ref(_) => {
            if let Some(inner) = vm.obj(value)?.get("#value") {
                return value_as_bool(vm, inner);
            }
            let text = vm.display(value)?;
            Ok(text.eq_ignore_ascii_case("true"))
        }
        Null => Err(vm.exception("java/lang/NullPointerException")),
        _ => Err("not a boolean".into()),
    }
}

fn value_as_char(vm: &mut Vm, value: Value) -> Result<i32> {
    match value {
        I(v) => Ok(v),
        Ref(_) => {
            if let Some(inner) = vm.obj(value)?.get("#value") {
                return value_as_char(vm, inner);
            }
            let text = vm.display(value)?;
            text.chars()
                .next()
                .map(|c| c as i32)
                .ok_or_else(|| vm.exception("java/lang/StringIndexOutOfBoundsException"))
        }
        _ => Err("not a character".into()),
    }
}

fn value_as_string(vm: &mut Vm, value: Value) -> Result<String> {
    if value == Null {
        return Ok(String::new());
    }
    if vm.kind(value).ok() == Some("java/lang/String") {
        return Ok(vm.text(value)?.to_owned());
    }
    vm.display(value)
}

fn value_as_number_text(vm: &mut Vm, value: Value) -> Result<String> {
    match value {
        I(v) => Ok(v.to_string()),
        J(v) => Ok(v.to_string()),
        F(v) => Ok(java_float_string(v)),
        D(v) => Ok(java_double_string(v)),
        Ref(_) => {
            let class = vm.kind(value)?.to_owned();
            if matches!(
                class.as_str(),
                "java/lang/Integer"
                    | "java/lang/Long"
                    | "java/lang/Short"
                    | "java/lang/Byte"
                    | "java/lang/Float"
                    | "java/lang/Double"
            ) {
                if let Some(inner) = vm.obj(value)?.get("#value") {
                    return value_as_number_text(vm, inner);
                }
            }
            if matches!(
                class.as_str(),
                "java/math/BigDecimal" | "java/math/BigInteger" | LAZILY_PARSED_NUMBER
            ) {
                if let Some(inner) = vm.obj(value)?.get("#value") {
                    if inner != Null {
                        return Ok(vm.text(inner)?.to_owned());
                    }
                }
            }
            vm.display(value)
        }
        Null => Err(vm.exception("java/lang/NullPointerException")),
        Void => Err("void value".into()),
    }
}

fn generic_json_to_java(vm: &mut Vm, gson: Value, value: &Json, depth: usize) -> Result<Value> {
    if depth > JSON_DEPTH {
        return Err("json depth".into());
    }
    Ok(match value {
        Json::Null => Null,
        Json::Bool(b) => boxed_value(vm, "java/lang/Boolean", I(*b as i32))?,
        Json::String(s) => vm.string(s)?,
        Json::Number(n) => {
            let policy = config_value(vm, gson, "#objectToNumberStrategy");
            let policy = if policy == Null {
                "DOUBLE".to_owned()
            } else {
                vm.text(policy)?.to_owned()
            };
            let text = n.to_string();
            match policy.as_str() {
                "LAZILY_PARSED_NUMBER" => {
                    let number = vm.named(LAZILY_PARSED_NUMBER, &text)?;
                    let value = vm.string(&text)?;
                    vm.set(number, "#value", value)?;
                    number
                }
                "BIG_DECIMAL" => {
                    let number = vm.named("java/math/BigDecimal", &text)?;
                    let value = vm.string(&text)?;
                    vm.set(number, "#value", value)?;
                    number
                }
                "LONG_OR_DOUBLE" => {
                    if let Some(i) = n.as_i64() {
                        boxed_value(vm, "java/lang/Long", J(i))?
                    } else {
                        boxed_value(vm, "java/lang/Double", D(n.as_f64().unwrap_or(0.0)))?
                    }
                }
                _ => boxed_value(vm, "java/lang/Double", D(n.as_f64().unwrap_or(0.0)))?,
            }
        }
        Json::Array(items) => {
            let mut values = Vec::new();
            for item in items {
                values.push(generic_json_to_java(vm, gson, item, depth + 1)?);
            }
            vm.sequence("java/util/ArrayList", &values)?
        }
        Json::Object(map) => {
            let mut values = Vec::new();
            for (key, item) in map {
                values.push(vm.string(key)?);
                values.push(generic_json_to_java(vm, gson, item, depth + 1)?);
            }
            vm.sequence("java/util/LinkedHashMap", &values)?
        }
    })
}

fn enum_constant(vm: &mut Vm, class: &str, name: &str, ordinal: usize) -> Result<Value> {
    let value = vm.intern(class, name)?;
    if vm.obj(value)?.get("#name").is_none() {
        let name_value = vm.string(name)?;
        vm.set(value, "#name", name_value)?;
        vm.set(value, "#ordinal", I(ordinal as i32))?;
    }
    Ok(value)
}

fn enum_constant_by_name(vm: &mut Vm, class: &str, name: &str) -> Result<Value> {
    let Some(file) = vm.classes.file(class) else {
        return Ok(Null);
    };
    let fields: Vec<(usize, String)> = file
        .fields
        .iter()
        .enumerate()
        .filter(|(_, field)| field.access & 0x4000 != 0)
        .map(|(index, field)| (index, field.name.clone()))
        .collect();
    for (ordinal, (index, field_name)) in fields.iter().enumerate() {
        let mut names = vec![field_name.clone()];
        if let Some(annotations) = vm.classes.field_annotations(class, *index) {
            for annotation in annotations {
                if class_name(&annotation.kind) == SERIALIZED_NAME {
                    if let Some(value) = annotation_value_string(annotation, "value") {
                        names.push(value);
                    }
                    names.extend(annotation_value_strings(annotation, "alternate"));
                }
            }
        }
        if names.iter().any(|candidate| candidate == name) {
            return enum_constant(vm, class, field_name, ordinal);
        }
    }
    Ok(Null)
}

fn enum_serialized_name(vm: &Vm, class: &str, name: &str) -> String {
    let Some(file) = vm.classes.file(class) else {
        return name.to_owned();
    };
    for (index, field) in file.fields.iter().enumerate() {
        if field.access & 0x4000 != 0 && field.name == name {
            if let Some(annotations) = vm.classes.field_annotations(class, index) {
                for annotation in annotations {
                    if class_name(&annotation.kind) == SERIALIZED_NAME {
                        if let Some(value) = annotation_value_string(annotation, "value") {
                            return value;
                        }
                    }
                }
            }
        }
    }
    name.to_owned()
}

fn enum_name_of(vm: &Vm, value: Value) -> Result<String> {
    if let Some(name) = vm.obj(value)?.get("#name") {
        if name != Null {
            return Ok(vm.text(name)?.to_owned());
        }
    }
    Ok(vm.text(value)?.to_owned())
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + i64::from(m <= 2), m, d)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = year - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn local_parts(millis: i64, offset_seconds: i32) -> (i64, i64, i64, i64, i64, i64, i64, i64) {
    let local = millis + i64::from(offset_seconds) * 1000;
    let days = local.div_euclid(86_400_000);
    let rem = local.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    (
        year,
        month,
        day,
        rem / 3_600_000,
        (rem % 3_600_000) / 60_000,
        (rem % 60_000) / 1000,
        rem % 1000,
        (days + 4).rem_euclid(7),
    )
}

fn local_to_millis(
    year: i64,
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
    millis: i64,
    tz: &hzr_java_runtime::timezone::TimeZoneData,
) -> i64 {
    let year = year + (month - 1).div_euclid(12);
    let month = (month - 1).rem_euclid(12) + 1;
    let naive = days_from_civil(year, month, 1) * 86_400_000
        + (day - 1) * 86_400_000
        + hour * 3_600_000
        + minute * 60_000
        + second * 1000
        + millis;
    let offset = tz.offset_at_millis(naive);
    let candidate = naive - i64::from(offset) * 1000;
    let adjusted = tz.offset_at_millis(candidate);
    if adjusted == offset {
        candidate
    } else {
        naive - i64::from(adjusted) * 1000
    }
}

fn format_offset(offset_seconds: i32, colon: bool, z_for_zero: bool) -> String {
    if offset_seconds == 0 && z_for_zero {
        return "Z".into();
    }
    let sign = if offset_seconds < 0 { '-' } else { '+' };
    let abs = offset_seconds.unsigned_abs();
    let hours = abs / 3600;
    let minutes = (abs % 3600) / 60;
    if colon {
        format!("{sign}{hours:02}:{minutes:02}")
    } else {
        format!("{sign}{hours:02}{minutes:02}")
    }
}

fn format_offset_x(offset_seconds: i32, count: usize) -> String {
    if offset_seconds == 0 {
        return "Z".into();
    }
    let sign = if offset_seconds < 0 { '-' } else { '+' };
    let abs = offset_seconds.unsigned_abs();
    let hours = abs / 3600;
    let minutes = (abs % 3600) / 60;
    match count {
        1 if minutes == 0 => format!("{sign}{hours:02}"),
        1 => format!("{sign}{hours:02}{minutes:02}"),
        2 => format!("{sign}{hours:02}{minutes:02}"),
        _ => format!("{sign}{hours:02}:{minutes:02}"),
    }
}

fn timezone_value(vm: &mut Vm, id: &str) -> Result<Value> {
    let data = hzr_java_runtime::timezone::for_id(id);
    let canonical = data.id().to_owned();
    let tz = vm.intern("java/util/TimeZone", &canonical)?;
    let value = vm.string(&canonical)?;
    vm.set(tz, "#id", value)?;
    Ok(tz)
}

fn calendar_timezone(vm: &mut Vm, cal: Value) -> hzr_java_runtime::timezone::TimeZoneData {
    let id = vm
        .obj(cal)
        .ok()
        .and_then(|obj| obj.get("#timezone"))
        .filter(|tz| *tz != Null)
        .and_then(|tz| vm.obj(tz).ok().and_then(|obj| obj.get("#id")))
        .filter(|id| *id != Null)
        .and_then(|id| vm.text(id).ok().map(str::to_owned));
    if let Some(id) = id {
        return hzr_java_runtime::timezone::for_id(&id);
    }
    vm.timezone()
}

fn format_date_millis(
    millis: i64,
    pattern: Option<&str>,
    tz: &hzr_java_runtime::timezone::TimeZoneData,
) -> String {
    let offset = tz.offset_at_millis(millis);
    let (year, month, day, hour, minute, second, ms, weekday) = local_parts(millis, offset);
    let pattern = pattern.unwrap_or("yyyy-MM-dd'T'HH:mm:ss.SSS'Z'");
    let mut out = String::new();
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\'' {
            while let Some(next) = chars.next() {
                if next == '\'' {
                    break;
                }
                out.push(next);
            }
            continue;
        }
        let mut token = c.to_string();
        while chars.peek() == Some(&c) {
            token.push(chars.next().unwrap());
        }
        let hour12 = if hour % 12 == 0 { 12 } else { hour % 12 };
        match token.as_str() {
            "yyyy" => out.push_str(&format!("{year:04}")),
            "yy" => out.push_str(&format!("{:02}", year.rem_euclid(100))),
            "MMMM" => out.push_str(month_name(month, true)),
            "MMM" => out.push_str(month_name(month, false)),
            "MM" => out.push_str(&format!("{month:02}")),
            "M" => out.push_str(&format!("{month}")),
            "dd" => out.push_str(&format!("{day:02}")),
            "d" => out.push_str(&format!("{day}")),
            "EEEE" => out.push_str(weekday_name(weekday as usize, true)),
            "EEE" => out.push_str(weekday_name(weekday as usize, false)),
            "HH" => out.push_str(&format!("{hour:02}")),
            "H" => out.push_str(&format!("{hour}")),
            "hh" => out.push_str(&format!("{hour12:02}")),
            "h" => out.push_str(&format!("{hour12}")),
            "mm" => out.push_str(&format!("{minute:02}")),
            "m" => out.push_str(&format!("{minute}")),
            "ss" => out.push_str(&format!("{second:02}")),
            "s" => out.push_str(&format!("{second}")),
            "SSS" => out.push_str(&format!("{ms:03}")),
            "a" => out.push_str(if hour < 12 { "AM" } else { "PM" }),
            "Z" => out.push_str(&format_offset(offset, false, false)),
            "X" => out.push_str(&format_offset_x(offset, 1)),
            "XX" => out.push_str(&format_offset_x(offset, 2)),
            "XXX" => out.push_str(&format_offset_x(offset, 3)),
            "z" | "zz" | "zzz" => {
                let dst = tz
                    .type_at_seconds(millis.div_euclid(1000))
                    .is_some_and(|t| t.is_dst);
                out.push_str(&tz.display_name(dst, 0));
            }
            "zzzz" => {
                let dst = tz
                    .type_at_seconds(millis.div_euclid(1000))
                    .is_some_and(|t| t.is_dst);
                out.push_str(&tz.display_name(dst, 1));
            }
            _ => out.push_str(&token),
        }
    }
    out
}

fn read_digits(text: &str, at: usize, min: usize, max: usize) -> Option<(i64, usize)> {
    let bytes = text.as_bytes();
    let mut end = at;
    while end < bytes.len() && end - at < max && bytes[end].is_ascii_digit() {
        end += 1;
    }
    if end - at < min {
        return None;
    }
    Some((text.get(at..end)?.parse::<i64>().ok()?, end))
}

fn parse_month_at(text: &str, at: usize) -> Option<(i64, usize)> {
    let rest = text.get(at..)?;
    const NAMES: [(&str, i64); 12] = [
        ("January", 1),
        ("February", 2),
        ("March", 3),
        ("April", 4),
        ("May", 5),
        ("June", 6),
        ("July", 7),
        ("August", 8),
        ("September", 9),
        ("October", 10),
        ("November", 11),
        ("December", 12),
    ];
    let mut best: Option<(usize, i64)> = None;
    for (name, month) in NAMES {
        for candidate in [name, &name[..3]] {
            if rest.len() >= candidate.len()
                && rest[..candidate.len()].eq_ignore_ascii_case(candidate)
                && best.is_none_or(|(len, _)| candidate.len() > len)
            {
                best = Some((candidate.len(), month));
            }
        }
    }
    best.map(|(len, month)| (month, at + len))
}

fn parse_weekday_at(text: &str, at: usize) -> Option<usize> {
    let rest = text.get(at..)?;
    const NAMES: [(&str, &str); 7] = [
        ("Sunday", "Sun"),
        ("Monday", "Mon"),
        ("Tuesday", "Tue"),
        ("Wednesday", "Wed"),
        ("Thursday", "Thu"),
        ("Friday", "Fri"),
        ("Saturday", "Sat"),
    ];
    let mut best: Option<usize> = None;
    for (full, short) in NAMES {
        for candidate in [full, short] {
            if rest.len() >= candidate.len()
                && rest[..candidate.len()].eq_ignore_ascii_case(candidate)
                && best.is_none_or(|len| candidate.len() > len)
            {
                best = Some(candidate.len());
            }
        }
    }
    best.map(|len| at + len)
}

fn parse_ampm_at(text: &str, at: usize) -> Option<(bool, usize)> {
    let rest = text.get(at..)?;
    if rest.len() >= 2 {
        let candidate = &rest[..2];
        if candidate.eq_ignore_ascii_case("AM") {
            return Some((false, at + 2));
        }
        if candidate.eq_ignore_ascii_case("PM") {
            return Some((true, at + 2));
        }
    }
    None
}

fn parse_offset_at(text: &str, at: usize) -> Option<(i32, usize)> {
    let bytes = text.as_bytes();
    let first = *bytes.get(at)?;
    if first == b'Z' || first == b'z' {
        return Some((0, at + 1));
    }
    if first != b'+' && first != b'-' {
        return None;
    }
    let sign = if first == b'-' { -1 } else { 1 };
    let rest = text.get(at + 1..)?;
    let mut digits = String::new();
    let mut consumed = 0usize;
    for (index, ch) in rest.char_indices() {
        if ch.is_ascii_digit() {
            digits.push(ch);
            consumed = index + ch.len_utf8();
        } else if ch == ':' && digits.len() == 2 {
            consumed = index + 1;
        } else {
            break;
        }
    }
    let (hours, minutes) = match digits.len() {
        2 => (digits.parse::<i32>().ok()?, 0),
        4 => (
            digits[..2].parse::<i32>().ok()?,
            digits[2..].parse::<i32>().ok()?,
        ),
        _ => return None,
    };
    if hours > 23 || minutes > 59 {
        return None;
    }
    Some((sign * (hours * 3600 + minutes * 60), at + 1 + consumed))
}

fn parse_zone_name(
    text: &str,
    at: usize,
    tz: &hzr_java_runtime::timezone::TimeZoneData,
) -> Option<(i32, usize)> {
    let rest = text.get(at..)?;
    if rest.len() >= 3 {
        let prefix = &rest[..3];
        if prefix.eq_ignore_ascii_case("GMT") || prefix.eq_ignore_ascii_case("UTC") {
            let after = &rest[3..];
            if after.is_empty() || after.starts_with(|c: char| !c.is_ascii_alphanumeric()) {
                if let Some((offset, consumed)) = parse_offset_at(rest, 3) {
                    return Some((offset, at + consumed));
                }
                if after.is_empty() || after.starts_with(|c: char| !c.is_ascii_alphanumeric()) {
                    return Some((0, at + 3));
                }
            }
        }
    }
    let mut candidates: Vec<(String, i32)> = Vec::new();
    candidates.push(("Coordinated Universal Time".into(), 0));
    candidates.push(("Greenwich Mean Time".into(), 0));
    candidates.push(("UTC".into(), 0));
    candidates.push(("GMT".into(), 0));
    for (name, offset) in tz.abbreviations() {
        candidates.push((name, offset));
    }
    let raw = tz.raw_offset();
    let dst = raw + tz.dst_savings();
    for (daylight, offset) in [(false, raw), (true, dst)] {
        for style in [0, 1] {
            let name = tz.display_name(daylight, style);
            if !name.is_empty() {
                candidates.push((name, offset));
            }
        }
    }
    candidates.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
    for (name, offset) in candidates {
        if rest.len() >= name.len() && rest[..name.len()].eq_ignore_ascii_case(&name) {
            return Some((offset, at + name.len()));
        }
    }
    None
}

fn parse_date_millis(
    text: &str,
    pattern: Option<&str>,
    tz: &hzr_java_runtime::timezone::TimeZoneData,
) -> Option<i64> {
    if let Ok(millis) = text.parse::<i64>() {
        return Some(millis);
    }
    let normalized = text.replace('\u{202f}', " ");
    let pattern = pattern.unwrap_or("yyyy-MM-dd'T'HH:mm:ss.SSS'Z'");
    let mut year = 1970i64;
    let mut month = 1i64;
    let mut day = 1i64;
    let mut hour = 0i64;
    let mut minute = 0i64;
    let mut second = 0i64;
    let mut millis = 0i64;
    let mut ampm: Option<bool> = None;
    let mut explicit_offset: Option<i32> = None;
    let mut at = 0usize;
    let bytes = normalized.as_bytes();
    let mut tokens = pattern.chars().peekable();
    while let Some(c) = tokens.next() {
        if c == '\'' {
            while let Some(next) = tokens.next() {
                if next == '\'' {
                    break;
                }
                if bytes.get(at).copied() == Some(next as u8) {
                    at += 1;
                } else {
                    return None;
                }
            }
            continue;
        }
        let mut token = c.to_string();
        while tokens.peek() == Some(&c) {
            token.push(tokens.next().unwrap());
        }
        match token.as_str() {
            "yyyy" => {
                let (value, next) = read_digits(&normalized, at, 4, 4)?;
                year = value;
                at = next;
            }
            "yy" => {
                let (value, next) = read_digits(&normalized, at, 2, 2)?;
                year = if value >= 46 { 1900 + value } else { 2000 + value };
                at = next;
            }
            "MMMM" | "MMM" => {
                let (value, next) = parse_month_at(&normalized, at)?;
                month = value;
                at = next;
            }
            "MM" => {
                let (value, next) = read_digits(&normalized, at, 2, 2)?;
                month = value;
                at = next;
            }
            "M" => {
                let (value, next) = read_digits(&normalized, at, 1, 2)?;
                month = value;
                at = next;
            }
            "dd" => {
                let (value, next) = read_digits(&normalized, at, 2, 2)?;
                day = value;
                at = next;
            }
            "d" => {
                let (value, next) = read_digits(&normalized, at, 1, 2)?;
                day = value;
                at = next;
            }
            "EEEE" | "EEE" => {
                at = parse_weekday_at(&normalized, at)?;
            }
            "HH" => {
                let (value, next) = read_digits(&normalized, at, 2, 2)?;
                hour = value;
                at = next;
            }
            "H" => {
                let (value, next) = read_digits(&normalized, at, 1, 2)?;
                hour = value;
                at = next;
            }
            "hh" => {
                let (value, next) = read_digits(&normalized, at, 2, 2)?;
                hour = value;
                at = next;
            }
            "h" => {
                let (value, next) = read_digits(&normalized, at, 1, 2)?;
                hour = value;
                at = next;
            }
            "mm" => {
                let (value, next) = read_digits(&normalized, at, 2, 2)?;
                minute = value;
                at = next;
            }
            "m" => {
                let (value, next) = read_digits(&normalized, at, 1, 2)?;
                minute = value;
                at = next;
            }
            "ss" => {
                let (value, next) = read_digits(&normalized, at, 2, 2)?;
                second = value;
                at = next;
            }
            "s" => {
                let (value, next) = read_digits(&normalized, at, 1, 2)?;
                second = value;
                at = next;
            }
            "SSS" => {
                let (value, next) = read_digits(&normalized, at, 3, 3)?;
                millis = value;
                at = next;
            }
            "S" => {
                let (value, next) = read_digits(&normalized, at, 1, 3)?;
                let digits = next - at;
                millis = value * 10i64.pow((3 - digits) as u32);
                at = next;
            }
            "a" => {
                let (value, next) = parse_ampm_at(&normalized, at)?;
                ampm = Some(value);
                at = next;
            }
            "Z" => {
                let (offset, next) = parse_offset_at(&normalized, at)?;
                explicit_offset = Some(offset);
                at = next;
            }
            "X" | "XX" | "XXX" => {
                let (offset, next) = parse_offset_at(&normalized, at)?;
                explicit_offset = Some(offset);
                at = next;
            }
            "z" | "zz" | "zzz" | "zzzz" => {
                let (offset, next) = parse_zone_name(&normalized, at, tz)?;
                explicit_offset = Some(offset);
                at = next;
            }
            _ => {
                if bytes.get(at).copied() == Some(c as u8) {
                    at += 1;
                } else {
                    return None;
                }
            }
        }
    }
    if at != normalized.len() {
        return None;
    }
    if let Some(pm) = ampm {
        hour = (hour % 12) + if pm { 12 } else { 0 };
    }
    let naive = days_from_civil(year, month, day) * 86_400_000
        + hour * 3_600_000
        + minute * 60_000
        + second * 1000
        + millis;
    Some(if let Some(offset) = explicit_offset {
        naive - i64::from(offset) * 1000
    } else {
        local_to_millis(year, month, day, hour, minute, second, millis, tz)
    })
}

fn month_name(month: i64, full: bool) -> &'static str {
    const FULL: [&str; 12] = [
        "January", "February", "March", "April", "May", "June", "July", "August",
        "September", "October", "November", "December",
    ];
    const SHORT: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let index = (month - 1).rem_euclid(12) as usize;
    if full { FULL[index] } else { SHORT[index] }
}

fn weekday_name(weekday: usize, full: bool) -> &'static str {
    const FULL: [&str; 7] = [
        "Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday",
    ];
    const SHORT: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    if full { FULL[weekday % 7] } else { SHORT[weekday % 7] }
}

fn format_time_12(
    hour: i64,
    minute: i64,
    second: i64,
    style: i32,
    millis: i64,
    tz: &hzr_java_runtime::timezone::TimeZoneData,
) -> String {
    let hour12 = if hour % 12 == 0 { 12 } else { hour % 12 };
    let ampm = if hour < 12 { "AM" } else { "PM" };
    let time = if style == 3 {
        format!("{hour12}:{minute:02}")
    } else {
        format!("{hour12}:{minute:02}:{second:02}")
    };
    let zone = match style {
        0 => {
            let dst = tz
                .type_at_seconds(millis.div_euclid(1000))
                .is_some_and(|t| t.is_dst);
            format!(" {}", tz.display_name(dst, 1))
        }
        1 => {
            let dst = tz
                .type_at_seconds(millis.div_euclid(1000))
                .is_some_and(|t| t.is_dst);
            format!(" {}", tz.display_name(dst, 0))
        }
        _ => String::new(),
    };
    format!("{time}\u{202f}{ampm}{zone}")
}

fn format_date_style(
    millis: i64,
    date_style: i32,
    time_style: i32,
    tz: &hzr_java_runtime::timezone::TimeZoneData,
) -> String {
    let offset = tz.offset_at_millis(millis);
    let (year, month, day, hour, minute, second, _, weekday) = local_parts(millis, offset);
    let date = match date_style {
        0 => format!(
            "{}, {} {}, {year}",
            weekday_name(weekday as usize, true),
            month_name(month, true),
            day
        ),
        1 => format!("{} {}, {year}", month_name(month, true), day),
        2 => format!("{} {}, {year}", month_name(month, false), day),
        3 => format!("{month}/{day}/{:02}", year.rem_euclid(100)),
        _ => format!("{} {}, {year}", month_name(month, false), day),
    };
    let time = format_time_12(hour, minute, second, time_style, millis, tz);
    format!("{date}, {time}")
}

fn parse_month_name(text: &str) -> Option<i64> {
    let lower = text.to_ascii_lowercase();
    const NAMES: [(&str, i64); 12] = [
        ("january", 1),
        ("february", 2),
        ("march", 3),
        ("april", 4),
        ("may", 5),
        ("june", 6),
        ("july", 7),
        ("august", 8),
        ("september", 9),
        ("october", 10),
        ("november", 11),
        ("december", 12),
    ];
    for (name, month) in NAMES {
        if lower == name || (lower.len() == 3 && name.starts_with(&lower)) {
            return Some(month);
        }
    }
    None
}

fn parse_time_12(text: &str) -> Option<(i64, i64, i64, String)> {
    let mut parts = text.split_whitespace();
    let clock = parts.next()?;
    let mut clock_parts = clock.split(':');
    let hour12 = clock_parts.next()?.parse::<i64>().ok()?;
    let minute = clock_parts.next()?.parse::<i64>().ok()?;
    let second = clock_parts.next().and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
    let ampm = parts.next()?;
    let mut hour = hour12 % 12;
    if ampm.eq_ignore_ascii_case("PM") {
        hour += 12;
    }
    let zone = parts.collect::<Vec<_>>().join(" ");
    Some((hour, minute, second, zone))
}

fn parse_date_style(
    text: &str,
    date_style: i32,
    time_style: i32,
    tz: &hzr_java_runtime::timezone::TimeZoneData,
) -> Option<i64> {
    let normalized = text.replace('\u{202f}', " ");
    let (date_part, time_part) = normalized.rsplit_once(", ")?;
    let date_part = if let Some((first, rest)) = date_part.split_once(", ") {
        let lower = first.to_ascii_lowercase();
        let weekday = matches!(
            lower.as_str(),
            "sunday" | "monday" | "tuesday" | "wednesday" | "thursday" | "friday" | "saturday"
                | "sun" | "mon" | "tue" | "wed" | "thu" | "fri" | "sat"
        );
        if weekday { rest } else { date_part }
    } else {
        date_part
    };
    let (year, month, day) = if let Some(month) = date_part
        .split_whitespace()
        .next()
        .and_then(parse_month_name)
    {
        let mut tokens = date_part.split_whitespace();
        let _ = tokens.next();
        let day = tokens.next()?.trim_end_matches(',').parse::<i64>().ok()?;
        let year = tokens.next()?.parse::<i64>().ok()?;
        (year, month, day)
    } else {
        let mut parts = date_part.split('/');
        let month = parts.next()?.parse::<i64>().ok()?;
        let day = parts.next()?.parse::<i64>().ok()?;
        let year = parts.next()?.parse::<i64>().ok()?;
        let year = if year < 100 {
            if year >= 46 { 1900 + year } else { 2000 + year }
        } else {
            year
        };
        (year, month, day)
    };
    let (hour, minute, second, zone) = parse_time_12(time_part)?;
    let explicit_offset = if zone.is_empty() {
        None
    } else {
        let (offset, consumed) = parse_zone_name(&zone, 0, tz)?;
        if consumed != zone.len() {
            return None;
        }
        Some(offset)
    };
    let _ = (date_style, time_style);
    let naive = days_from_civil(year, month, day) * 86_400_000
        + hour * 3_600_000
        + minute * 60_000
        + second * 1000;
    Some(if let Some(offset) = explicit_offset {
        naive - i64::from(offset) * 1000
    } else {
        local_to_millis(year, month, day, hour, minute, second, 0, tz)
    })
}

fn parse_iso8601(
    text: &str,
    tz: &hzr_java_runtime::timezone::TimeZoneData,
) -> Option<i64> {
    let text = text.trim();
    let bytes = text.as_bytes();
    let mut at = 0usize;
    let (year, next) = read_digits(text, at, 4, 4)?;
    at = next;
    if bytes.get(at) != Some(&b'-') {
        return None;
    }
    at += 1;
    let (month, next) = read_digits(text, at, 2, 2)?;
    at = next;
    if bytes.get(at) != Some(&b'-') {
        return None;
    }
    at += 1;
    let (day, next) = read_digits(text, at, 2, 2)?;
    at = next;
    if at >= bytes.len() {
        return Some(local_to_millis(year, month, day, 0, 0, 0, 0, tz));
    }
    if bytes[at] != b'T' && bytes[at] != b't' && bytes[at] != b' ' {
        return None;
    }
    at += 1;
    let (hour, next) = read_digits(text, at, 2, 2)?;
    at = next;
    if bytes.get(at) != Some(&b':') {
        return None;
    }
    at += 1;
    let (minute, next) = read_digits(text, at, 2, 2)?;
    at = next;
    let mut second = 0i64;
    if bytes.get(at) == Some(&b':') {
        at += 1;
        let (value, next) = read_digits(text, at, 2, 2)?;
        second = value;
        at = next;
    }
    let mut millis = 0i64;
    if bytes.get(at) == Some(&b'.') {
        at += 1;
        let start = at;
        while at < bytes.len() && bytes[at].is_ascii_digit() {
            at += 1;
        }
        if at == start {
            return None;
        }
        let digits = &text[start..at];
        let mut value = 0i64;
        for index in 0..3 {
            value = value * 10 + digits.as_bytes().get(index).map_or(0, |b| i64::from(b - b'0'));
        }
        millis = value;
    }
    let explicit_offset = if at < bytes.len() {
        let (offset, next) = parse_offset_at(text, at)?;
        at = next;
        Some(offset)
    } else {
        None
    };
    if at != bytes.len() {
        return None;
    }
    let naive = days_from_civil(year, month, day) * 86_400_000
        + hour * 3_600_000
        + minute * 60_000
        + second * 1000
        + millis;
    Some(if let Some(offset) = explicit_offset {
        naive - i64::from(offset) * 1000
    } else {
        local_to_millis(year, month, day, hour, minute, second, millis, tz)
    })
}

fn field_excluded(
    h: &mut Host,
    vm: &mut Vm,
    gson: Value,
    meta: &FieldMeta,
    serialize: bool,
) -> Result<bool> {
    if meta.access & 0x1000 != 0 {
        return Ok(true);
    }
    let exclude_modifiers = config_int(vm, gson, "#excludeModifiers", 0x88) as u16;
    if meta.access & exclude_modifiers != 0 {
        return Ok(true);
    }
    let require_expose = config_int(vm, gson, "#excludeFieldsWithoutExpose", 0) != 0;
    if require_expose {
        let expose = meta.annotation(EXPOSE);
        if let Some(annotation) = expose {
            let flag = if serialize {
                annotation_value_bool(annotation, "serialize", true)
            } else {
                annotation_value_bool(annotation, "deserialize", true)
            };
            if !flag {
                return Ok(true);
            }
        } else {
            return Ok(true);
        }
    }
    let version = config_double(vm, gson, "#version", 0.0);
    if version != 0.0 {
        if let Some(annotation) = meta.annotation(SINCE) {
            if annotation_value_double(annotation, "value").is_some_and(|since| since > version) {
                return Ok(true);
            }
        }
        if let Some(annotation) = meta.annotation(UNTIL) {
            if annotation_value_double(annotation, "value").is_some_and(|until| until <= version) {
                return Ok(true);
            }
        }
    }
    let strategies = list_get(
        vm,
        gson,
        if serialize {
            "#serExclusions"
        } else {
            "#deserExclusions"
        },
    );
    if !strategies.is_empty() {
        let attributes = field_attributes_for(vm, meta)?;
        for strategy in strategies {
            if invoke_guest_exclusion_field(h, vm, strategy, attributes)? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn class_excluded(h: &mut Host, vm: &mut Vm, gson: Value, class: &str, serialize: bool) -> Result<bool> {
    let strategies = list_get(
        vm,
        gson,
        if serialize {
            "#serExclusions"
        } else {
            "#deserExclusions"
        },
    );
    if strategies.is_empty() {
        return Ok(false);
    }
    let class_value = vm.intern("java/lang/Class", class)?;
    for strategy in strategies {
        if invoke_guest_exclusion_class(h, vm, strategy, class_value)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn field_serialized_name(
    h: &mut Host,
    vm: &mut Vm,
    gson: Value,
    meta: &FieldMeta,
) -> Result<String> {
    if let Some(annotation) = meta.annotation(SERIALIZED_NAME) {
        if let Some(value) = annotation_value_string(annotation, "value") {
            return Ok(value);
        }
    }
    let strategy = config_value(vm, gson, "#fieldNamingStrategy");
    if strategy == Null {
        return Ok(meta.name.clone());
    }
    if vm.kind(strategy).ok() == Some(FIELD_NAMING_POLICY) {
        let policy = vm.text(strategy)?.to_owned();
        return Ok(apply_field_naming_policy(&policy, &meta.name));
    }
    let field = field_object(vm, meta)?;
    invoke_guest_field_naming(h, vm, strategy, field)
}

fn field_alternate_names(
    h: &mut Host,
    vm: &mut Vm,
    gson: Value,
    meta: &FieldMeta,
) -> Result<Vec<String>> {
    let mut out = Vec::new();
    if let Some(annotation) = meta.annotation(SERIALIZED_NAME) {
        out.extend(annotation_value_strings(annotation, "alternate"));
    }
    let strategy = config_value(vm, gson, "#fieldNamingStrategy");
    if strategy != Null && vm.kind(strategy).ok() != Some(FIELD_NAMING_POLICY) {
        let field = field_object(vm, meta)?;
        out.extend(invoke_guest_field_naming_alternates(h, vm, strategy, field)?);
    }
    Ok(out)
}

fn instance_creator_for(
    h: &mut Host,
    vm: &mut Vm,
    gson: Value,
    ty: &JType,
) -> Result<Option<Value>> {
    let creators = list_get(vm, gson, "#instanceCreators");
    for pair in creators.chunks_exact(2) {
        if let Ok(registered) = type_from_value(vm, pair[0]) {
            if registered.signature() == ty.signature()
                || registered.raw_name() == ty.raw_name()
            {
                let value = invoke_guest_instance_creator(h, vm, pair[1], ty)?;
                return Ok(Some(value));
            }
        }
    }
    Ok(None)
}

fn construct_instance(
    h: &mut Host,
    vm: &mut Vm,
    gson: Value,
    raw: &str,
    block_inaccessible: bool,
) -> Result<Value> {
    if let Some(creator) = instance_creator_for(h, vm, gson, &JType::class(raw))? {
        return Ok(creator);
    }
    if vm.classes.contains(raw) {
        let has_default = vm
            .classes
            .file(raw)
            .is_some_and(|file| file.methods.iter().any(|m| m.name == "<init>" && m.descriptor == "()V"));
        if has_default {
            if block_inaccessible && !constructor_is_accessible(vm, raw) {
                return Err(vm.exception(JSON_IO_EXCEPTION));
            }
            return vm.construct(h, raw, "()V", &[]);
        }
        if block_inaccessible {
            return Err(vm.exception(JSON_IO_EXCEPTION));
        }
        if config_int(vm, gson, "#useJdkUnsafe", 1) != 0 {
            return vm.alloc(raw);
        }
        return Err(vm.exception(JSON_IO_EXCEPTION));
    }
    Err(Error::new(format!("unloaded class {raw}")))
}

fn is_non_static_inner(vm: &Vm, raw: &str) -> bool {
    if vm.classes.enclosing_class(raw).is_some() {
        return vm.classes.class_access(raw).unwrap_or(0) & 0x8 == 0;
    }
    raw.contains('$')
        && class_fields_meta(vm, raw)
            .iter()
            .any(|meta| meta.name.starts_with("this$"))
}

fn serialize_reflective(
    h: &mut Host,
    vm: &mut Vm,
    gson: Value,
    adapter: Value,
    ty: &JType,
    writer: Value,
    value: Value,
) -> Result<()> {
    if value == Null {
        return writer_null(vm, writer);
    }
    let raw = ty.raw_name();
    let block_inaccessible = config_int(vm, adapter, "#block_inaccessible", 0) != 0;
    if class_excluded(h, vm, gson, &raw, true)? {
        return writer_null(vm, writer);
    }
    if config_int(vm, gson, "#disableInnerClassSerialization", 0) != 0
        && is_non_static_inner(vm, &raw)
    {
        return writer_null(vm, writer);
    }
    if !vm.classes.contains(&raw) {
        writer_begin(vm, writer, 0)?;
        let fields = vm.obj(value)?.fields.clone();
        for (name, field_value) in fields {
            if name.starts_with('#') || field_value == Null {
                continue;
            }
            writer_set_name(vm, writer, &name)?;
            let runtime = vm.kind(field_value).ok().map(type_from_class_name);
            let field_ty = runtime.clone().unwrap_or_else(JType::object);
            let adapter = resolve_adapter(h, vm, gson, &field_ty)?;
            adapter_write(h, vm, gson, adapter, &field_ty, writer, field_value)?;
        }
        return writer_end(vm, writer, 0);
    }
    writer_begin(vm, writer, 0)?;
    let fields = class_fields_meta(vm, &raw);
    for meta in fields {
        if field_excluded(h, vm, gson, &meta, true)? {
            continue;
        }
        if block_inaccessible && !field_is_accessible(vm, &meta) {
            return Err(vm.exception(JSON_IO_EXCEPTION));
        }
        let name = field_serialized_name(h, vm, gson, &meta)?;
        let field_value = vm
            .obj(value)?
            .get(&meta.name)
            .unwrap_or_else(|| Value::default_for(&meta.descriptor).unwrap_or(Null));
        writer_set_name(vm, writer, &name)?;
        let field_ty = meta.ty(vm, ty);
        let mut adapter = adapter_for_field(h, vm, gson, &meta, &field_ty)?;
        let mut write_ty = field_ty.clone();
        if field_value != Null && adapter_is_reflective(vm, adapter) {
            if let Ok(runtime_class) = vm.kind(field_value) {
                if runtime_class != field_ty.raw_name() {
                    let runtime_ty = type_from_class_name(runtime_class);
                    if let Ok(runtime_adapter) = resolve_adapter(h, vm, gson, &runtime_ty) {
                        adapter = runtime_adapter;
                        write_ty = runtime_ty;
                    }
                }
            }
        }
        let boxed = box_for_descriptor(vm, field_value, &meta.descriptor)?;
        adapter_write(h, vm, gson, adapter, &write_ty, writer, boxed)?;
    }
    writer_end(vm, writer, 0)
}

fn deserialize_reflective(
    h: &mut Host,
    vm: &mut Vm,
    gson: Value,
    adapter: Value,
    ty: &JType,
    reader: Value,
) -> Result<Value> {
    let raw = ty.raw_name();
    let block_inaccessible = config_int(vm, adapter, "#block_inaccessible", 0) != 0;
    if class_excluded(h, vm, gson, &raw, false)? {
        reader_skip_value(vm, reader)?;
        return Ok(Null);
    }
    if config_int(vm, gson, "#disableInnerClassSerialization", 0) != 0
        && is_non_static_inner(vm, &raw)
    {
        reader_skip_value(vm, reader)?;
        return Ok(Null);
    }
    let Some(token) = reader_peek_token(vm, reader)? else {
        return Err(vm.exception("java/io/EOFException"));
    };
    if token.kind == TOKEN_NULL {
        reader_consume_token(vm, reader)?;
        return Ok(Null);
    }
    if token.kind != TOKEN_BEGIN_OBJECT {
        return Err(vm.exception(JSON_SYNTAX_EXCEPTION));
    }
    reader_consume_token(vm, reader)?;
    let object = construct_instance(h, vm, gson, &raw, block_inaccessible)?;
    let mut fields = HashMap::new();
    for meta in class_fields_meta(vm, &raw) {
        if field_excluded(h, vm, gson, &meta, false)? {
            continue;
        }
        if block_inaccessible && !field_is_accessible(vm, &meta) {
            return Err(vm.exception(JSON_IO_EXCEPTION));
        }
        let primary = field_serialized_name(h, vm, gson, &meta)?;
        fields.entry(primary).or_insert_with(|| meta.clone());
        for alternate in field_alternate_names(h, vm, gson, &meta)? {
            fields.entry(alternate).or_insert_with(|| meta.clone());
        }
    }
    loop {
        let Some(token) = reader_peek_token(vm, reader)? else {
            return Err(vm.exception("java/io/EOFException"));
        };
        if token.kind == TOKEN_END_OBJECT {
            reader_consume_token(vm, reader)?;
            break;
        }
        if token.kind != TOKEN_NAME {
            return Err(vm.exception(JSON_SYNTAX_EXCEPTION));
        }
        let name = reader_consume_token(vm, reader)?.map(|t| t.text).unwrap_or_default();
        if let Some(meta) = fields.get(&name).cloned() {
            let field_ty = meta.ty(vm, ty);
            let adapter = adapter_for_field(h, vm, gson, &meta, &field_ty)?;
            let value = adapter_read(h, vm, gson, adapter, &field_ty, reader)?;
            if value == Null && matches!(meta.descriptor.as_str(), "Z" | "B" | "S" | "C" | "I" | "J" | "F" | "D") {
                continue;
            }
            let value = adapt_argument(vm, value, &meta.descriptor)?;
            vm.set(object, &meta.name, value)?;
        } else {
            reader_skip_value(vm, reader)?;
        }
    }
    Ok(object)
}

fn map_key_from_string(
    h: &mut Host,
    vm: &mut Vm,
    gson: Value,
    key_ty: &JType,
    key: &str,
) -> Result<Value> {
    match key_ty.raw_name().as_str() {
        "java/lang/String" => vm.string(key),
        "java/lang/Boolean" => boxed_value(vm, "java/lang/Boolean", I(key.eq_ignore_ascii_case("true") as i32)),
        "java/lang/Byte" | "java/lang/Short" | "java/lang/Integer" | "java/lang/Long" => {
            let value = key
                .parse::<i64>()
                .map_err(|_| vm.exception("java/lang/NumberFormatException"))?;
            match key_ty.raw_name().as_str() {
                "java/lang/Byte" => boxed_value(vm, "java/lang/Byte", I(value as i8 as i32)),
                "java/lang/Short" => boxed_value(vm, "java/lang/Short", I(value as i16 as i32)),
                "java/lang/Integer" => boxed_value(vm, "java/lang/Integer", I(value as i32)),
                _ => boxed_value(vm, "java/lang/Long", J(value)),
            }
        }
        "java/lang/Float" | "java/lang/Double" => {
            let value = key
                .parse::<f64>()
                .map_err(|_| vm.exception("java/lang/NumberFormatException"))?;
            if key_ty.raw_name() == "java/lang/Float" {
                boxed_value(vm, "java/lang/Float", F(value as f32))
            } else {
                boxed_value(vm, "java/lang/Double", D(value))
            }
        }
        raw if vm
            .classes
            .class_access(raw)
            .is_some_and(|access| access & 0x4000 != 0) =>
        {
            enum_constant_by_name(vm, raw, key)
        }
        _ => {
            let reader = json_reader_from_text(vm, key, true)?;
            let adapter = resolve_adapter(h, vm, gson, key_ty)?;
            adapter_read(h, vm, gson, adapter, key_ty, reader)
        }
    }
}

fn json_reader_from_text(vm: &mut Vm, text: &str, lenient: bool) -> Result<Value> {
    let source = vm.string(text)?;
    let reader = json_reader_new(vm, source)?;
    vm.set(reader, "#lenient", I(lenient as i32))?;
    let strict = strictness_value(vm, if lenient { "LENIENT" } else { "LEGACY_STRICT" })?;
    vm.set(reader, "#strictness", strict)?;
    Ok(reader)
}

fn builtin_write(
    h: &mut Host,
    vm: &mut Vm,
    gson: Value,
    adapter: Value,
    kind: &str,
    ty: &JType,
    writer: Value,
    value: Value,
) -> Result<()> {
    if value == Null {
        return writer_null(vm, writer);
    }
    match kind {
        "object" => {
            let runtime = vm.kind(value)?.to_owned();
            if runtime == "java/lang/Object" {
                writer_begin(vm, writer, 0)?;
                writer_end(vm, writer, 0)
            } else {
                let runtime_ty = type_from_class_name(&runtime);
                let adapter = resolve_adapter(h, vm, gson, &runtime_ty)?;
                adapter_write(h, vm, gson, adapter, &runtime_ty, writer, value)
            }
        }
        "string" => {
            let text = value_as_string(vm, value)?;
            writer_value_string(vm, writer, &text)
        }
        "boolean" => {
            let b = value_as_bool(vm, value)?;
            writer_value_number(vm, writer, if b { "true" } else { "false" })
        }
        "byte" | "short" | "int" | "long" => {
            let n = value_as_i64(vm, value)?;
            if kind == "long" {
                let policy = config_value(vm, gson, "#longSerializationPolicy");
                if policy != Null && vm.text(policy).ok() == Some("STRING") {
                    return writer_value_string(vm, writer, &n.to_string());
                }
            }
            writer_value_number(vm, writer, &n.to_string())
        }
        "float" | "double" => {
            let n = value_as_f64(vm, value)?;
            if !n.is_finite() {
                if config_int(vm, gson, "#serializeSpecialFloatingPointValues", 0) == 0 {
                    return Err(vm.exception("java/lang/IllegalArgumentException"));
                }
                let text = if n.is_nan() {
                    "NaN"
                } else if n.is_sign_positive() {
                    "Infinity"
                } else {
                    "-Infinity"
                };
                return writer_value_number(vm, writer, text);
            }
            let text = if kind == "float" {
                java_float_string(n as f32)
            } else {
                java_double_string(n)
            };
            writer_value_number(vm, writer, &text)
        }
        "char" => {
            let c = value_as_char(vm, value)?;
            let text = char::from_u32(c as u32).map(|c| c.to_string()).unwrap_or_default();
            writer_value_string(vm, writer, &text)
        }
        "number" => {
            let text = value_as_number_text(vm, value)?;
            writer_value_number(vm, writer, &text)
        }
        "bigdecimal" | "biginteger" | "lazilyparsednumber" => {
            let text = value_as_number_text(vm, value)?;
            writer_value_number(vm, writer, &text)
        }
        "json_element" | "json_object" | "json_array" | "json_primitive" | "json_null" => {
            let json = json_value(vm, value)?;
            write_json_tree(vm, writer, &json)
        }
        "enum" => {
            let class = ty.raw_name();
            let name = enum_name_of(vm, value)?;
            let serialized = enum_serialized_name(vm, &class, &name);
            writer_value_string(vm, writer, &serialized)
        }
        "array" => {
            let component = match ty {
                JType::Array(inner) => (**inner).clone(),
                _ => JType::object(),
            };
            let adapter = resolve_adapter(h, vm, gson, &component)?;
            let elements = vm.obj(value)?.elements.clone();
            writer_begin(vm, writer, 1)?;
            for element in elements {
                let boxed = match component {
                    JType::Primitive(c) => box_for_descriptor(vm, element, &c.to_string())?,
                    _ => element,
                };
                adapter_write(h, vm, gson, adapter, &component, writer, boxed)?;
            }
            writer_end(vm, writer, 1)
        }
        "collection" => {
            let element_ty = match ty {
                JType::Class { args, .. } => args.first().cloned().unwrap_or_else(JType::object),
                _ => JType::object(),
            };
            let adapter = resolve_adapter(h, vm, gson, &element_ty)?;
            let elements = vm.obj(value)?.elements.clone();
            writer_begin(vm, writer, 1)?;
            for element in elements {
                adapter_write(h, vm, gson, adapter, &element_ty, writer, element)?;
            }
            writer_end(vm, writer, 1)
        }
        "map" => {
            let (key_ty, value_ty) = match ty {
                JType::Class { args, .. } => (
                    args.first().cloned().unwrap_or_else(JType::object),
                    args.get(1).cloned().unwrap_or_else(JType::object),
                ),
                _ => (JType::object(), JType::object()),
            };
            let value_adapter = resolve_adapter(h, vm, gson, &value_ty)?;
            let elements = vm.obj(value)?.elements.clone();
            let complex = config_int(vm, gson, "#complexMapKeySerialization", 0) != 0;
            if complex {
                let key_adapter = resolve_adapter(h, vm, gson, &key_ty)?;
                let mut key_jsons = Vec::new();
                for pair in elements.chunks_exact(2) {
                    let key_writer = json_writer_new(vm, Null)?;
                    vm.set(key_writer, "#lenient", I(1))?;
                    let strict = strictness_value(vm, "LENIENT")?;
                    vm.set(key_writer, "#strictness", strict)?;
                    vm.set(key_writer, "#serializeNulls", I(1))?;
                    vm.set(key_writer, "#htmlSafe", I(0))?;
                    adapter_write(h, vm, gson, key_adapter, &key_ty, key_writer, pair[0])?;
                    let text = vm.obj(key_writer)?.text.clone();
                    let json = if text.is_empty() {
                        Json::Null
                    } else {
                        let tokens = tokenize_json(&text, true)
                            .map_err(|_| vm.exception(JSON_SYNTAX_EXCEPTION))?;
                        let mut at = 0usize;
                        parse_token_value(vm, &tokens, &mut at)?
                    };
                    key_jsons.push(json);
                }
                let use_array = key_jsons.iter().any(|json| {
                    !matches!(json, Json::String(_) | Json::Number(_) | Json::Bool(_) | Json::Null)
                });
                if use_array {
                    writer_begin(vm, writer, 1)?;
                    for (index, pair) in elements.chunks_exact(2).enumerate() {
                        writer_begin(vm, writer, 1)?;
                        write_json_tree(vm, writer, &key_jsons[index])?;
                        adapter_write(h, vm, gson, value_adapter, &value_ty, writer, pair[1])?;
                        writer_end(vm, writer, 1)?;
                    }
                    writer_end(vm, writer, 1)
                } else {
                    writer_begin(vm, writer, 0)?;
                    for (index, pair) in elements.chunks_exact(2).enumerate() {
                        let key = match &key_jsons[index] {
                            Json::String(s) => s.clone(),
                            Json::Number(n) => n.to_string(),
                            Json::Bool(b) => b.to_string(),
                            Json::Null => "null".to_owned(),
                            _ => String::new(),
                        };
                        writer_set_name(vm, writer, &key)?;
                        adapter_write(h, vm, gson, value_adapter, &value_ty, writer, pair[1])?;
                    }
                    writer_end(vm, writer, 0)
                }
            } else {
                writer_begin(vm, writer, 0)?;
                for pair in elements.chunks_exact(2) {
                    let key = map_key_to_string(h, vm, gson, &key_ty, pair[0])?;
                    writer_set_name(vm, writer, &key)?;
                    adapter_write(h, vm, gson, value_adapter, &value_ty, writer, pair[1])?;
                }
                writer_end(vm, writer, 0)
            }
        }
        "reflective" => serialize_reflective(h, vm, gson, adapter, ty, writer, value),
        "date" => {
            let millis = vm.obj(value)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
            let pattern = config_value(vm, gson, "#datePattern");
            let tz = vm.timezone();
            let text = if pattern != Null {
                let pattern_text = vm.text(pattern)?.to_owned();
                format_date_millis(millis, Some(&pattern_text), &tz)
            } else {
                let date_style = config_int(vm, gson, "#dateStyle", -1);
                let time_style = config_int(vm, gson, "#timeStyle", -1);
                if date_style < 0 && time_style < 0 {
                    format_date_style(millis, 2, 2, &tz)
                } else {
                    format_date_style(millis, date_style.max(0), time_style.max(0), &tz)
                }
            };
            writer_value_string(vm, writer, &text)
        }
        "calendar" => {
            let millis = vm.obj(value)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
            let tz = calendar_timezone(vm, value);
            let offset = tz.offset_at_millis(millis);
            let (year, month, day, hour, minute, second, _, _) = local_parts(millis, offset);
            writer_begin(vm, writer, 0)?;
            writer_set_name(vm, writer, "year")?;
            writer_value_number(vm, writer, &year.to_string())?;
            writer_set_name(vm, writer, "month")?;
            writer_value_number(vm, writer, &(month - 1).to_string())?;
            writer_set_name(vm, writer, "dayOfMonth")?;
            writer_value_number(vm, writer, &day.to_string())?;
            writer_set_name(vm, writer, "hourOfDay")?;
            writer_value_number(vm, writer, &hour.to_string())?;
            writer_set_name(vm, writer, "minute")?;
            writer_value_number(vm, writer, &minute.to_string())?;
            writer_set_name(vm, writer, "second")?;
            writer_value_number(vm, writer, &second.to_string())?;
            writer_end(vm, writer, 0)
        }
        "currency" => {
            let code = vm.obj(value)?.get("#code").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let text = if code.is_empty() { vm.display(value)? } else { code };
            writer_value_string(vm, writer, &text)
        }
        "class" => Err(vm.exception("java/lang/UnsupportedOperationException")),
        "uuid" | "url" | "uri" | "locale" | "string_builder" | "string_buffer" => {
            let text = if vm.kind(value)? == "java/lang/String" {
                vm.text(value)?.to_owned()
            } else if let Some(inner) = vm.obj(value)?.get("#value").or_else(|| vm.obj(value).ok().and_then(|o| o.get("#uri"))) {
                if inner != Null && vm.kind(inner).ok() == Some("java/lang/String") {
                    vm.text(inner)?.to_owned()
                } else {
                    vm.display(value)?
                }
            } else {
                vm.display(value)?
            };
            writer_value_string(vm, writer, &text)
        }
        "bitset" => {
            let mut bits: Vec<i32> = vm
                .obj(value)?
                .elements
                .iter()
                .filter_map(|v| v.int().ok())
                .collect();
            bits.sort_unstable();
            bits.dedup();
            let length = bits.last().map_or(0, |b| (*b).max(0) as usize + 1);
            writer_begin(vm, writer, 1)?;
            for index in 0..length {
                let set = bits.binary_search(&(index as i32)).is_ok();
                writer_value_number(vm, writer, if set { "1" } else { "0" })?;
            }
            writer_end(vm, writer, 1)
        }
        "atomic_integer" => {
            let n = vm.obj(value)?.get("#atomic").map_or(0, |v| v.int().unwrap_or(0));
            writer_value_number(vm, writer, &n.to_string())
        }
        "atomic_long" => {
            let n = vm.obj(value)?.get("#atomic").map_or(0, |v| v.long().unwrap_or(0));
            writer_value_number(vm, writer, &n.to_string())
        }
        "atomic_boolean" => {
            let b = vm.obj(value)?.get("#atomic").map_or(0, |v| v.int().unwrap_or(0)) != 0;
            writer_value_number(vm, writer, if b { "true" } else { "false" })
        }
        "atomic_integer_array" | "atomic_long_array" => {
            let elements = vm.obj(value)?.elements.clone();
            writer_begin(vm, writer, 1)?;
            for element in elements {
                let n = value_as_i64(vm, element)?;
                writer_value_number(vm, writer, &n.to_string())?;
            }
            writer_end(vm, writer, 1)
        }
        _ => Err(Error::new(format!("unsupported Gson adapter {kind}"))),
    }
}

fn has_guest_method(vm: &Vm, class: &str, name: &str, desc: &str) -> bool {
    let mut current = class.to_owned();
    for _ in 0..64 {
        let Some(file) = vm.classes.file(&current) else {
            break;
        };
        if file
            .methods
            .iter()
            .any(|method| method.name == name && method.descriptor == desc)
        {
            return true;
        }
        if file.super_name.is_empty() || file.super_name == "java/lang/Object" {
            break;
        }
        current = file.super_name.clone();
    }
    false
}

fn map_key_to_string(
    h: &mut Host,
    vm: &mut Vm,
    _gson: Value,
    _key_ty: &JType,
    key: Value,
) -> Result<String> {
    if key == Null {
        return Ok("null".into());
    }
    let class = vm.kind(key)?.to_owned();
    if vm.classes.contains(&class)
        && has_guest_method(vm, &class, "toString", "()Ljava/lang/String;")
    {
        let value = vm.call(
            h,
            key,
            &Method::new(&class, "toString", "()Ljava/lang/String;"),
            &[],
        )?;
        if value != Null {
            return Ok(vm.text(value)?.to_owned());
        }
    }
    match vm.display(key) {
        Ok(text) => Ok(text),
        Err(_) => {
            let class = class.replace('/', ".");
            let id = match key {
                Ref(id) => id,
                _ => 0,
            };
            Ok(format!("{class}@{id:x}"))
        }
    }
}
fn builtin_read(
    h: &mut Host,
    vm: &mut Vm,
    gson: Value,
    adapter: Value,
    kind: &str,
    ty: &JType,
    reader: Value,
) -> Result<Value> {
    let Some(token) = reader_peek_token(vm, reader)? else {
        return Err(vm.exception("java/io/EOFException"));
    };
    if token.kind == TOKEN_NULL {
        reader_consume_token(vm, reader)?;
        return Ok(Null);
    }
    match kind {
        "object" => {
            let json = reader_next_json_value(vm, reader)?
                .ok_or_else(|| vm.exception("java/io/EOFException"))?;
            generic_json_to_java(vm, gson, &json, 0)
        }
        "string" => {
            let text = reader_next_string(vm, reader)?;
            vm.string(&text)
        }
        "boolean" => {
            let b = reader_next_boolean(vm, reader)?;
            boxed_value(vm, "java/lang/Boolean", I(b as i32))
        }
        "byte" | "short" | "int" | "long" => {
            let text = reader_next_number_text(vm, reader)?;
            let value = text
                .parse::<i64>()
                .map_err(|_| vm.exception("java/lang/NumberFormatException"))?;
            match kind {
                "byte" => boxed_value(vm, "java/lang/Byte", I(value as i8 as i32)),
                "short" => boxed_value(vm, "java/lang/Short", I(value as i16 as i32)),
                "int" => boxed_value(vm, "java/lang/Integer", I(value as i32)),
                _ => boxed_value(vm, "java/lang/Long", J(value)),
            }
        }
        "float" | "double" => {
            let text = reader_next_number_text(vm, reader)?;
            let value = text
                .parse::<f64>()
                .map_err(|_| vm.exception("java/lang/NumberFormatException"))?;
            if kind == "float" {
                boxed_value(vm, "java/lang/Float", F(value as f32))
            } else {
                boxed_value(vm, "java/lang/Double", D(value))
            }
        }
        "char" => {
            let text = reader_next_string(vm, reader)?;
            let c = text
                .chars()
                .next()
                .map(|c| c as i32)
                .ok_or_else(|| vm.exception("java/lang/StringIndexOutOfBoundsException"))?;
            boxed_value(vm, "java/lang/Character", I(c))
        }
        "number" => {
            let text = reader_next_number_text(vm, reader)?;
            let policy = config_value(vm, gson, "#numberToNumberStrategy");
            let policy = if policy == Null {
                "LAZILY_PARSED_NUMBER".to_owned()
            } else {
                vm.text(policy)?.to_owned()
            };
            Ok(match policy.as_str() {
                "DOUBLE" => {
                    let value = text.parse::<f64>().map_err(|_| vm.exception("java/lang/NumberFormatException"))?;
                    boxed_value(vm, "java/lang/Double", D(value))?
                }
                "LONG_OR_DOUBLE" => {
                    if let Ok(value) = text.parse::<i64>() {
                        boxed_value(vm, "java/lang/Long", J(value))?
                    } else {
                        let value = text.parse::<f64>().map_err(|_| vm.exception("java/lang/NumberFormatException"))?;
                        boxed_value(vm, "java/lang/Double", D(value))?
                    }
                }
                "BIG_DECIMAL" => {
                    let number = vm.named("java/math/BigDecimal", &text)?;
                    let value = vm.string(&text)?;
                    vm.set(number, "#value", value)?;
                    number
                }
                _ => {
                    let number = vm.named(LAZILY_PARSED_NUMBER, &text)?;
                    let value = vm.string(&text)?;
                    vm.set(number, "#value", value)?;
                    number
                }
            })
        }
        "bigdecimal" => {
            let text = reader_next_number_text(vm, reader)?;
            let number = vm.named("java/math/BigDecimal", &text)?;
            let value = vm.string(&text)?;
            vm.set(number, "#value", value)?;
            Ok(number)
        }
        "biginteger" => {
            let text = reader_next_number_text(vm, reader)?;
            let number = vm.named("java/math/BigInteger", &text)?;
            let value = vm.string(&text)?;
            vm.set(number, "#value", value)?;
            Ok(number)
        }
        "lazilyparsednumber" => {
            let text = reader_next_number_text(vm, reader)?;
            let number = vm.named(LAZILY_PARSED_NUMBER, &text)?;
            let value = vm.string(&text)?;
            vm.set(number, "#value", value)?;
            Ok(number)
        }
        "json_element" | "json_object" | "json_array" | "json_primitive" | "json_null" => {
            let json = reader_next_json_value(vm, reader)?
                .ok_or_else(|| vm.exception("java/io/EOFException"))?;
            json_vm(vm, &json)
        }
        "enum" => {
            let name = reader_next_string(vm, reader)?;
            enum_constant_by_name(vm, &ty.raw_name(), &name)
        }
        "array" => {
            let component = match ty {
                JType::Array(inner) => (**inner).clone(),
                _ => JType::object(),
            };
            if token.kind != TOKEN_BEGIN_ARRAY {
                return Err(vm.exception(JSON_SYNTAX_EXCEPTION));
            }
            reader_consume_token(vm, reader)?;
            let adapter = resolve_adapter(h, vm, gson, &component)?;
            let mut values = Vec::new();
            loop {
                let Some(token) = reader_peek_token(vm, reader)? else {
                    return Err(vm.exception("java/io/EOFException"));
                };
                if token.kind == TOKEN_END_ARRAY {
                    reader_consume_token(vm, reader)?;
                    break;
                }
                let value = adapter_read(h, vm, gson, adapter, &component, reader)?;
                let value = if let JType::Primitive(c) = component {
                    adapt_argument(vm, value, &c.to_string())?
                } else {
                    value
                };
                values.push(value);
            }
            vm.sequence(&ty.raw_class_name(), &values)
        }
        "collection" => {
            let element_ty = match ty {
                JType::Class { args, .. } => args.first().cloned().unwrap_or_else(JType::object),
                _ => JType::object(),
            };
            if token.kind != TOKEN_BEGIN_ARRAY {
                return Err(vm.exception(JSON_SYNTAX_EXCEPTION));
            }
            reader_consume_token(vm, reader)?;
            let adapter = resolve_adapter(h, vm, gson, &element_ty)?;
            let mut values = Vec::new();
            loop {
                let Some(token) = reader_peek_token(vm, reader)? else {
                    return Err(vm.exception("java/io/EOFException"));
                };
                if token.kind == TOKEN_END_ARRAY {
                    reader_consume_token(vm, reader)?;
                    break;
                }
                values.push(adapter_read(h, vm, gson, adapter, &element_ty, reader)?);
            }
            let raw = ty.raw_name();
            let class = match raw.as_str() {
                "java/util/List" | "java/util/Collection" | "java/lang/Iterable" => "java/util/ArrayList",
                "java/util/Set" => "java/util/LinkedHashSet",
                _ => raw.as_str(),
            };
            vm.sequence(class, &values)
        }
        "map" => {
            let (key_ty, value_ty) = match ty {
                JType::Class { args, .. } => (
                    args.first().cloned().unwrap_or_else(JType::object),
                    args.get(1).cloned().unwrap_or_else(JType::object),
                ),
                _ => (JType::object(), JType::object()),
            };
            let value_adapter = resolve_adapter(h, vm, gson, &value_ty)?;
            let mut values = Vec::new();
            if token.kind == TOKEN_BEGIN_ARRAY {
                reader_consume_token(vm, reader)?;
                let key_adapter = resolve_adapter(h, vm, gson, &key_ty)?;
                loop {
                    let Some(token) = reader_peek_token(vm, reader)? else {
                        return Err(vm.exception("java/io/EOFException"));
                    };
                    if token.kind == TOKEN_END_ARRAY {
                        reader_consume_token(vm, reader)?;
                        break;
                    }
                    if token.kind != TOKEN_BEGIN_ARRAY {
                        return Err(vm.exception(JSON_SYNTAX_EXCEPTION));
                    }
                    reader_consume_token(vm, reader)?;
                    let key = adapter_read(h, vm, gson, key_adapter, &key_ty, reader)?;
                    let value = adapter_read(h, vm, gson, value_adapter, &value_ty, reader)?;
                    let Some(end) = reader_peek_token(vm, reader)? else {
                        return Err(vm.exception("java/io/EOFException"));
                    };
                    if end.kind != TOKEN_END_ARRAY {
                        return Err(vm.exception(JSON_SYNTAX_EXCEPTION));
                    }
                    reader_consume_token(vm, reader)?;
                    values.push(key);
                    values.push(value);
                }
            } else if token.kind == TOKEN_BEGIN_OBJECT {
                reader_consume_token(vm, reader)?;
                loop {
                    let Some(token) = reader_peek_token(vm, reader)? else {
                        return Err(vm.exception("java/io/EOFException"));
                    };
                    if token.kind == TOKEN_END_OBJECT {
                        reader_consume_token(vm, reader)?;
                        break;
                    }
                    if token.kind != TOKEN_NAME {
                        return Err(vm.exception(JSON_SYNTAX_EXCEPTION));
                    }
                    let name = reader_consume_token(vm, reader)?.map(|t| t.text).unwrap_or_default();
                    let key = map_key_from_string(h, vm, gson, &key_ty, &name)?;
                    let value = adapter_read(h, vm, gson, value_adapter, &value_ty, reader)?;
                    values.push(key);
                    values.push(value);
                }
            } else {
                return Err(vm.exception(JSON_SYNTAX_EXCEPTION));
            }
            let raw = ty.raw_name();
            let class = match raw.as_str() {
                "java/util/Map" => "java/util/LinkedHashMap",
                _ => raw.as_str(),
            };
            vm.sequence(class, &values)
        }
        "reflective" => deserialize_reflective(h, vm, gson, adapter, ty, reader),
        "date" => {
            let text = reader_next_string(vm, reader)?;
            let pattern = config_value(vm, gson, "#datePattern");
            let tz = vm.timezone();
            let millis = if pattern != Null {
                let pattern_text = vm.text(pattern)?.to_owned();
                parse_date_millis(&text, Some(&pattern_text), &tz)
            } else {
                let date_style = config_int(vm, gson, "#dateStyle", -1);
                let time_style = config_int(vm, gson, "#timeStyle", -1);
                let parsed = if date_style < 0 && time_style < 0 {
                    parse_date_style(&text, 2, 2, &tz)
                } else {
                    parse_date_style(&text, date_style.max(0), time_style.max(0), &tz)
                };
                parsed.or_else(|| parse_iso8601(&text, &tz))
            }
            .ok_or_else(|| vm.exception(JSON_SYNTAX_EXCEPTION))?;
            let object = vm.alloc("java/util/Date")?;
            vm.set(object, "#millis", J(millis))?;
            Ok(object)
        }
        "calendar" => {
            let Some(token) = reader_peek_token(vm, reader)? else {
                return Err(vm.exception("java/io/EOFException"));
            };
            if token.kind == TOKEN_NULL {
                reader_consume_token(vm, reader)?;
                return Ok(Null);
            }
            if token.kind != TOKEN_BEGIN_OBJECT {
                return Err(vm.exception(JSON_SYNTAX_EXCEPTION));
            }
            reader_consume_token(vm, reader)?;
            let mut year = 1970i64;
            let mut month = 0i64;
            let mut day = 1i64;
            let mut hour = 0i64;
            let mut minute = 0i64;
            let mut second = 0i64;
            loop {
                let Some(token) = reader_peek_token(vm, reader)? else {
                    return Err(vm.exception("java/io/EOFException"));
                };
                if token.kind == TOKEN_END_OBJECT {
                    reader_consume_token(vm, reader)?;
                    break;
                }
                if token.kind != TOKEN_NAME {
                    return Err(vm.exception(JSON_SYNTAX_EXCEPTION));
                }
                let name = reader_consume_token(vm, reader)?.map(|t| t.text).unwrap_or_default();
                match name.as_str() {
                    "year" => year = reader_next_number_text(vm, reader)?.parse().unwrap_or(1970),
                    "month" => month = reader_next_number_text(vm, reader)?.parse().unwrap_or(0),
                    "dayOfMonth" => day = reader_next_number_text(vm, reader)?.parse().unwrap_or(1),
                    "hourOfDay" => hour = reader_next_number_text(vm, reader)?.parse().unwrap_or(0),
                    "minute" => minute = reader_next_number_text(vm, reader)?.parse().unwrap_or(0),
                    "second" => second = reader_next_number_text(vm, reader)?.parse().unwrap_or(0),
                    _ => reader_skip_value(vm, reader)?,
                }
            }
            let tz = vm.timezone();
            let year = year + month.div_euclid(12);
            let month = month.rem_euclid(12) + 1;
            let days = days_from_civil(year, month, 1) + (day - 1);
            let naive = days * 86_400_000
                + hour * 3_600_000
                + minute * 60_000
                + second * 1000;
            let offset = tz.offset_at_millis(naive);
            let candidate = naive - i64::from(offset) * 1000;
            let adjusted = tz.offset_at_millis(candidate);
            let millis = if adjusted == offset {
                candidate
            } else {
                naive - i64::from(adjusted) * 1000
            };
            let class = if ty.raw_name() == "java/util/GregorianCalendar" {
                "java/util/GregorianCalendar"
            } else {
                "java/util/Calendar"
            };
            let object = vm.alloc(class)?;
            vm.set(object, "#millis", J(millis))?;
            let tz_object = timezone_value(vm, tz.id())?;
            vm.set(object, "#timezone", tz_object)?;
            Ok(object)
        }
        "currency" => {
            let text = reader_next_string(vm, reader)?;
            let code = vm.string(&text)?;
            vm.call_static(
                h,
                &Method::new(
                    "java/util/Currency",
                    "getInstance",
                    "(Ljava/lang/String;)Ljava/util/Currency;",
                ),
                &[code],
            )
        }
        "uuid" => {
            let text = reader_next_string(vm, reader)?;
            let uuid = vm.named("java/util/UUID", &text)?;
            let value = vm.string(&text)?;
            vm.set(uuid, "#value", value)?;
            Ok(uuid)
        }
        "url" | "uri" => {
            let text = reader_next_string(vm, reader)?;
            let class = if kind == "url" { "java/net/URL" } else { "java/net/URI" };
            let object = vm.alloc(class)?;
            let value = vm.string(&text)?;
            vm.set(object, "#uri", value)?;
            Ok(object)
        }
        "locale" => {
            let text = reader_next_string(vm, reader)?;
            vm.intern("java/util/Locale", &text)
        }
        "string_builder" | "string_buffer" => {
            let text = reader_next_string(vm, reader)?;
            let class = if kind == "string_builder" { "java/lang/StringBuilder" } else { "java/lang/StringBuffer" };
            let object = vm.alloc(class)?;
            vm.obj_mut(object)?.text = text;
            Ok(object)
        }
        "class" => Err(vm.exception("java/lang/UnsupportedOperationException")),
        "bitset" => {
            if token.kind != TOKEN_BEGIN_ARRAY {
                return Err(vm.exception(JSON_SYNTAX_EXCEPTION));
            }
            reader_consume_token(vm, reader)?;
            let mut bits = Vec::new();
            let mut index = 0i32;
            loop {
                let Some(token) = reader_peek_token(vm, reader)? else {
                    return Err(vm.exception("java/io/EOFException"));
                };
                if token.kind == TOKEN_END_ARRAY {
                    reader_consume_token(vm, reader)?;
                    break;
                }
                let text = reader_next_number_text(vm, reader)?;
                let value = text
                    .parse::<i32>()
                    .map_err(|_| vm.exception(JSON_SYNTAX_EXCEPTION))?;
                if value != 0 && value != 1 {
                    return Err(vm.exception(JSON_SYNTAX_EXCEPTION));
                }
                if value == 1 {
                    bits.push(I(index));
                }
                index += 1;
            }
            let object = vm.alloc("java/util/BitSet")?;
            vm.obj_mut(object)?.elements = bits;
            Ok(object)
        }
        "atomic_integer" | "atomic_long" | "atomic_boolean" => {
            let object = vm.alloc(match kind {
                "atomic_integer" => "java/util/concurrent/atomic/AtomicInteger",
                "atomic_long" => "java/util/concurrent/atomic/AtomicLong",
                _ => "java/util/concurrent/atomic/AtomicBoolean",
            })?;
            if kind == "atomic_boolean" {
                let value = reader_next_boolean(vm, reader)?;
                vm.set(object, "#atomic", I(value as i32))?;
            } else {
                let text = reader_next_number_text(vm, reader)?;
                let value = text
                    .parse::<i64>()
                    .map_err(|_| vm.exception("java/lang/NumberFormatException"))?;
                if kind == "atomic_integer" {
                    vm.set(object, "#atomic", I(value as i32))?;
                } else {
                    vm.set(object, "#atomic", J(value))?;
                }
            }
            Ok(object)
        }
        "atomic_integer_array" | "atomic_long_array" => {
            if token.kind != TOKEN_BEGIN_ARRAY {
                return Err(vm.exception(JSON_SYNTAX_EXCEPTION));
            }
            reader_consume_token(vm, reader)?;
            let mut values = Vec::new();
            loop {
                let Some(token) = reader_peek_token(vm, reader)? else {
                    return Err(vm.exception("java/io/EOFException"));
                };
                if token.kind == TOKEN_END_ARRAY {
                    reader_consume_token(vm, reader)?;
                    break;
                }
                let text = reader_next_number_text(vm, reader)?;
                let value = text
                    .parse::<i64>()
                    .map_err(|_| vm.exception("java/lang/NumberFormatException"))?;
                values.push(if kind == "atomic_integer_array" { I(value as i32) } else { J(value) });
            }
            let class = if kind == "atomic_integer_array" {
                "java/util/concurrent/atomic/AtomicIntegerArray"
            } else {
                "java/util/concurrent/atomic/AtomicLongArray"
            };
            let object = vm.alloc(class)?;
            vm.obj_mut(object)?.elements = values;
            Ok(object)
        }
        _ => Err(Error::new(format!("unsupported Gson adapter {kind}"))),
    }
}

// ---------------------------------------------------------------------------
// Gson / GsonBuilder / TypeAdapter / context bindings.
// ---------------------------------------------------------------------------

fn flatten_args(vm: &Vm, args: &[Value]) -> Vec<Value> {
    if args.len() == 1
        && args[0] != Null
        && vm
            .kind(args[0])
            .ok()
            .is_some_and(|class| class.starts_with('['))
    {
        return vm
            .obj(args[0])
            .map(|obj| obj.elements.clone())
            .unwrap_or_default();
    }
    args.to_vec()
}

fn adapter_type(vm: &mut Vm, adapter: Value) -> Result<JType> {
    if let Some(text) = vm.obj(adapter)?.get("#type_text") {
        if text != Null {
            return parse_type_text(vm.text(text)?);
        }
    }
    Ok(JType::object())
}

fn gson_apply_writer_config(
    vm: &mut Vm,
    gson: Value,
    writer: Value,
    force_lenient: bool,
) -> Result<()> {
    vm.set(writer, "#serializeNulls", I(config_int(vm, gson, "#serializeNulls", 0)))?;
    vm.set(writer, "#htmlSafe", I(config_int(vm, gson, "#htmlSafe", 1)))?;
    let indent = config_value(vm, gson, "#indent");
    vm.set(writer, "#indent", indent)?;
    let newline = config_value(vm, gson, "#newline");
    vm.set(writer, "#newline", newline)?;
    vm.set(
        writer,
        "#spaceAfterSeparators",
        I(config_int(vm, gson, "#spaceAfterSeparators", 0)),
    )?;
    vm.set(writer, "#pretty", I(config_int(vm, gson, "#pretty", 0)))?;
    if force_lenient {
        vm.set(writer, "#lenient", I(1))?;
        let strict = strictness_value(vm, "LENIENT")?;
        vm.set(writer, "#strictness", strict)?;
    } else {
        let strict = config_value(vm, gson, "#strictness");
        vm.set(writer, "#strictness", strict)?;
        let name = strictness_name(vm, strict)?;
        vm.set(writer, "#lenient", I((name == "LENIENT") as i32))?;
    }
    Ok(())
}

fn gson_apply_reader_config(
    vm: &mut Vm,
    gson: Value,
    reader: Value,
    force_lenient: bool,
) -> Result<()> {
    if force_lenient {
        vm.set(reader, "#lenient", I(1))?;
        let strict = strictness_value(vm, "LENIENT")?;
        vm.set(reader, "#strictness", strict)?;
    } else {
        let strict = config_value(vm, gson, "#strictness");
        vm.set(reader, "#strictness", strict)?;
        let name = strictness_name(vm, strict)?;
        vm.set(reader, "#lenient", I((name == "LENIENT") as i32))?;
    }
    Ok(())
}

fn gson_serialize(
    h: &mut Host,
    vm: &mut Vm,
    gson: Value,
    value: Value,
    ty: Option<&JType>,
    writer: Value,
) -> Result<()> {
    let ty = match ty {
        Some(ty) => ty.clone(),
        None => {
            if value == Null {
                JType::object()
            } else {
                type_from_class_name(vm.kind(value)?)
            }
        }
    };
    let adapter = resolve_adapter(h, vm, gson, &ty)?;
    adapter_write(h, vm, gson, adapter, &ty, writer, value)
}

fn gson_to_json_string(
    h: &mut Host,
    vm: &mut Vm,
    gson: Value,
    value: Value,
    ty: Option<&JType>,
) -> Result<String> {
    let writer = json_writer_new(vm, Null)?;
    gson_apply_writer_config(vm, gson, writer, true)?;
    if config_int(vm, gson, "#generateNonExecutableJson", 0) != 0 {
        writer_emit(vm, writer, ")]}'\n")?;
    }
    gson_serialize(h, vm, gson, value, ty, writer)?;
    Ok(vm.obj(writer)?.text.clone())
}

fn gson_to_json_appendable(
    h: &mut Host,
    vm: &mut Vm,
    gson: Value,
    value: Value,
    ty: Option<&JType>,
    target: Value,
) -> Result<()> {
    let writer = json_writer_new(vm, target)?;
    gson_apply_writer_config(vm, gson, writer, true)?;
    if config_int(vm, gson, "#generateNonExecutableJson", 0) != 0 {
        writer_emit(vm, writer, ")]}'\n")?;
    }
    gson_serialize(h, vm, gson, value, ty, writer)?;
    writer_flush_target(vm, writer)
}

fn gson_to_json_writer(
    h: &mut Host,
    vm: &mut Vm,
    gson: Value,
    value: Value,
    ty: Option<&JType>,
    writer: Value,
) -> Result<()> {
    let old_lenient = vm.obj(writer)?.get("#lenient").unwrap_or(I(0));
    let old_strict = vm.obj(writer)?.get("#strictness").unwrap_or(Null);
    let old_html = vm.obj(writer)?.get("#htmlSafe").unwrap_or(I(0));
    let old_nulls = vm.obj(writer)?.get("#serializeNulls").unwrap_or(I(1));
    vm.set(writer, "#lenient", I(1))?;
    let lenient = strictness_value(vm, "LENIENT")?;
    vm.set(writer, "#strictness", lenient)?;
    vm.set(writer, "#htmlSafe", I(config_int(vm, gson, "#htmlSafe", 1)))?;
    vm.set(writer, "#serializeNulls", I(config_int(vm, gson, "#serializeNulls", 0)))?;
    let outcome = gson_serialize(h, vm, gson, value, ty, writer);
    let _ = vm.set(writer, "#lenient", old_lenient);
    let _ = vm.set(writer, "#strictness", old_strict);
    let _ = vm.set(writer, "#htmlSafe", old_html);
    let _ = vm.set(writer, "#serializeNulls", old_nulls);
    outcome
}

fn gson_to_json_tree(
    h: &mut Host,
    vm: &mut Vm,
    gson: Value,
    value: Value,
    ty: Option<&JType>,
) -> Result<Value> {
    let writer = json_writer_new(vm, Null)?;
    gson_apply_writer_config(vm, gson, writer, true)?;
    gson_serialize(h, vm, gson, value, ty, writer)?;
    let text = vm.obj(writer)?.text.clone();
    if text.is_empty() {
        return json_vm(vm, &Json::Null);
    }
    let tokens = tokenize_json(&text, true).map_err(|_| vm.exception(JSON_SYNTAX_EXCEPTION))?;
    if tokens.is_empty() {
        return json_vm(vm, &Json::Null);
    }
    let mut at = 0usize;
    let json = parse_token_value(vm, &tokens, &mut at)?;
    json_vm(vm, &json)
}

fn wrap_json_syntax(vm: &mut Vm, error: Error) -> Error {
    if let Some(exception) = error.exception {
        if let Ok(class) = vm.kind(exception) {
            if matches!(
                class,
                MALFORMED_JSON_EXCEPTION | "java/io/EOFException" | "java/lang/IllegalStateException"
            ) {
                return vm.exception(JSON_SYNTAX_EXCEPTION);
            }
        }
    }
    error
}

fn gson_reader_lenient(vm: &Vm, gson: Value) -> bool {
    let strict = config_value(vm, gson, "#strictness");
    strictness_name(vm, strict).map_or(true, |name| name != "STRICT")
}

fn gson_from_json_string(
    h: &mut Host,
    vm: &mut Vm,
    gson: Value,
    text: &str,
    ty: &JType,
    check_trailing: bool,
) -> Result<Value> {
    if text.len() > JSON_LIMIT {
        return Err(vm.exception(JSON_SYNTAX_EXCEPTION));
    }
    if text.trim().is_empty() {
        return Ok(Null);
    }
    let lenient = gson_reader_lenient(vm, gson);
    let reader = json_reader_from_text(vm, text, lenient)?;
    let strict = config_value(vm, gson, "#strictness");
    vm.set(reader, "#strictness", strict)?;
    let outcome = (|| -> Result<Value> {
        let adapter = resolve_adapter(h, vm, gson, ty)?;
        let value = adapter_read(h, vm, gson, adapter, ty, reader)?;
        if check_trailing && reader_peek_token(vm, reader)?.is_some() {
            return Err(vm.exception(JSON_SYNTAX_EXCEPTION));
        }
        Ok(value)
    })();
    outcome.map_err(|error| wrap_json_syntax(vm, error))
}

fn gson_from_json_reader(
    h: &mut Host,
    vm: &mut Vm,
    gson: Value,
    reader: Value,
    ty: &JType,
    check_trailing: bool,
) -> Result<Value> {
    let old_lenient = vm.obj(reader)?.get("#lenient").unwrap_or(I(0));
    let old_strict = vm.obj(reader)?.get("#strictness").unwrap_or(Null);
    let lenient = gson_reader_lenient(vm, gson);
    vm.set(reader, "#lenient", I(lenient as i32))?;
    let strict = config_value(vm, gson, "#strictness");
    vm.set(reader, "#strictness", strict)?;
    let outcome = (|| -> Result<Value> {
        if reader_peek_token(vm, reader)?.is_none() {
            return Ok(Null);
        }
        let adapter = resolve_adapter(h, vm, gson, ty)?;
        let value = adapter_read(h, vm, gson, adapter, ty, reader)?;
        if check_trailing && reader_peek_token(vm, reader)?.is_some() {
            return Err(vm.exception(JSON_SYNTAX_EXCEPTION));
        }
        Ok(value)
    })();
    let _ = vm.set(reader, "#lenient", old_lenient);
    let _ = vm.set(reader, "#strictness", old_strict);
    outcome.map_err(|error| wrap_json_syntax(vm, error))
}

fn gson_from_json_element(
    h: &mut Host,
    vm: &mut Vm,
    gson: Value,
    element: Value,
    ty: &JType,
) -> Result<Value> {
    if element == Null || vm.kind(element).ok() == Some(JSON_NULL) {
        return Ok(Null);
    }
    let json = json_value(vm, element)?;
    let text = serde_json::to_string(&json).map_err(|_| "json encode")?;
    let reader = json_reader_from_text(vm, &text, false)?;
    let outcome = (|| -> Result<Value> {
        let adapter = resolve_adapter(h, vm, gson, ty)?;
        adapter_read(h, vm, gson, adapter, ty, reader)
    })();
    outcome.map_err(|error| wrap_json_syntax(vm, error))
}

fn binding_gson_extra(
    h: &mut Host,
    vm: &mut Vm,
    m: &Method,
    o: Value,
    a: &[Value],
) -> Result<Option<Value>> {
    let c = m.owner.as_str();
    let n = m.name.as_str();
    let v = match (c, n, a) {
        (GSON, "<init>", _) => {
            gson_defaults(vm, o)?;
            build_factory_list(h, vm, o, true)?;
            Void
        }
        (GSON, "newBuilder", []) => {
            let builder = vm.alloc(GSON_BUILDER)?;
            gson_defaults(vm, builder)?;
            copy_config(vm, o, builder)?;
            builder
        }
        (GSON, "toJson", [value]) => {
            let text = gson_to_json_string(h, vm, o, *value, None)?;
            vm.string(&text)?
        }
        (GSON, "toJson", [value, target]) => {
            if is_type_value(vm, *target) {
                let ty = type_from_value(vm, *target)?;
                let text = gson_to_json_string(h, vm, o, *value, Some(&ty))?;
                vm.string(&text)?
            } else if vm.kind(*target).ok() == Some(JSON_WRITER) {
                gson_to_json_writer(h, vm, o, *value, None, *target)?;
                Void
            } else {
                gson_to_json_appendable(h, vm, o, *value, None, *target)?;
                Void
            }
        }
        (GSON, "toJson", [value, ty, target]) => {
            let ty = type_from_value(vm, *ty)?;
            if vm.kind(*target).ok() == Some(JSON_WRITER) {
                gson_to_json_writer(h, vm, o, *value, Some(&ty), *target)?;
            } else {
                gson_to_json_appendable(h, vm, o, *value, Some(&ty), *target)?;
            }
            Void
        }
        (GSON, "toJsonTree", [value]) => gson_to_json_tree(h, vm, o, *value, None)?,
        (GSON, "toJsonTree", [value, ty]) => {
            let ty = type_from_value(vm, *ty)?;
            gson_to_json_tree(h, vm, o, *value, Some(&ty))?
        }
        (GSON, "fromJson", [source, target]) => {
            let ty = type_from_value(vm, *target)?;
            let source_class = vm.kind(*source)?.to_owned();
            if source_class == "java/lang/String" {
                let text = vm.text(*source)?.to_owned();
                gson_from_json_string(h, vm, o, &text, &ty, true)?
            } else if source_class == JSON_READER {
                gson_from_json_reader(h, vm, o, *source, &ty, false)?
            } else if source_class.starts_with("com/google/gson/Json") {
                gson_from_json_element(h, vm, o, *source, &ty)?
            } else {
                let text = reader_content(vm, *source)?;
                gson_from_json_string(h, vm, o, &text, &ty, true)?
            }
        }
        (GSON, "getAdapter", [ty]) => {
            let ty = type_from_value(vm, *ty)?;
            resolve_adapter(h, vm, o, &ty)?
        }
        (GSON, "getDelegateAdapter", [skip, ty]) => {
            let ty = type_from_value(vm, *ty)?;
            resolve_adapter_with_skip(h, vm, o, &ty, Some(*skip))?
        }
        (GSON, "newJsonReader", [source]) => {
            let reader = json_reader_new(vm, *source)?;
            gson_apply_reader_config(vm, o, reader, false)?;
            reader
        }
        (GSON, "newJsonWriter", [target]) => {
            let writer = json_writer_new(vm, *target)?;
            gson_apply_writer_config(vm, o, writer, false)?;
            writer
        }
        (GSON, "serializeNulls", []) => I((config_int(vm, o, "#serializeNulls", 0) != 0) as i32),
        (GSON, "htmlSafe", []) => I((config_int(vm, o, "#htmlSafe", 1) != 0) as i32),
        (GSON, "fieldNamingStrategy", []) => config_value(vm, o, "#fieldNamingStrategy"),
        (GSON, "toString", []) => {
            let serialize_nulls = config_int(vm, o, "#serializeNulls", 0) != 0;
            let factories = list_get(vm, o, "#factoryList");
            let mut factory_texts = Vec::new();
            for factory in factories {
                if factory != Null {
                    factory_texts.push(java_to_string(h, vm, factory)?);
                }
            }
            let creators = list_get(vm, o, "#instanceCreators");
            let mut creator_texts = Vec::new();
            for pair in creators.chunks_exact(2) {
                let key = java_to_string(h, vm, pair[0])?;
                let value = java_to_string(h, vm, pair[1])?;
                creator_texts.push(format!("{key}={value}"));
            }
            let text = format!(
                "{{serializeNulls:{serialize_nulls},factories:[{}],instanceCreators:{{{}}}}}",
                factory_texts.join(", "),
                creator_texts.join(", ")
            );
            vm.string(&text)?
        }
        (GSON_BUILDER, "<init>", _) => {
            gson_defaults(vm, o)?;
            Void
        }
        (GSON_BUILDER, "setPrettyPrinting", []) => {
            vm.set(o, "#pretty", I(1))?;
            let indent = vm.string("  ")?;
            vm.set(o, "#indent", indent)?;
            let newline = vm.string("\n")?;
            vm.set(o, "#newline", newline)?;
            vm.set(o, "#spaceAfterSeparators", I(1))?;
            o
        }
        (GSON_BUILDER, "setFormattingStyle", [style]) => {
            let indent = vm.obj(*style)?.get("#indent").unwrap_or(Null);
            let newline = vm.obj(*style)?.get("#newline").unwrap_or(Null);
            let space = vm.obj(*style)?.get("#spaceAfterSeparators").unwrap_or(I(0));
            vm.set(o, "#indent", indent)?;
            vm.set(o, "#newline", newline)?;
            vm.set(o, "#spaceAfterSeparators", space)?;
            let pretty = if indent != Null && !vm.text(indent)?.is_empty() { 1 } else { 0 };
            vm.set(o, "#pretty", I(pretty))?;
            o
        }
        (GSON_BUILDER, "setLenient", []) => {
            vm.set(o, "#lenient", I(1))?;
            let strict = strictness_value(vm, "LENIENT")?;
            vm.set(o, "#strictness", strict)?;
            o
        }
        (GSON_BUILDER, "setStrictness", [strict]) => {
            let name = strictness_name(vm, *strict)?;
            let value = strictness_value(vm, &name)?;
            vm.set(o, "#strictness", value)?;
            vm.set(o, "#lenient", I((name == "LENIENT") as i32))?;
            o
        }
        (GSON_BUILDER, "serializeNulls", []) => {
            vm.set(o, "#serializeNulls", I(1))?;
            o
        }
        (GSON_BUILDER, "disableHtmlEscaping", []) => {
            vm.set(o, "#htmlSafe", I(0))?;
            o
        }
        (GSON_BUILDER, "disableInnerClassSerialization", []) => {
            vm.set(o, "#disableInnerClassSerialization", I(1))?;
            vm.set(o, "#customExcluder", I(1))?;
            o
        }
        (GSON_BUILDER, "enableComplexMapKeySerialization", []) => {
            vm.set(o, "#complexMapKeySerialization", I(1))?;
            o
        }
        (GSON_BUILDER, "generateNonExecutableJson", []) => {
            vm.set(o, "#generateNonExecutableJson", I(1))?;
            o
        }
        (GSON_BUILDER, "serializeSpecialFloatingPointValues", []) => {
            vm.set(o, "#serializeSpecialFloatingPointValues", I(1))?;
            o
        }
        (GSON_BUILDER, "disableJdkUnsafe", []) => {
            vm.set(o, "#useJdkUnsafe", I(0))?;
            o
        }
        (GSON_BUILDER, "excludeFieldsWithoutExposeAnnotation", []) => {
            vm.set(o, "#excludeFieldsWithoutExpose", I(1))?;
            vm.set(o, "#customExcluder", I(1))?;
            o
        }
        (GSON_BUILDER, "setVersion", [value]) => {
            let version = match value {
                D(v) => *v,
                F(v) => f64::from(*v),
                I(v) => f64::from(*v),
                J(v) => *v as f64,
                Ref(_) => vm
                    .obj(*value)?
                    .get("#value")
                    .map_or(0.0, |v| v.double().unwrap_or(0.0)),
                _ => 0.0,
            };
            vm.set(o, "#version", D(version))?;
            vm.set(o, "#customExcluder", I(1))?;
            o
        }
        (GSON_BUILDER, "excludeFieldsWithModifiers", args) => {
            let mut modifiers = 0i32;
            for value in flatten_args(vm, args) {
                if let Ok(modifier) = value.int() {
                    modifiers |= modifier;
                }
            }
            vm.set(o, "#excludeModifiers", I(modifiers))?;
            vm.set(o, "#customExcluder", I(1))?;
            o
        }
        (GSON_BUILDER, "setFieldNamingPolicy", [policy]) => {
            vm.set(o, "#fieldNamingStrategy", *policy)?;
            o
        }
        (GSON_BUILDER, "setFieldNamingStrategy", [strategy]) => {
            vm.set(o, "#fieldNamingStrategy", *strategy)?;
            o
        }
        (GSON_BUILDER, "setExclusionStrategies", args) => {
            let strategies = flatten_args(vm, args);
            list_set(vm, o, "#serExclusions", &strategies)?;
            list_set(vm, o, "#deserExclusions", &strategies)?;
            vm.set(o, "#customExcluder", I(1))?;
            o
        }
        (GSON_BUILDER, "addSerializationExclusionStrategy", [strategy]) => {
            list_push(vm, o, "#serExclusions", *strategy)?;
            vm.set(o, "#customExcluder", I(1))?;
            o
        }
        (GSON_BUILDER, "addDeserializationExclusionStrategy", [strategy]) => {
            list_push(vm, o, "#deserExclusions", *strategy)?;
            vm.set(o, "#customExcluder", I(1))?;
            o
        }
        (GSON_BUILDER, "setLongSerializationPolicy", [policy]) => {
            vm.set(o, "#longSerializationPolicy", *policy)?;
            o
        }
        (GSON_BUILDER, "setObjectToNumberStrategy", [policy]) => {
            vm.set(o, "#objectToNumberStrategy", *policy)?;
            o
        }
        (GSON_BUILDER, "setNumberToNumberStrategy", [policy]) => {
            vm.set(o, "#numberToNumberStrategy", *policy)?;
            o
        }
        (GSON_BUILDER, "setDateFormat", [value]) => {
            if vm.kind(*value).ok() == Some("java/lang/String") {
                vm.set(o, "#datePattern", *value)?;
                vm.set(o, "#dateStyle", I(-1))?;
                vm.set(o, "#timeStyle", I(-1))?;
            } else if let Ok(style) = value.int() {
                vm.set(o, "#datePattern", Null)?;
                vm.set(o, "#dateStyle", I(style))?;
                vm.set(o, "#timeStyle", I(2))?;
            }
            o
        }
        (GSON_BUILDER, "setDateFormat", [I(date), I(time)]) => {
            vm.set(o, "#datePattern", Null)?;
            vm.set(o, "#dateStyle", I(*date))?;
            vm.set(o, "#timeStyle", I(*time))?;
            o
        }
        (GSON_BUILDER, "registerTypeAdapter", [ty, adapter]) => {
            let class = vm.kind(*adapter)?.to_owned();
            if vm.is_assignable(h, &class, INSTANCE_CREATOR) {
                list_push_pair(vm, o, "#instanceCreators", *ty, *adapter)?;
            } else {
                list_push_pair(vm, o, "#adapters", *ty, *adapter)?;
                let kind = vm.string("adapter")?;
                list_push_triple(vm, o, "#factoryOrder", kind, *ty, *adapter)?;
            }
            o
        }
        (GSON_BUILDER, "registerTypeHierarchyAdapter", [base, adapter]) => {
            list_push_pair(vm, o, "#hierarchyAdapters", *base, *adapter)?;
            let class = vm.kind(*adapter)?.to_owned();
            let kind = vm.string("hierarchy_adapter")?;
            if vm.is_assignable(h, &class, TYPE_ADAPTER) {
                list_push_triple(vm, o, "#factoryOrder", kind, *base, *adapter)?;
            } else {
                list_push_triple(vm, o, "#hierarchyOrder", kind, *base, *adapter)?;
            }
            o
        }
        (GSON_BUILDER, "registerTypeAdapterFactory", [factory]) => {
            list_push(vm, o, "#factories", *factory)?;
            let kind = vm.string("factory")?;
            list_push_triple(vm, o, "#factoryOrder", kind, Null, *factory)?;
            o
        }
        (GSON_BUILDER, "addReflectionAccessFilter", [filter]) => {
            list_push(vm, o, "#reflectionFilters", *filter)?;
            o
        }
        (GSON_BUILDER, "create" | "build", []) => {
            let gson = vm.alloc(GSON)?;
            gson_defaults(vm, gson)?;
            copy_config(vm, o, gson)?;
            build_factory_list(h, vm, gson, false)?;
            gson
        }
        (GSON_BUILDER, "toString", []) => vm.string("GsonBuilder")?,
        (TYPE_ADAPTER, "<init>", _) => Void,
        (TYPE_ADAPTER, "write", [writer, value]) => {
            let gson = config_value(vm, o, "#gson");
            let ty = adapter_type(vm, o)?;
            adapter_write(h, vm, gson, o, &ty, *writer, *value)?;
            Void
        }
        (TYPE_ADAPTER, "read", [reader]) => {
            let gson = config_value(vm, o, "#gson");
            let ty = adapter_type(vm, o)?;
            adapter_read(h, vm, gson, o, &ty, *reader)?
        }
        (TYPE_ADAPTER, "toJson", [writer, value]) => {
            let gson = config_value(vm, o, "#gson");
            let ty = adapter_type(vm, o)?;
            let target = *writer;
            let json_writer = if vm.kind(target).ok() == Some(JSON_WRITER) {
                target
            } else {
                let w = json_writer_new(vm, target)?;
                vm.set(w, "#lenient", I(1))?;
                let strict = strictness_value(vm, "LENIENT")?;
                vm.set(w, "#strictness", strict)?;
                vm.set(w, "#serializeNulls", I(1))?;
                vm.set(w, "#htmlSafe", I(0))?;
                w
            };
            adapter_write(h, vm, gson, o, &ty, json_writer, *value)?;
            if json_writer != target {
                writer_flush_target(vm, json_writer)?;
            }
            Void
        }
        (TYPE_ADAPTER, "toJson", [value]) => {
            let gson = config_value(vm, o, "#gson");
            let ty = adapter_type(vm, o)?;
            let writer = json_writer_new(vm, Null)?;
            vm.set(writer, "#lenient", I(1))?;
            let strict = strictness_value(vm, "LENIENT")?;
            vm.set(writer, "#strictness", strict)?;
            vm.set(writer, "#serializeNulls", I(1))?;
            vm.set(writer, "#htmlSafe", I(0))?;
            adapter_write(h, vm, gson, o, &ty, writer, *value)?;
            let text = vm.obj(writer)?.text.clone();
            vm.string(&text)?
        }
        (TYPE_ADAPTER, "toJsonTree", [value]) => {
            let gson = config_value(vm, o, "#gson");
            let ty = adapter_type(vm, o)?;
            let writer = json_writer_new(vm, Null)?;
            vm.set(writer, "#lenient", I(1))?;
            let strict = strictness_value(vm, "LENIENT")?;
            vm.set(writer, "#strictness", strict)?;
            vm.set(writer, "#serializeNulls", I(1))?;
            vm.set(writer, "#htmlSafe", I(0))?;
            adapter_write(h, vm, gson, o, &ty, writer, *value)?;
            let text = vm.obj(writer)?.text.clone();
            if text.is_empty() {
                json_vm(vm, &Json::Null)?
            } else {
                let tokens = tokenize_json(&text, true).map_err(|_| vm.exception(JSON_SYNTAX_EXCEPTION))?;
                let mut at = 0usize;
                let json = parse_token_value(vm, &tokens, &mut at)?;
                json_vm(vm, &json)?
            }
        }
        (TYPE_ADAPTER, "fromJson", [source]) => {
            let gson = config_value(vm, o, "#gson");
            let ty = adapter_type(vm, o)?;
            let text = if vm.kind(*source).ok() == Some("java/lang/String") {
                vm.text(*source)?.to_owned()
            } else {
                reader_content(vm, *source)?
            };
            if text.len() > JSON_LIMIT {
                return Err(vm.exception(JSON_SYNTAX_EXCEPTION));
            }
            if text.trim().is_empty() {
                Null
            } else {
                let reader = json_reader_from_text(vm, &text, true)?;
                let outcome = (|| -> Result<Value> {
                    let value = adapter_read(h, vm, gson, o, &ty, reader)?;
                    if reader_peek_token(vm, reader)?.is_some() {
                        return Err(vm.exception(JSON_SYNTAX_EXCEPTION));
                    }
                    Ok(value)
                })();
                outcome.map_err(|error| wrap_json_syntax(vm, error))?
            }
        }
        (TYPE_ADAPTER, "fromJsonTree", [element]) => {
            if *element == Null {
                return Err(vm.exception("java/lang/NullPointerException"));
            }
            let gson = config_value(vm, o, "#gson");
            let ty = adapter_type(vm, o)?;
            let json = json_value(vm, *element)?;
            let text = serde_json::to_string(&json).map_err(|_| "json encode")?;
            let reader = json_reader_from_text(vm, &text, true)?;
            adapter_read(h, vm, gson, o, &ty, reader)?
        }
        (TYPE_ADAPTER, "nullSafe", []) => {
            let gson = config_value(vm, o, "#gson");
            let ty = adapter_type(vm, o)?;
            wrap_null_safe(vm, gson, &ty, o)?
        }
        (TYPE_ADAPTER, "toString", []) => vm.string("TypeAdapter")?,
        (JSON_SERIALIZATION_CONTEXT, "serialize", [value]) => {
            let gson = config_value(vm, o, "#gson");
            gson_to_json_tree(h, vm, gson, *value, None)?
        }
        (JSON_SERIALIZATION_CONTEXT, "serialize", [value, ty]) => {
            let ty = type_from_value(vm, *ty)?;
            let gson = config_value(vm, o, "#gson");
            gson_to_json_tree(h, vm, gson, *value, Some(&ty))?
        }
        (JSON_DESERIALIZATION_CONTEXT, "deserialize", [json]) => {
            let gson = config_value(vm, o, "#gson");
            let ty = JType::object();
            gson_from_json_element(h, vm, gson, *json, &ty)?
        }
        (JSON_DESERIALIZATION_CONTEXT, "deserialize", [json, ty]) => {
            let ty = type_from_value(vm, *ty)?;
            let gson = config_value(vm, o, "#gson");
            gson_from_json_element(h, vm, gson, *json, &ty)?
        }
        _ => return Ok(None),
    };
    Ok(Some(v))
}
