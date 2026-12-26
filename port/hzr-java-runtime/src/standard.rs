//! Bindings for the small JDK surface reachable from client callbacks.
use super::{
    Bindings, Method, Result, VirtualFs,
    Value::{self, *},
    Vm,
};
use crate::{Annotation, AnnotationValue};

fn uri_text(vm: &Vm, o: Value) -> String {
    if let Ok(obj) = vm.obj(o) {
        if let Some(uri) = obj.get("#uri") {
            if let Ok(text) = vm.display(uri) {
                if !text.is_empty() {
                    return text;
                }
            }
        }
        if !obj.text.is_empty() {
            return obj.text.clone();
        }
    }
    String::new()
}

fn format_iso_millis(millis: i64) -> String {
    let days = millis.div_euclid(86_400_000);
    let rem = millis.rem_euclid(86_400_000);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + i64::from(m <= 2);
    format!(
        "{year:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        rem / 3_600_000,
        (rem % 3_600_000) / 60_000,
        (rem % 60_000) / 1000,
        rem % 1000
    )
}

fn object_text_field(vm: &Vm, o: Value, key: &str) -> String {
    vm.obj(o)
        .ok()
        .and_then(|obj| obj.get(key))
        .and_then(|v| {
            if v == Null {
                None
            } else if vm.kind(v).ok() == Some("java/lang/String") {
                vm.text(v).ok().map(str::to_owned)
            } else {
                vm.display(v).ok()
            }
        })
        .unwrap_or_default()
}

fn big_text(vm: &Vm, o: Value) -> String {
    let text = object_text_field(vm, o, "#value");
    if text.is_empty() {
        vm.obj(o).map(|obj| obj.text.clone()).unwrap_or_default()
    } else {
        text
    }
}

fn uuid_text(vm: &Vm, o: Value) -> String {
    let text = object_text_field(vm, o, "#value");
    if text.is_empty() {
        vm.obj(o).map(|obj| obj.text.clone()).unwrap_or_default()
    } else {
        text
    }
}

fn bitset_bits(vm: &Vm, o: Value) -> Vec<i32> {
    let mut bits: Vec<i32> = vm
        .obj(o)
        .map(|obj| {
            obj.elements
                .iter()
                .filter_map(|v| v.int().ok())
                .collect()
        })
        .unwrap_or_default();
    bits.sort_unstable();
    bits.dedup();
    bits
}

fn bitset_store(vm: &mut Vm, o: Value, bits: &[i32]) -> Result<()> {
    let values: Vec<Value> = bits.iter().map(|b| I(*b)).collect();
    vm.obj_mut(o)?.elements = values;
    Ok(())
}

fn append_value_text(vm: &mut Vm, value: Value, desc: &str) -> Result<String> {
    if desc.starts_with("(Z)") {
        return Ok(if value.int().unwrap_or(0) != 0 { "true" } else { "false" }.to_owned());
    }
    if desc.starts_with("(C)") {
        return Ok(char::from_u32(value.int().unwrap_or(0) as u32)
            .map(|c| c.to_string())
            .unwrap_or_default());
    }
    if desc.starts_with("([C)") {
        let mut out = String::new();
        for item in &vm.obj(value)?.elements {
            if let Some(c) = char::from_u32(item.int()? as u32) {
                out.push(c);
            }
        }
        return Ok(out);
    }
    vm.display(value)
}

pub fn is_a(name: &str, parent: &str) -> bool {
    match parent {
        "java/lang/Number" => matches!(
            name,
            "java/lang/Integer"
                | "java/lang/Long"
                | "java/lang/Short"
                | "java/lang/Byte"
                | "java/lang/Double"
                | "java/lang/Float"
                | "java/math/BigDecimal"
                | "java/math/BigInteger"
                | "com/google/gson/internal/LazilyParsedNumber"
                | "java/util/concurrent/atomic/AtomicInteger"
                | "java/util/concurrent/atomic/AtomicLong"
        ),
        "java/lang/CharSequence" => matches!(
            name,
            "java/lang/String" | "java/lang/StringBuilder" | "java/lang/StringBuffer"
        ),
        "java/lang/Appendable" => matches!(
            name,
            "java/lang/StringBuilder"
                | "java/lang/StringBuffer"
                | "java/io/StringWriter"
                | "java/io/BufferedWriter"
                | "java/io/Writer"
                | "java/io/OutputStreamWriter"
        ),
        "java/lang/Enum" => matches!(
            name,
            "com/google/gson/FieldNamingPolicy"
                | "com/google/gson/LongSerializationPolicy"
                | "com/google/gson/ToNumberPolicy"
                | "com/google/gson/Strictness"
                | "com/google/gson/stream/JsonToken"
        ),
        "java/io/Serializable" => matches!(
            name,
            "java/util/Date"
                | "java/util/Calendar"
                | "java/util/UUID"
                | "java/util/Locale"
                | "java/util/BitSet"
                | "java/util/concurrent/atomic/AtomicIntegerArray"
                | "java/util/concurrent/atomic/AtomicLongArray"
                | "java/lang/StringBuilder"
                | "java/lang/StringBuffer"
                | "java/net/URL"
                | "java/net/URI"
                | "java/math/BigDecimal"
                | "java/math/BigInteger"
                | "com/google/gson/internal/LazilyParsedNumber"
        ),
        "java/lang/Cloneable" => matches!(
            name,
            "java/util/Date" | "java/util/Calendar" | "java/util/Locale" | "java/util/BitSet"
        ),
        "java/lang/Throwable" | "java/lang/Exception" | "java/lang/RuntimeException" => {
            (name.starts_with("java/lang/") && name.ends_with("Exception"))
                || matches!(
                    name,
                    "java/util/NoSuchElementException"
                        | "java/util/ConcurrentModificationException"
                )
        }
        "java/lang/IndexOutOfBoundsException" => name == "java/lang/ArrayIndexOutOfBoundsException",
        "java/lang/Iterable" if name == "java/util/ServiceLoader" => true,
        "java/lang/Iterable" | "java/lang/Comparable" if name == "java/nio/file/Path" => true,
        "java/lang/Comparable" => matches!(
            name,
            "java/io/File"
                | "java/nio/ByteBuffer"
                | "java/nio/MappedByteBuffer"
                | "java/nio/file/attribute/FileTime"
                | "java/time/Instant"
                | "java/util/Date"
                | "java/util/Calendar"
                | "java/util/UUID"
                | "java/net/URI"
                | "java/math/BigDecimal"
                | "java/math/BigInteger"
        ),
        "java/nio/Buffer" => matches!(name, "java/nio/ByteBuffer" | "java/nio/MappedByteBuffer"),
        "java/nio/ByteBuffer" => name == "java/nio/MappedByteBuffer",
        "java/nio/file/attribute/UserPrincipal" => name == "java/nio/file/attribute/GroupPrincipal",
        "java/nio/channels/InterruptibleChannel" => name == "java/nio/channels/FileChannel",
        "java/util/stream/BaseStream" => name == "java/util/stream/Stream",
        "java/lang/AutoCloseable" | "java/io/Closeable" => matches!(
            name,
            "java/io/StringReader"
                | "java/io/StringWriter"
                | "java/nio/channels/FileChannel"
                | "java/nio/channels/SeekableByteChannel"
                | "java/nio/channels/FileLock"
                | "java/nio/file/WatchService"
                | "java/nio/file/FileSystem"
                | "java/io/InputStream"
                | "java/io/OutputStream"
                | "java/io/BufferedReader"
                | "java/io/BufferedWriter"
                | "java/nio/file/DirectoryStream"
                | "java/util/stream/Stream"
        ),
        "java/nio/channels/Channel" => matches!(
            name,
            "java/nio/channels/FileChannel"
                | "java/nio/channels/SeekableByteChannel"
                | "java/nio/channels/ByteChannel"
        ),
        "java/nio/channels/ReadableByteChannel"
        | "java/nio/channels/WritableByteChannel"
        | "java/nio/channels/ByteChannel"
        | "java/nio/channels/GatheringByteChannel"
        | "java/nio/channels/ScatteringByteChannel" => {
            matches!(
                name,
                "java/nio/channels/FileChannel"
                    | "java/nio/channels/SeekableByteChannel"
                    | "java/nio/channels/ByteChannel"
            )
        }
        "java/nio/channels/SeekableByteChannel" => name == "java/nio/channels/FileChannel",
        "java/io/Writer" => matches!(
            name,
            "java/io/BufferedWriter" | "java/io/StringWriter" | "java/io/OutputStreamWriter"
        ),
        "java/io/Reader" => matches!(
            name,
            "java/io/BufferedReader" | "java/io/StringReader" | "java/io/InputStreamReader"
        ),
        "java/lang/Appendable" | "java/io/Flushable" => matches!(
            name,
            "java/io/BufferedWriter" | "java/io/StringWriter" | "java/io/OutputStreamWriter"
        ),
        "java/nio/file/Watchable" => name == "java/nio/file/Path",
        "java/nio/file/attribute/BasicFileAttributes" => matches!(
            name,
            "java/nio/file/attribute/PosixFileAttributes"
                | "java/nio/file/attribute/DosFileAttributes"
        ),
        "java/nio/file/attribute/FileAttributeView" => matches!(
            name,
            "java/nio/file/attribute/BasicFileAttributeView"
                | "java/nio/file/attribute/PosixFileAttributeView"
                | "java/nio/file/attribute/DosFileAttributeView"
                | "java/nio/file/attribute/FileOwnerAttributeView"
                | "java/nio/file/attribute/UserDefinedFileAttributeView"
        ),
        "java/nio/file/attribute/BasicFileAttributeView" => matches!(
            name,
            "java/nio/file/attribute/PosixFileAttributeView"
                | "java/nio/file/attribute/DosFileAttributeView"
        ),
        "java/nio/file/attribute/FileOwnerAttributeView" => {
            name == "java/nio/file/attribute/PosixFileAttributeView"
        }
        "java/util/function/Supplier" if name == "java/util/ServiceLoader$Provider" => true,
        "java/lang/Iterable" | "java/util/Collection" => {
            is_a(name, "java/util/List")
                || is_a(name, "java/util/Set")
                || matches!(
                    name,
                    "java/util/ArrayDeque"
                        | "java/util/Deque"
                        | "java/util/Queue"
                        | "java/util/concurrent/ArrayBlockingQueue"
                        | "java/util/concurrent/LinkedBlockingQueue"
                        | "java/util/concurrent/ConcurrentLinkedQueue"
                        | "java/util/PriorityQueue"
                        | "java/nio/file/DirectoryStream"
                )
        }
        "java/util/List" => matches!(
            name,
            "java/util/ArrayList"
                | "com/google/common/collect/ImmutableList"
                | "java/util/LinkedList"
                | "java/util/List"
                | "net/minecraft/core/NonNullList"
        ),
        "java/util/Set" => matches!(
            name,
            "com/google/common/collect/ImmutableSet"
                | "java/util/HashSet"
                | "java/util/LinkedHashSet"
                | "java/util/concurrent/ConcurrentHashMap$KeySetView"
                | "java/util/Set"
        ),
        "java/util/Map" => matches!(
            name,
            "com/google/common/collect/HashBiMap"
                | "com/google/common/collect/BiMap"
                | "java/util/HashMap"
                | "java/util/LinkedHashMap"
                | "java/util/EnumMap"
                | "java/util/IdentityHashMap"
                | "java/util/WeakHashMap"
                | "java/util/concurrent/ConcurrentHashMap"
                | "java/util/TreeMap"
                | "java/util/Map"
        ),
        "[Ljava/lang/Object;" => name.starts_with("[L") || name.starts_with("[["),
        _ => false,
    }
}
fn eq(vm: &Vm, l: Value, r: Value) -> bool {
    if l == r {
        return true;
    }
    let (Ok(a), Ok(b)) = (vm.obj(l), vm.obj(r)) else {
        return false;
    };
    a.class == b.class
        && (a.class == "java/lang/String" && a.text == b.text
            || a.get("#value").is_some() && a.get("#value") == b.get("#value"))
}

fn path_text(vm: &Vm, v: Value) -> Result<String> {
    Ok(vm.text(v)?.to_owned())
}
fn path_value(vm: &mut Vm, text: &str) -> Result<Value> {
    let normalized = VirtualFs::normalize(text).unwrap_or_else(|| text.to_owned());
    vm.intern("java/nio/file/Path", &normalized)
}
fn path_parent(text: &str) -> Option<&str> {
    text.rsplit_once('/').map(|(parent, _)| parent)
}
fn path_name(text: &str) -> &str {
    text.rsplit('/').next().unwrap_or(text)
}
fn path_components(text: &str) -> Vec<&str> {
    text.split('/').filter(|part| !part.is_empty()).collect()
}
fn reader_text(vm: &Vm, o: Value) -> Result<String> {
    if let Some(content) = vm.obj(o)?.get("#content") {
        return Ok(vm.text(content)?.to_owned());
    }
    Ok(vm.obj(o)?.text.clone())
}
fn byte_array(vm: &mut Vm, data: &[u8]) -> Result<Value> {
    let values: Vec<Value> = data.iter().map(|b| I(i32::from(*b))).collect();
    vm.sequence("[B", &values)
}
fn bytes_of(vm: &Vm, v: Value) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    for value in &vm.obj(v)?.elements {
        out.push(value.int()? as u8);
    }
    Ok(out)
}
pub(crate) fn box_primitive(vm: &mut Vm, class: &str, value: Value) -> Result<Value> {
    let obj = if class == "java/lang/Boolean" {
        vm.intern(class, if value.boolean()? { "true" } else { "false" })?
    } else {
        vm.alloc(class)?
    };
    vm.set(obj, "#value", value)?;
    Ok(obj)
}

fn regex_escape(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if "\\.^$|?*+()[]{}".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}
fn descriptor_class_name(desc: &str) -> String {
    if let Some(inner) = desc.strip_prefix('L').and_then(|s| s.strip_suffix(';')) {
        return inner.to_owned();
    }
    match desc {
        "B" => "byte",
        "C" => "char",
        "D" => "double",
        "F" => "float",
        "I" => "int",
        "J" => "long",
        "S" => "short",
        "Z" => "boolean",
        "V" => "void",
        _ => desc,
    }
    .to_owned()
}
fn annotation_value(vm: &mut Vm, value: &AnnotationValue) -> Result<Value> {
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
        AnnotationValue::Class(desc) => {
            vm.intern("java/lang/Class", &descriptor_class_name(desc))?
        }
        AnnotationValue::Enum { kind, name } => {
            vm.intern(&descriptor_class_name(kind), name)?
        }
        AnnotationValue::Array(values) => {
            let mut out = Vec::with_capacity(values.len());
            for value in values {
                out.push(annotation_value(vm, value)?);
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
        AnnotationValue::Annotation(annotation) => annotation_object(vm, annotation)?,
    })
}
pub(crate) fn annotation_object(vm: &mut Vm, annotation: &Annotation) -> Result<Value> {
    let class = descriptor_class_name(&annotation.kind);
    let object = vm.alloc(&class)?;
    let kind = vm.string(&annotation.kind)?;
    vm.set(object, "#kind", kind)?;
    for (key, value) in &annotation.raw {
        let value = annotation_value(vm, value)?;
        vm.set(object, key, value)?;
    }
    Ok(object)
}
fn annotation_array(vm: &mut Vm, annotations: &[Annotation]) -> Result<Value> {
    let mut out = Vec::with_capacity(annotations.len());
    for annotation in annotations {
        out.push(annotation_object(vm, annotation)?);
    }
    vm.sequence("[Ljava/lang/annotation/Annotation;", &out)
}
fn field_annotations(vm: &mut Vm, class: &str, index: usize) -> Result<Value> {
    let annotations = vm
        .classes
        .field_annotations(class, index)
        .unwrap_or_default()
        .to_vec();
    annotation_array(vm, &annotations)
}
fn class_annotations(vm: &mut Vm, class: &str) -> Result<Value> {
    let annotations = vm
        .classes
        .class_annotations(class)
        .unwrap_or_default()
        .to_vec();
    annotation_array(vm, &annotations)
}
fn find_annotation(vm: &mut Vm, annotations: Value, class: &str) -> Result<Value> {
    for annotation in &vm.obj(annotations)?.elements {
        if vm.kind(*annotation)? == class {
            return Ok(*annotation);
        }
    }
    Ok(Null)
}
fn box_field_value(vm: &mut Vm, descriptor: &str, value: Value) -> Result<Value> {
    if value == Null || value == Void {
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
    box_primitive(vm, class, value)
}
fn unbox_field_value(vm: &Vm, descriptor: &str, value: Value) -> Result<Value> {
    if value == Null {
        return Ok(Value::default_for(descriptor)?);
    }
    if !matches!(descriptor, "Z" | "B" | "S" | "C" | "I" | "J" | "F" | "D") {
        return Ok(value);
    }
    if let Ref(_) = value {
        if let Some(inner) = vm.obj(value)?.get("#value") {
            return Ok(inner);
        }
    }
    Ok(value)
}
pub(crate) fn reader_content(vm: &Vm, reader: Value) -> Result<String> {
    if let Some(content) = vm.obj(reader)?.get("#content") {
        return Ok(vm.text(content)?.to_owned());
    }
    if vm.kind(reader)? == "java/lang/String" {
        return Ok(vm.text(reader)?.to_owned());
    }
    Ok(vm.obj(reader)?.text.clone())
}
pub(crate) fn writer_append(vm: &mut Vm, o: Value, text: &str) -> Result<()> {
    if text.is_empty() {
        return Ok(());
    }
    vm.reserve(text.len())?;
    vm.obj_mut(o)?.text.push_str(text);
    Ok(())
}
pub(crate) fn writer_flush(vm: &mut Vm, o: Value) -> Result<()> {
    let Some(path) = vm.obj(o)?.get("#path") else {
        return Ok(());
    };
    let path = path_text(vm, path)?;
    let text = vm.obj(o)?.text.clone();
    let append = vm.obj(o)?.get("#append").map_or(0, |v| v.int().unwrap_or(0)) != 0;
    if append {
        let mut existing = vm.fs.read(&path).map_err(|_| "file read failed")?.unwrap_or_default();
        existing.extend_from_slice(text.as_bytes());
        vm.fs.write(&path, &existing).map_err(|_| "file write failed")?;
    } else {
        let position = vm.obj(o)?.get("#position").map_or(0, |v| v.long().unwrap_or(0)).max(0) as u64;
        vm.fs
            .write_range(&path, position, text.as_bytes(), false)
            .map_err(|_| "file write failed")?;
        let next = position + text.len() as u64;
        vm.set(o, "#position", J(next as i64))?;
    }
    vm.obj_mut(o)?.text.clear();
    Ok(())
}
pub fn call(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    m: &Method,
    receiver: Option<Value>,
    a: &[Value],
) -> Result<Option<Value>> {
    if let Some(v) = super::nio::call(vm, h, m, receiver, a)? {
        return Ok(Some(v));
    }
    let o = receiver.unwrap_or(Null);
    if o != Null {
        if let Ok(kind) = vm.kind(o).map(str::to_owned) {
            if vm.is_assignable(h, &kind, "java/lang/Enum") {
                match (m.name.as_str(), m.desc.as_str()) {
                    ("name" | "toString", "()Ljava/lang/String;") => {
                        if let Some(name) = vm.obj(o)?.get("#name") {
                            return Ok(Some(name));
                        }
                        let text = vm.obj(o)?.text.clone();
                        return Ok(Some(vm.string(&text)?));
                    }
                    ("ordinal", "()I") => {
                        return Ok(Some(vm.obj(o)?.get("#ordinal").unwrap_or(I(0))));
                    }
                    ("compareTo", "(Ljava/lang/Enum;)I") => {
                        let left = vm.obj(o)?.get("#ordinal").unwrap_or(I(0)).int()?;
                        let right = if a.first().copied().unwrap_or(Null) == Null {
                            0
                        } else {
                            vm.obj(a[0])?.get("#ordinal").unwrap_or(I(0)).int()?
                        };
                        return Ok(Some(I(left.cmp(&right) as i32)));
                    }
                    ("equals", "(Ljava/lang/Object;)Z") => {
                        return Ok(Some(I((a.first().copied().unwrap_or(Null) == o) as i32)));
                    }
                    ("getDeclaringClass", "()Ljava/lang/Class;") => {
                        return Ok(Some(vm.intern("java/lang/Class", &kind)?));
                    }
                    _ => {}
                }
            }
        }
    }
    let owner = m.owner.as_str();
    let c = match vm.kind(o).ok() {
        Some("java/io/BufferedWriter")
            if matches!(
                owner,
                "java/io/Closeable" | "java/lang/AutoCloseable" | "java/io/Writer" | "java/lang/Appendable" | "java/io/Flushable"
            ) =>
        {
            "java/io/BufferedWriter"
        }
        Some("java/io/BufferedReader")
            if matches!(owner, "java/io/Closeable" | "java/lang/AutoCloseable" | "java/io/Reader") =>
        {
            "java/io/BufferedReader"
        }
        Some("java/io/StringWriter")
            if matches!(
                owner,
                "java/io/Closeable"
                    | "java/lang/AutoCloseable"
                    | "java/io/Writer"
                    | "java/lang/Appendable"
                    | "java/io/Flushable"
            ) =>
        {
            "java/io/StringWriter"
        }
        Some("java/io/StringReader")
            if matches!(owner, "java/io/Closeable" | "java/lang/AutoCloseable" | "java/io/Reader") =>
        {
            "java/io/StringReader"
        }
        Some("java/nio/file/DirectoryStream")
            if matches!(owner, "java/lang/Iterable" | "java/io/Closeable" | "java/lang/AutoCloseable") =>
        {
            "java/nio/file/DirectoryStream"
        }
        Some("java/util/stream/Stream")
            if matches!(
                owner,
                "java/util/stream/BaseStream" | "java/lang/AutoCloseable" | "java/io/Closeable"
            ) =>
        {
            "java/util/stream/Stream"
        }
        _ => owner,
    };
    let (c, n, d) = (c, m.name.as_str(), m.desc.as_str());
    let result = match (c, n, d, a) {
        ("java/net/URI", "<init>", _, [s]) => {
            let text = vm.display(*s)?;
            vm.set(o, "#uri", *s)?;
            let _ = text;
            Void
        }
        ("java/net/URI", "toString" | "toASCIIString", _, []) => {
            let text = uri_text(vm, o);
            vm.string(&text)?
        }
        ("java/net/URI", "getScheme", _, []) => {
            let text = uri_text(vm, o);
            if let Some((scheme, _)) = text.split_once("://") {
                vm.string(scheme)?
            } else if let Some((scheme, _)) = text.split_once(':') {
                vm.string(scheme)?
            } else {
                Null
            }
        }
        ("java/net/URI", "getHost", _, []) => {
            let text = uri_text(vm, o);
            if let Some((_, rest)) = text.split_once("://") {
                let host = rest.split('/').next().unwrap_or("").split('?').next().unwrap_or("").split(':').next().unwrap_or("");
                vm.string(host)?
            } else {
                Null
            }
        }
        ("java/net/URI", "getPort", _, []) => {
            let text = uri_text(vm, o);
            let port = text.split_once("://").and_then(|(_, rest)| rest.split('/').next()).and_then(|host| host.split(':').nth(1)).and_then(|p| p.parse::<i32>().ok()).unwrap_or(-1);
            I(port)
        }
        ("java/net/URI", "getPath", _, []) => {
            let text = uri_text(vm, o);
            let path = text.split_once("://").and_then(|(_, rest)| rest.find('/').map(|i| &rest[i..])).unwrap_or("").split('?').next().unwrap_or("");
            vm.string(path)?
        }
        ("java/net/URI", "getQuery", _, []) => {
            let text = uri_text(vm, o);
            if let Some((_, q)) = text.split_once('?') { vm.string(q)? } else { Null }
        }
        ("java/net/URI", "getUserInfo", _, []) => Null,
        ("java/net/URI", "isAbsolute", _, []) => I(1),
        ("java/net/URI", "normalize", _, []) => o,
        ("java/net/URI", "resolve", _, [other]) => {
            let base = uri_text(vm, o);
            let tail = vm.display(*other)?;
            let joined = if tail.contains("://") { tail } else { format!("{}/{}", base.trim_end_matches('/'), tail.trim_start_matches('/')) };
            let uri = vm.alloc("java/net/URI")?;
            let text = vm.string(&joined)?;
            vm.set(uri, "#uri", text)?;
            uri
        }
        ("java/net/URL", "<init>", _, [s]) => {
            vm.set(o, "#uri", *s)?;
            Void
        }
        ("java/net/URL", "toString" | "toExternalForm", _, []) => {
            let text = uri_text(vm, o);
            vm.string(&text)?
        }
        ("java/net/URL", "openStream", _, []) => vm.alloc("java/io/InputStream")?,
        ("java/nio/charset/Charset", "forName" | "defaultCharset", _, _) => {
            vm.intern("java/nio/charset/Charset", "UTF-8")?
        }
        ("java/nio/charset/Charset", "name" | "displayName", _, []) => {
            let text = vm.text(o)?.to_owned();
            vm.string(&text)?
        }
        ("java/nio/file/Path", "resolve" | "resolveSibling", _, [other]) => {
            let base = path_text(vm, o)?;
            let tail = path_text(vm, *other)?;
            let joined = if tail.starts_with('/') {
                tail
            } else if n == "resolveSibling" {
                match path_parent(&base) {
                    Some(parent) => format!("{parent}/{tail}"),
                    None => tail,
                }
            } else {
                format!("{base}/{tail}")
            };
            path_value(vm, &joined)?
        }
        ("java/nio/file/Path", "toString", _, []) => {
            let text = path_text(vm, o)?;
            vm.string(&text)?
        }
        ("java/nio/file/Path", "toAbsolutePath" | "toRealPath", _, []) => o,
        ("java/nio/file/Path", "normalize", _, []) => {
            let text = path_text(vm, o)?;
            path_value(vm, &text)?
        }
        ("java/nio/file/Path", "getFileName", _, []) => {
            let text = path_text(vm, o)?;
            path_value(vm, path_name(&text))?
        }
        ("java/nio/file/Path", "getParent", _, []) => {
            let text = path_text(vm, o)?;
            match path_parent(&text) {
                Some(parent) if !parent.is_empty() => path_value(vm, parent)?,
                _ => Null,
            }
        }
        ("java/nio/file/Path", "startsWith", _, [other]) => {
            let left = path_text(vm, o)?;
            let right = path_text(vm, *other)?;
            let base = path_components(&left);
            let tail = path_components(&right);
            I((tail.len() <= base.len() && base[..tail.len()] == tail[..]) as i32)
        }
        ("java/nio/file/Path", "endsWith", _, [other]) => {
            let left = path_text(vm, o)?;
            let right = path_text(vm, *other)?;
            let base = path_components(&left);
            let tail = path_components(&right);
            I((tail.len() <= base.len() && base[base.len() - tail.len()..] == tail[..]) as i32)
        }
        ("java/nio/file/Path", "equals", _, [other]) => {
            let left = path_text(vm, o)?;
            let right = path_text(vm, *other)?;
            let left = VirtualFs::normalize(&left).unwrap_or_default();
            let right = VirtualFs::normalize(&right).unwrap_or_default();
            I((left == right) as i32)
        }
        ("java/nio/file/Path", "hashCode", _, []) => {
            let text = path_text(vm, o)?;
            let hash = text.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)));
            I(hash as i32)
        }
        ("java/nio/file/Path", "getNameCount", _, []) => {
            let text = path_text(vm, o)?;
            I(path_components(&text).len() as i32)
        }
        ("java/nio/file/Path", "getName", _, [I(index)]) => {
            let text = path_text(vm, o)?;
            let parts = path_components(&text);
            match usize::try_from(*index).ok().and_then(|i| parts.get(i)) {
                Some(part) => path_value(vm, part)?,
                None => return Err(vm.exception("java/lang/IndexOutOfBoundsException")),
            }
        }
        ("java/nio/file/Path", "toFile", _, []) => {
            let text = path_text(vm, o)?;
            vm.intern("java/io/File", &text)?
        }
        ("java/nio/file/Path", "toUri", _, []) => {
            let text = path_text(vm, o)?;
            vm.intern("java/net/URI", &format!("file:///{text}"))?
        }
        ("java/nio/file/Files", "createDirectories" | "createDirectory", _, [path, ..]) => {
            let text = path_text(vm, *path)?;
            vm.fs.create_dir_all(&text).map_err(|_| "directory creation failed")?;
            *path
        }
        ("java/nio/file/Files", "writeString", _, [path, text, ..]) => {
            let target = path_text(vm, *path)?;
            let value = vm.display(*text)?;
            vm.fs.write(&target, value.as_bytes()).map_err(|_| "file write failed")?;
            *path
        }
        ("java/nio/file/Files", "write", _, [path, bytes, ..]) => {
            let target = path_text(vm, *path)?;
            let data = bytes_of(vm, *bytes)?;
            vm.fs.write(&target, &data).map_err(|_| "file write failed")?;
            *path
        }
        ("java/nio/file/Files", "move" | "copy", _, [source, target, ..]) => {
            let from = path_text(vm, *source)?;
            let to = path_text(vm, *target)?;
            if n == "move" {
                vm.fs.rename(&from, &to).map_err(|_| "file move failed")?;
            } else {
                vm.fs.copy(&from, &to).map_err(|_| "file copy failed")?;
            }
            *target
        }
        ("java/nio/file/Files", "readString", _, [path, ..]) => {
            let target = path_text(vm, *path)?;
            let data = vm.fs.read(&target).map_err(|_| "file read failed")?.unwrap_or_default();
            let text = String::from_utf8_lossy(&data).into_owned();
            vm.string(&text)?
        }
        ("java/nio/file/Files", "readAllBytes", _, [path, ..]) => {
            let target = path_text(vm, *path)?;
            let data = vm.fs.read(&target).map_err(|_| "file read failed")?.unwrap_or_default();
            byte_array(vm, &data)?
        }
        ("java/nio/file/Files", "newBufferedWriter", _, [path, ..]) => {
            let target = path_text(vm, *path)?;
            let writer = vm.alloc("java/io/BufferedWriter")?;
            let path = vm.string(&target)?;
            vm.set(writer, "#path", path)?;
            writer
        }
        ("java/nio/file/Files", "newBufferedReader", _, [path, ..]) => {
            let target = path_text(vm, *path)?;
            let data = vm.fs.read(&target).map_err(|_| vm.exception("java/io/IOException"))?.ok_or_else(|| vm.exception("java/nio/file/NoSuchFileException"))?;
            let text = String::from_utf8_lossy(&data).into_owned();
            let reader = vm.alloc("java/io/BufferedReader")?;
            let content = vm.string(&text)?;
            vm.set(reader, "#content", content)?;
            vm.set(reader, "#pos", I(0))?;
            reader
        }
        ("java/io/StringWriter", "<init>", _, _) => Void,
        ("java/io/StringWriter", "write", _, [value]) => {
            let text = match value {
                I(code) => char::from_u32(*code as u32).map(|c| c.to_string()).unwrap_or_default(),
                Ref(_) if vm.kind(*value)? == "[C" => {
                    let mut out = String::new();
                    for item in &vm.obj(*value)?.elements {
                        if let Some(c) = char::from_u32(item.int()? as u32) {
                            out.push(c);
                        }
                    }
                    out
                }
                _ => vm.display(*value)?,
            };
            writer_append(vm, o, &text)?;
            Void
        }
        ("java/io/StringWriter", "write", _, [value, I(off), I(len)]) => {
            let text = match value {
                Ref(_) if vm.kind(*value)? == "[C" => {
                    let mut out = String::new();
                    for item in &vm.obj(*value)?.elements {
                        if let Some(c) = char::from_u32(item.int()? as u32) {
                            out.push(c);
                        }
                    }
                    out
                }
                _ => vm.display(*value)?,
            };
            let chars: Vec<char> = text.chars().collect();
            let start = (*off).max(0) as usize;
            let end = start.saturating_add((*len).max(0) as usize).min(chars.len());
            let slice: String = chars.get(start..end).unwrap_or(&[]).iter().collect();
            writer_append(vm, o, &slice)?;
            Void
        }
        ("java/io/StringWriter", "append", _, [value]) => {
            let text = vm.display(*value)?;
            writer_append(vm, o, &text)?;
            o
        }
        ("java/io/StringWriter", "append", _, [value, I(off), I(len)]) => {
            let text = vm.display(*value)?;
            let chars: Vec<char> = text.chars().collect();
            let start = (*off).max(0) as usize;
            let end = start.saturating_add((*len).max(0) as usize).min(chars.len());
            let slice: String = chars.get(start..end).unwrap_or(&[]).iter().collect();
            writer_append(vm, o, &slice)?;
            o
        }
        ("java/io/StringWriter", "flush" | "close", _, []) => Void,
        ("java/io/StringWriter", "toString", _, []) => vm.string(&vm.obj(o)?.text.clone())?,
        ("java/io/StringWriter", "getBuffer", _, []) => {
            let buffer = vm.alloc("java/lang/StringBuffer")?;
            let text = vm.obj(o)?.text.clone();
            vm.obj_mut(buffer)?.text = text;
            buffer
        }
        ("java/io/StringReader", "<init>", _, [value]) => {
            let text = if vm.kind(*value).ok() == Some("java/lang/String") {
                vm.text(*value)?.to_owned()
            } else {
                vm.display(*value)?
            };
            let content = vm.string(&text)?;
            vm.set(o, "#content", content)?;
            vm.set(o, "#pos", I(0))?;
            Void
        }
        ("java/io/StringReader", "read", _, []) => {
            let text = reader_content(vm, o)?;
            let pos = vm.obj(o)?.get("#pos").unwrap_or(I(0)).int()?.max(0) as usize;
            match text[pos..].chars().next() {
                Some(c) => {
                    vm.set(o, "#pos", I((pos + c.len_utf8()) as i32))?;
                    I(c as i32)
                }
                None => I(-1),
            }
        }
        ("java/io/StringReader", "read", _, [buffer, I(off), I(len)]) => {
            let text = reader_content(vm, o)?;
            let pos = vm.obj(o)?.get("#pos").unwrap_or(I(0)).int()?.max(0) as usize;
            let chars: Vec<char> = text[pos..].chars().take((*len).max(0) as usize).collect();
            let start = (*off).max(0) as usize;
            let mut written = 0;
            for (i, c) in chars.iter().enumerate() {
                let idx = start + i;
                if let Some(slot) = vm.obj_mut(*buffer)?.elements.get_mut(idx) {
                    *slot = I(*c as i32);
                    written += 1;
                }
            }
            vm.set(o, "#pos", I((pos + written) as i32))?;
            I(written as i32)
        }
        ("java/io/StringReader", "ready", _, []) => I(1),
        ("java/io/StringReader", "skip", _, [J(n)]) => {
            let text = reader_content(vm, o)?;
            let pos = vm.obj(o)?.get("#pos").unwrap_or(I(0)).int()?.max(0) as usize;
            let next = pos.saturating_add((*n).max(0) as usize).min(text.len());
            vm.set(o, "#pos", I(next as i32))?;
            J((next - pos) as i64)
        }
        ("java/io/StringReader", "close", _, []) => Void,
        ("java/io/StringReader", "toString", _, []) => vm.string(&reader_content(vm, o)?)?,
        ("java/lang/StringBuffer", "<init>", _, []) => Void,
        ("java/lang/StringBuffer", "<init>", _, [value]) => {
            let text = if vm.kind(*value).ok() == Some("java/lang/String") {
                vm.text(*value)?.to_owned()
            } else if let Ok(capacity) = value.int() {
                String::with_capacity(capacity.max(0) as usize)
            } else {
                vm.display(*value)?
            };
            vm.obj_mut(o)?.text = text;
            Void
        }
        ("java/lang/StringBuffer", "append", _, [value]) => {
            let text = append_value_text(vm, *value, d)?;
            writer_append(vm, o, &text)?;
            o
        }
        ("java/lang/StringBuffer", "toString", _, []) => vm.string(&vm.obj(o)?.text.clone())?,
        ("java/lang/StringBuffer", "length", _, []) => I(vm.obj(o)?.text.encode_utf16().count() as i32),
        ("java/lang/StringBuffer", "charAt", _, [I(i)]) => {
            let c = vm.obj(o)?.text.chars().nth((*i).max(0) as usize).ok_or_else(|| vm.exception("java/lang/StringIndexOutOfBoundsException"))?;
            I(c as i32)
        }
        ("java/lang/StringBuffer", "setLength", _, [I(len)]) => {
            let text = vm.obj(o)?.text.clone();
            let chars: Vec<char> = text.chars().collect();
            let len = (*len).max(0) as usize;
            let mut out: String = chars.iter().take(len).collect();
            while out.chars().count() < len {
                out.push('\0');
            }
            vm.obj_mut(o)?.text = out;
            Void
        }
        ("java/io/BufferedWriter" | "java/io/Writer", "write", _, [value]) => {
            let text = match value {
                I(code) => char::from_u32(*code as u32).map(|c| c.to_string()).unwrap_or_default(),
                Ref(_) if vm.kind(*value)? == "[C" => {
                    let mut out = String::new();
                    for item in &vm.obj(*value)?.elements {
                        if let Some(c) = char::from_u32(item.int()? as u32) {
                            out.push(c);
                        }
                    }
                    out
                }
                _ => vm.display(*value)?,
            };
            writer_append(vm, o, &text)?;
            Void
        }
        ("java/io/BufferedWriter" | "java/io/Writer", "write", _, [value, I(off), I(len)]) => {
            let text = match value {
                Ref(_) if vm.kind(*value)? == "[C" => {
                    let mut out = String::new();
                    for item in &vm.obj(*value)?.elements {
                        if let Some(c) = char::from_u32(item.int()? as u32) {
                            out.push(c);
                        }
                    }
                    out
                }
                _ => vm.display(*value)?,
            };
            let chars: Vec<char> = text.chars().collect();
            let start = (*off).max(0) as usize;
            let end = start.saturating_add((*len).max(0) as usize).min(chars.len());
            let slice: String = chars.get(start..end).unwrap_or(&[]).iter().collect();
            writer_append(vm, o, &slice)?;
            Void
        }
        ("java/io/BufferedWriter" | "java/io/Writer", "newLine", _, []) => {
            writer_append(vm, o, "\n")?;
            Void
        }
        ("java/io/BufferedWriter" | "java/io/Writer", "flush" | "close", _, []) => {
            writer_flush(vm, o)?;
            Void
        }
        ("java/io/Writer", "append", _, [value]) => {
            let text = vm.display(*value)?;
            writer_append(vm, o, &text)?;
            o
        }
        ("java/io/BufferedWriter", "append", _, [value]) => {
            let text = vm.display(*value)?;
            writer_append(vm, o, &text)?;
            o
        }
        ("java/io/Writer" | "java/io/BufferedWriter", "append", _, [value, I(off), I(len)]) => {
            let text = vm.display(*value)?;
            let chars: Vec<char> = text.chars().collect();
            let start = (*off).max(0) as usize;
            let end = start.saturating_add((*len).max(0) as usize).min(chars.len());
            let slice: String = chars.get(start..end).unwrap_or(&[]).iter().collect();
            writer_append(vm, o, &slice)?;
            o
        }
        ("java/io/Reader" | "java/io/BufferedReader", "close", _, []) => Void,
        ("java/io/BufferedReader", "readLine", _, []) => {
            let text = reader_text(vm, o)?;
            let pos = vm.obj(o)?.get("#pos").unwrap_or(I(0)).int()?.max(0) as usize;
            if pos >= text.len() {
                Null
            } else {
                let rest = &text[pos..];
                let (line, next) = match rest.find('\n') {
                    Some(i) => (&rest[..i], pos + i + 1),
                    None => (rest, text.len()),
                };
                let line = line.strip_suffix('\r').unwrap_or(line).to_owned();
                vm.set(o, "#pos", I(next as i32))?;
                vm.string(&line)?
            }
        }
        ("java/io/BufferedReader", "read", _, []) => {
            let text = reader_text(vm, o)?;
            let pos = vm.obj(o)?.get("#pos").unwrap_or(I(0)).int()?.max(0) as usize;
            match text[pos..].chars().next() {
                Some(c) => {
                    vm.set(o, "#pos", I((pos + c.len_utf8()) as i32))?;
                    I(c as i32)
                }
                None => I(-1),
            }
        }
        ("java/io/BufferedReader", "ready", _, []) => I(1),
        ("java/io/BufferedReader", "lines", _, []) => {
            let text = reader_text(vm, o)?;
            let mut lines = Vec::new();
            for line in text.lines() {
                lines.push(vm.string(line)?);
            }
            vm.sequence("java/util/stream/Stream", &lines)?
        }
        ("java/nio/file/Files", "exists", _, [path, ..]) => {
            let target = path_text(vm, *path)?;
            I(vm.fs.exists(&target) as i32)
        }
        ("java/nio/file/Files", "isDirectory", _, [path, ..]) => {
            let target = path_text(vm, *path)?;
            I(vm.fs.is_dir(&target) as i32)
        }
        ("java/nio/file/Files", "isRegularFile", _, [path, ..]) => {
            let target = path_text(vm, *path)?;
            I(vm.fs.is_file(&target) as i32)
        }
        ("java/nio/file/Files", "notExists", _, [path, ..]) => {
            let target = path_text(vm, *path)?;
            I(!vm.fs.exists(&target) as i32)
        }
        ("java/nio/file/Files", "size", _, [path, ..]) => {
            let target = path_text(vm, *path)?;
            let len = vm.fs.read(&target).map_err(|_| "file read failed")?.map_or(0, |d| d.len());
            J(len as i64)
        }
        ("java/nio/file/Files", "delete", _, [path, ..]) => {
            let target = path_text(vm, *path)?;
            if !vm.fs.remove_entry(&target).map_err(|_| "file delete failed")? {
                return Err(vm.exception("java/nio/file/NoSuchFileException"));
            }
            Void
        }
        ("java/nio/file/Files", "deleteIfExists", _, [path, ..]) => {
            let target = path_text(vm, *path)?;
            I(vm.fs.remove_entry(&target).map_err(|_| "file delete failed")? as i32)
        }
        ("java/nio/file/Files", "list", _, [path, ..]) => {
            let target = path_text(vm, *path)?;
            match vm.fs.metadata(&target, true) {
                Ok(Some(meta)) if meta.is_dir => {}
                Ok(Some(_)) => return Err(vm.exception("java/nio/file/NotDirectoryException")),
                Ok(None) => return Err(vm.exception("java/nio/file/NoSuchFileException")),
                Err(_) => return Err(vm.exception("java/io/IOException")),
            }
            let mut values = Vec::new();
            for entry in vm.fs.list(&target).map_err(|_| "directory list failed")? {
                values.push(path_value(vm, &entry)?);
            }
            vm.sequence("java/util/stream/Stream", &values)?
        }
        ("java/nio/file/Files", "newDirectoryStream", _, [path, ..]) => {
            let target = path_text(vm, *path)?;
            match vm.fs.metadata(&target, true) {
                Ok(Some(meta)) if meta.is_dir => {}
                Ok(Some(_)) => return Err(vm.exception("java/nio/file/NotDirectoryException")),
                Ok(None) => return Err(vm.exception("java/nio/file/NoSuchFileException")),
                Err(_) => return Err(vm.exception("java/io/IOException")),
            }
            let mut values = Vec::new();
            for entry in vm.fs.list(&target).map_err(|_| "directory list failed")? {
                values.push(path_value(vm, &entry)?);
            }
            let list = vm.sequence("java/util/ArrayList", &values)?;
            let stream = vm.alloc("java/nio/file/DirectoryStream")?;
            vm.set(stream, "#list", list)?;
            stream
        }
        ("java/nio/file/DirectoryStream", "iterator", _, []) => {
            let list = vm.obj(o)?.get("#list").unwrap_or(Null);
            let iterator = vm.alloc("java/util/Iterator")?;
            vm.set(iterator, "#list", list)?;
            vm.set(iterator, "#index", I(0))?;
            iterator
        }
        ("java/nio/file/DirectoryStream", "close", _, []) => Void,
        ("java/lang/String", "format", _, [locale, template, args]) => {
            let _ = locale;
            let template = vm.text(*template)?.to_owned();
            let values = vm.obj(*args)?.elements.clone();
            let mut out = String::new();
            let mut iter = values.into_iter();
            let mut chars = template.chars().peekable();
            while let Some(c) = chars.next() {
                if c != '%' {
                    out.push(c);
                    continue;
                }
                let mut spec = String::new();
                while let Some(&next) = chars.peek() {
                    if next.is_ascii_alphabetic() {
                        spec.push(chars.next().unwrap());
                        break;
                    }
                    spec.push(chars.next().unwrap());
                }
                let kind = spec.chars().last().unwrap_or('s');
                let value = iter.next().unwrap_or(Null);
                match kind {
                    's' | 'S' => out.push_str(&vm.display(value).unwrap_or_default()),
                    'd' => out.push_str(&value.int().unwrap_or(0).to_string()),
                    'f' => out.push_str(&format!("{:.6}", value.double().unwrap_or(0.0))),
                    'x' | 'X' => out.push_str(&format!("{:x}", value.int().unwrap_or(0))),
                    '%' => out.push('%'),
                    _ => out.push_str(&vm.display(value).unwrap_or_default()),
                }
            }
            vm.string(&out)?
        }
        ("java/lang/String", "format", _, [template, args]) => {
            let template = vm.text(*template)?.to_owned();
            let values = vm.obj(*args)?.elements.clone();
            let mut out = String::new();
            let mut iter = values.into_iter();
            let mut chars = template.chars().peekable();
            while let Some(c) = chars.next() {
                if c != '%' {
                    out.push(c);
                    continue;
                }
                let mut spec = String::new();
                while let Some(&next) = chars.peek() {
                    if next.is_ascii_alphabetic() {
                        spec.push(chars.next().unwrap());
                        break;
                    }
                    spec.push(chars.next().unwrap());
                }
                let kind = spec.chars().last().unwrap_or('s');
                let value = iter.next().unwrap_or(Null);
                match kind {
                    's' | 'S' => out.push_str(&vm.display(value).unwrap_or_default()),
                    'd' => out.push_str(&value.int().unwrap_or(0).to_string()),
                    'f' => out.push_str(&format!("{:.6}", value.double().unwrap_or(0.0))),
                    'x' | 'X' => out.push_str(&format!("{:x}", value.int().unwrap_or(0))),
                    '%' => out.push('%'),
                    _ => out.push_str(&vm.display(value).unwrap_or_default()),
                }
            }
            vm.string(&out)?
        }
        ("java/lang/String", "valueOf", _, [v]) => {
            let text = vm.display(*v)?;
            vm.string(&text)?
        }
        ("java/lang/ThreadLocal", "withInitial", "(Ljava/util/function/Supplier;)Ljava/lang/ThreadLocal;", [supplier]) => {
            let tl = vm.alloc("java/lang/ThreadLocal")?;
            vm.set(tl, "#supplier", *supplier)?;
            tl
        }
        ("java/lang/ThreadLocal", "<init>", "()V", []) => Void,
        ("java/lang/ThreadLocal", "get", "()Ljava/lang/Object;", []) => {
            if let Some(v) = vm.obj(o)?.get("#value") {
                v
            } else if let Some(supplier) = vm.obj(o)?.get("#supplier") {
                let v = vm.apply(h, supplier, &[])?;
                vm.set(o, "#value", v)?;
                v
            } else {
                Null
            }
        }
        ("java/lang/ThreadLocal", "set", "(Ljava/lang/Object;)V", [v]) => {
            vm.set(o, "#value", *v)?;
            Void
        }
        ("java/lang/ThreadLocal", "remove", "()V", []) => {
            vm.obj_mut(o)?.fields.remove("#value");
            Void
        }
        ("java/lang/System", "getProperty", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;", [_, default]) => {
            if *default == Null {
                vm.string("")?
            } else {
                *default
            }
        }
        ("java/lang/System", "getProperty", "(Ljava/lang/String;)Ljava/lang/String;", [_]) => {
            vm.string("")?
        }
        ("java/lang/System", "getenv", "(Ljava/lang/String;)Ljava/lang/String;", [_]) => Null,
        ("java/lang/System", "getenv", "()Ljava/util/Map;", []) => vm.alloc("java/util/HashMap")?,
        ("java/lang/System", "currentTimeMillis", "()J", []) => J(0),
        ("java/lang/System", "nanoTime", "()J", []) => J(0),
        ("java/lang/System", "lineSeparator", "()Ljava/lang/String;", []) => vm.string("\n")?,
        // Service filters inspect the guest type without loading a host class
        // or running the provider's initializer.
        ("java/lang/Class", "getName", "()Ljava/lang/String;", []) => {
            vm.string(&vm.text(o)?.replace('/', "."))?
        }
        ("java/lang/Class", "isInstance", "(Ljava/lang/Object;)Z", [value]) => {
            I(vm.is_instance(h, *value, vm.text(o)?) as i32)
        }
        ("java/lang/Class", "isAssignableFrom", "(Ljava/lang/Class;)Z", [other]) => {
            if *other == Null {
                return Err(vm.exception("java/lang/NullPointerException"));
            }
            if vm.kind(*other)? != "java/lang/Class" {
                return Err("invalid guest class".into());
            }
            I(vm.classes
                .is_a_with(vm.text(*other)?, vm.text(o)?, |name, parent| {
                    h.is_a(name, parent) || is_a(name, parent)
                }) as i32)
        }
        ("java/lang/Class", "cast", "(Ljava/lang/Object;)Ljava/lang/Object;", [value]) => {
            if *value != Null && !vm.is_instance(h, *value, vm.text(o)?) {
                return Err(vm.exception("java/lang/ClassCastException"));
            }
            *value
        }
        ("java/lang/Class", "getClassLoader", "()Ljava/lang/ClassLoader;", [])
        | ("java/lang/ClassLoader", "getSystemClassLoader", "()Ljava/lang/ClassLoader;", [])
        | ("java/lang/Thread", "getContextClassLoader", "()Ljava/lang/ClassLoader;", []) => {
            vm.intern("java/lang/ClassLoader", "guest")?
        }
        ("java/lang/Thread", "currentThread", "()Ljava/lang/Thread;", []) => {
            vm.intern("java/lang/Thread", "guest")?
        }
        (
            "java/util/ServiceLoader",
            "load",
            "(Ljava/lang/Class;)Ljava/util/ServiceLoader;",
            [class],
        )
        | (
            "java/util/ServiceLoader",
            "load",
            "(Ljava/lang/Class;Ljava/lang/ClassLoader;)Ljava/util/ServiceLoader;",
            [class, _],
        ) => {
            if *class == Null {
                return Err(vm.exception("java/lang/NullPointerException"));
            }
            if vm.kind(*class)? != "java/lang/Class" {
                return Err("invalid service type".into());
            }
            if let Some(&loader) = a.get(1)
                && loader != Null
                && loader != vm.intern("java/lang/ClassLoader", "guest")?
            {
                return Err("foreign service loader".into());
            }
            let service = vm.text(*class)?.to_owned();
            let loader = vm.named(c, &service)?;
            reload_services(vm, loader)?;
            loader
        }
        ("java/util/ServiceLoader", "reload", "()V", []) => {
            reload_services(vm, o)?;
            Void
        }
        ("java/util/ServiceLoader", "findFirst", "()Ljava/util/Optional;", []) => {
            let result = vm.alloc("java/util/Optional")?;
            if !vm.obj(o)?.elements.is_empty() {
                let first = service_instance(vm, h, o, 0)?;
                vm.set(result, "#some", first)?;
            }
            result
        }
        (
            "java/util/ServiceLoader" | "java/lang/Iterable",
            "iterator",
            "()Ljava/util/Iterator;",
            [],
        ) if vm.kind(o)? == "java/util/ServiceLoader" => {
            let it = vm.alloc("java/util/Iterator")?;
            vm.set(it, "#list", o)?;
            let token = vm.obj(o)?.get("#epoch").ok_or("missing service epoch")?;
            vm.set(it, "#epoch", token)?;
            it
        }
        (
            "java/util/ServiceLoader" | "java/lang/Iterable",
            "forEach",
            "(Ljava/util/function/Consumer;)V",
            [callback],
        ) if vm.kind(o)? == "java/util/ServiceLoader" => {
            let epoch = vm.obj(o)?.get("#epoch");
            for idx in 0..vm.obj(o)?.elements.len() {
                let value = service_instance(vm, h, o, idx)?;
                vm.apply(h, *callback, &[value])?;
                if epoch != vm.obj(o)?.get("#epoch") {
                    return Err(vm.exception("java/util/ConcurrentModificationException"));
                }
            }
            Void
        }
        ("java/util/ServiceLoader", "stream", "()Ljava/util/stream/Stream;", []) => {
            // Provider handles describe classes without running constructors.
            let service = vm.text(o)?.to_owned();
            let mut providers = Vec::new();
            for idx in 0..vm.obj(o)?.elements.len() {
                let provider = vm.named("java/util/ServiceLoader$Provider", &service)?;
                vm.set(provider, "#provider", I(idx as i32))?;
                providers.push(provider);
            }
            vm.sequence("java/util/stream/Stream", &providers)?
        }
        ("java/util/ServiceLoader$Provider", "type", "()Ljava/lang/Class;", []) => {
            let class = provider_class(vm, o)?;
            vm.intern("java/lang/Class", &class)?
        }
        (
            "java/util/ServiceLoader$Provider" | "java/util/function/Supplier",
            "get",
            "()Ljava/lang/Object;",
            [],
        ) if vm.kind(o)? == "java/util/ServiceLoader$Provider" => {
            let class = provider_class(vm, o)?;
            vm.construct(h, &class, "()V", &[])?
        }
        (
            "java/util/Optional",
            "orElseThrow",
            "(Ljava/util/function/Supplier;)Ljava/lang/Object;",
            [supplier],
        ) => {
            if let Some(v) = vm.obj(o)?.get("#some") {
                v
            } else {
                let err = vm.apply(h, *supplier, &[])?;
                return Err(super::Error::thrown(err, vm.kind(err)?));
            }
        }
        (
            "java/util/concurrent/atomic/AtomicBoolean"
            | "java/util/concurrent/atomic/AtomicInteger",
            "<init>" | "set",
            _,
            [I(v)],
        ) => {
            vm.set(o, "#atomic", I(*v))?;
            Void
        }
        (
            "java/util/concurrent/atomic/AtomicBoolean"
            | "java/util/concurrent/atomic/AtomicInteger",
            "<init>",
            _,
            [],
        ) => Void,
        (
            "java/util/concurrent/atomic/AtomicBoolean"
            | "java/util/concurrent/atomic/AtomicInteger",
            "get",
            _,
            [],
        ) => vm.obj(o)?.get("#atomic").unwrap_or(I(0)),
        (
            "java/util/concurrent/atomic/AtomicInteger",
            "incrementAndGet" | "getAndIncrement" | "decrementAndGet" | "getAndDecrement",
            _,
            [],
        ) => {
            let old = vm.obj(o)?.get("#atomic").unwrap_or(I(0)).int()?;
            let new = old.wrapping_add(if n.to_ascii_lowercase().contains("increment") {
                1
            } else {
                -1
            });
            vm.set(o, "#atomic", I(new))?;
            I(if n.starts_with("get") { old } else { new })
        }
        ("java/lang/ClassValue", "<init>", _, []) => Void,
        ("java/lang/ClassValue", "get", _, [_]) => Null,
        ("java/lang/ClassValue", "remove", _, [_]) => Void,
        ("java/util/concurrent/ThreadPoolExecutor", "<init>", _, _) => Void,
        ("java/util/concurrent/ThreadPoolExecutor$AbortPolicy" | "java/util/concurrent/ThreadPoolExecutor$CallerRunsPolicy" | "java/util/concurrent/ThreadPoolExecutor$DiscardPolicy" | "java/util/concurrent/ThreadPoolExecutor$DiscardOldestPolicy", "<init>", _, []) => Void,
        ("java/util/concurrent/TimeUnit", "toNanos" | "toMicros" | "toMillis" | "toSeconds" | "toMinutes" | "toHours" | "toDays", _, [J(v)]) => {
            let unit = vm.text(o)?;
            let factor: i64 = match (n, unit) {
                ("toNanos", "SECONDS") => 1_000_000_000,
                ("toNanos", "MILLISECONDS") => 1_000_000,
                ("toNanos", "MICROSECONDS") => 1_000,
                ("toMillis", "SECONDS") => 1_000,
                ("toMillis", "MINUTES") => 60_000,
                ("toMillis", "HOURS") => 3_600_000,
                ("toSeconds", "MINUTES") => 60,
                ("toSeconds", "HOURS") => 3_600,
                ("toSeconds", "DAYS") => 86_400,
                ("toMinutes", "HOURS") => 60,
                ("toMinutes", "DAYS") => 1_440,
                ("toHours", "DAYS") => 24,
                _ => 1,
            };
            J(v.wrapping_mul(factor))
        }
        ("java/util/regex/Pattern", "compile", _, [regex]) => {
            let p = vm.alloc("java/util/regex/Pattern")?;
            vm.set(p, "#pattern", *regex)?;
            p
        }
        ("java/util/regex/Pattern", "matcher", _, [input]) => {
            let m = vm.alloc("java/util/regex/Matcher")?;
            vm.set(m, "#pattern", o)?;
            vm.set(m, "#input", *input)?;
            m
        }
        ("java/util/regex/Pattern", "quote", _, [s]) => {
            let text = vm.display(*s)?;
            vm.string(&regex_escape(&text))?
        }
        ("java/util/regex/Pattern", "pattern", _, []) => vm.obj(o)?.get("#pattern").unwrap_or(Null),
        ("java/util/regex/Pattern", "toString", _, []) => vm.obj(o)?.get("#pattern").unwrap_or(Null),
        ("java/util/regex/Matcher", "matches" | "find" | "lookingAt", _, _) => I(0),
        ("java/util/regex/Matcher", "group", _, _) => vm.string("")?,
        ("java/util/regex/Matcher", "groupCount", _, []) => I(0),
        ("java/util/regex/Matcher", "start" | "end", _, _) => I(0),
        ("java/util/regex/Matcher", "replaceAll" | "replaceFirst", _, [replacement]) => {
            let input = vm.obj(o)?.get("#input").map(|v| vm.display(v).unwrap_or_default()).unwrap_or_default();
            let _ = replacement;
            vm.string(&input)?
        }
        ("java/util/regex/Matcher", "reset", _, _) => o,
        ("java/lang/Class", "getAnnotation", _, [annotation_class]) => {
            let class = vm.text(o)?.to_owned();
            let wanted = vm.text(*annotation_class)?.to_owned();
            let annotations = vm.classes.class_annotations(&class).unwrap_or_default().to_vec();
            let mut found = Null;
            for annotation in &annotations {
                if descriptor_class_name(&annotation.kind) == wanted {
                    found = annotation_object(vm, annotation)?;
                    break;
                }
            }
            found
        }
        ("java/lang/Class", "isAnnotationPresent", _, [annotation_class]) => {
            let class = vm.text(o)?.to_owned();
            let wanted = vm.text(*annotation_class)?.to_owned();
            let present = vm
                .classes
                .class_annotations(&class)
                .unwrap_or_default()
                .iter()
                .any(|annotation| descriptor_class_name(&annotation.kind) == wanted);
            I(present as i32)
        }
        ("java/lang/Class", "getAnnotations" | "getDeclaredAnnotations", _, []) => {
            let class = vm.text(o)?.to_owned();
            class_annotations(vm, &class)?
        }
        ("java/lang/Class", "getTypeName", _, []) => {
            let name = vm.text(o)?.replace('/', ".");
            vm.string(&name)?
        }
        ("java/lang/Class", "getDeclaredFields" | "getFields", _, []) => {
            let name = vm.text(o)?.to_owned();
            let fields = vm
                .classes
                .file(&name)
                .map(|file| {
                    file.fields
                        .iter()
                        .map(|f| (f.name.clone(), f.access, f.descriptor.clone()))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let mut out = Vec::new();
            for (index, (field_name, access, descriptor)) in fields.into_iter().enumerate() {
                let field = vm.alloc("java/lang/reflect/Field")?;
                let text = vm.string(&field_name)?;
                vm.set(field, "#name", text)?;
                vm.set(field, "#modifiers", I(access as i32))?;
                vm.set(field, "#declaringClass", o)?;
                let desc = vm.string(&descriptor)?;
                vm.set(field, "#descriptor", desc)?;
                let annotations = field_annotations(vm, &name, index)?;
                vm.set(field, "#annotations", annotations)?;
                if let Some(signature) = vm.classes.field_signature(&name, index).map(str::to_owned) {
                    let signature = vm.string(&signature)?;
                    vm.set(field, "#signature", signature)?;
                }
                out.push(field);
            }
            vm.sequence("[Ljava/lang/reflect/Field;", &out)?
        }
        ("java/lang/Class", "getDeclaredField" | "getField", _, [name]) => {
            let class_name = vm.text(o)?.to_owned();
            let field_name = vm.text(*name)?.to_owned();
            let mut found = None;
            let mut current = class_name.clone();
            for _ in 0..64 {
                let Some(file) = vm.classes.file(&current) else { break };
                if let Some((index, f)) = file
                    .fields
                    .iter()
                    .enumerate()
                    .find(|(_, f)| f.name == field_name)
                {
                    found = Some((current.clone(), index, f.access, f.descriptor.clone()));
                    break;
                }
                if file.super_name.is_empty() || file.super_name == "java/lang/Object" {
                    break;
                }
                current = file.super_name.clone();
            }
            if let Some((declaring, index, access, descriptor)) = found {
                let field = vm.alloc("java/lang/reflect/Field")?;
                let text = vm.string(&field_name)?;
                vm.set(field, "#name", text)?;
                vm.set(field, "#modifiers", I(access as i32))?;
                let declaring_class = vm.intern("java/lang/Class", &declaring)?;
                vm.set(field, "#declaringClass", declaring_class)?;
                let desc = vm.string(&descriptor)?;
                vm.set(field, "#descriptor", desc)?;
                let annotations = field_annotations(vm, &declaring, index)?;
                vm.set(field, "#annotations", annotations)?;
                if let Some(signature) = vm.classes.field_signature(&declaring, index).map(str::to_owned) {
                    let signature = vm.string(&signature)?;
                    vm.set(field, "#signature", signature)?;
                }
                field
            } else {
                return Err(vm.exception("java/lang/NoSuchFieldException"));
            }
        }
        ("java/lang/Class", "getDeclaredMethods" | "getMethods", _, []) => {
            vm.sequence("[Ljava/lang/reflect/Method;", &[])?
        }
        ("java/lang/Class", "getDeclaredConstructors" | "getConstructors", _, []) => {
            vm.sequence("[Ljava/lang/reflect/Constructor;", &[])?
        }
        ("java/lang/Class", "getSimpleName", _, []) => {
            let name = vm.text(o)?.to_owned();
            let simple = name.rsplit('/').next().unwrap_or(&name).rsplit('$').next().unwrap_or(&name).to_owned();
            vm.string(&simple)?
        }
        ("java/lang/Class", "getCanonicalName", _, []) => {
            let name = vm.text(o)?.replace('/', ".");
            vm.string(&name)?
        }
        ("java/lang/Class", "getPackageName", _, []) => {
            let name = vm.text(o)?.to_owned();
            let pkg = name.rsplit_once('/').map(|(p, _)| p.replace('/', ".")).unwrap_or_default();
            vm.string(&pkg)?
        }
        ("java/lang/Class", "getSuperclass", _, []) => {
            let name = vm.text(o)?.to_owned();
            let parent = vm.classes.file(&name).map(|f| f.super_name.clone()).unwrap_or_default();
            if parent.is_empty() || parent == "java/lang/Object" {
                Null
            } else {
                vm.intern("java/lang/Class", &parent)?
            }
        }
        ("java/lang/Class", "getInterfaces", _, []) => {
            vm.sequence("[Ljava/lang/Class;", &[])?
        }
        ("java/lang/Class", "isInterface" | "isEnum" | "isArray" | "isPrimitive" | "isAnnotation", _, []) => {
            let name = vm.text(o)?.to_owned();
            let result = match n {
                "isInterface" => vm.classes.loaded.get(&name).is_some_and(|cl| cl.info.access & 0x200 != 0),
                "isEnum" => vm.classes.loaded.get(&name).is_some_and(|cl| cl.info.access & 0x4000 != 0),
                "isArray" => name.starts_with('['),
                "isPrimitive" => matches!(name.as_str(), "boolean" | "byte" | "char" | "short" | "int" | "long" | "float" | "double" | "void"),
                _ => false,
            };
            I(result as i32)
        }
        ("java/lang/Class", "isAssignableFrom", _, [other]) => {
            let target = vm.text(o)?.to_owned();
            let source = vm.text(*other)?.to_owned();
            I(vm.classes.is_a_with(&source, &target, |n, p| h.is_a(n, p) || is_a(n, p)) as i32)
        }
        ("java/lang/Class", "getComponentType", _, []) => {
            let name = vm.text(o)?.to_owned();
            if let Some(rest) = name.strip_prefix('[') {
                let component = match rest {
                    "I" => "int",
                    "J" => "long",
                    "F" => "float",
                    "D" => "double",
                    "Z" => "boolean",
                    "B" => "byte",
                    "S" => "short",
                    "C" => "char",
                    _ => rest.strip_prefix('L').and_then(|s| s.strip_suffix(';')).unwrap_or(rest),
                };
                vm.intern("java/lang/Class", component)?
            } else {
                Null
            }
        }
        ("java/lang/Class", "getEnumConstants", _, []) => {
            let name = vm.text(o)?.to_owned();
            let fields = vm
                .classes
                .file(&name)
                .map(|file| {
                    file.fields
                        .iter()
                        .filter(|f| f.access & 0x4000 != 0)
                        .map(|f| f.name.clone())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let mut values = Vec::new();
            for field in fields {
                values.push(vm.intern(&name, &field)?);
            }
            vm.sequence(&format!("[L{name};"), &values)?
        }
        ("java/lang/reflect/Field", "getName", _, []) => vm.obj(o)?.get("#name").unwrap_or(Null),
        ("java/lang/reflect/Field", "getModifiers", _, []) => vm.obj(o)?.get("#modifiers").unwrap_or(I(0)),
        ("java/lang/reflect/Field", "isSynthetic", _, []) => {
            let modifiers = vm.obj(o)?.get("#modifiers").unwrap_or(I(0)).int()?;
            I(((modifiers & 0x1000) != 0) as i32)
        }
        ("java/lang/reflect/Field", "isEnumConstant", _, []) => {
            let modifiers = vm.obj(o)?.get("#modifiers").unwrap_or(I(0)).int()?;
            I(((modifiers & 0x4000) != 0) as i32)
        }
        ("java/lang/reflect/Field", "getDeclaringClass", _, []) => vm.obj(o)?.get("#declaringClass").unwrap_or(Null),
        ("java/lang/reflect/Field", "getType", _, []) => {
            let desc = vm.obj(o)?.get("#descriptor").map(|v| vm.text(v).unwrap_or("Ljava/lang/Object;").to_owned()).unwrap_or_else(|| "Ljava/lang/Object;".into());
            let name = match desc.as_str() {
                "I" => "int",
                "J" => "long",
                "F" => "float",
                "D" => "double",
                "Z" => "boolean",
                "B" => "byte",
                "S" => "short",
                "C" => "char",
                "V" => "void",
                _ => desc.strip_prefix('L').and_then(|s| s.strip_suffix(';')).unwrap_or(&desc),
            };
            vm.intern("java/lang/Class", name)?
        }
        ("java/lang/reflect/Field", "setAccessible" | "set", _, _) if n == "setAccessible" => Void,
        ("java/lang/reflect/Field", "trySetAccessible", _, []) => I(1),
        ("java/lang/reflect/Field", "isAccessible", _, []) => I(1),
        ("java/lang/reflect/Field", "isAnnotationPresent", _, [annotation_class]) => {
            let wanted = vm.text(*annotation_class)?.to_owned();
            let annotations = vm.obj(o)?.get("#annotations").unwrap_or(Null);
            let present = if annotations == Null {
                false
            } else {
                vm.obj(annotations)?.elements.iter().any(|annotation| {
                    vm.kind(*annotation).ok() == Some(wanted.as_str())
                })
            };
            I(present as i32)
        }
        ("java/lang/reflect/Field", "getAnnotation", _, [annotation_class]) => {
            let wanted = vm.text(*annotation_class)?.to_owned();
            let annotations = vm.obj(o)?.get("#annotations").unwrap_or(Null);
            if annotations == Null {
                Null
            } else {
                let found = vm
                    .obj(annotations)?
                    .elements
                    .iter()
                    .copied()
                    .find(|annotation| vm.kind(*annotation).ok() == Some(wanted.as_str()));
                found.unwrap_or(Null)
            }
        }
        ("java/lang/reflect/Field", "getDeclaredAnnotations" | "getAnnotations", _, []) => {
            vm.obj(o)?.get("#annotations").unwrap_or(Null)
        }
        ("java/lang/reflect/Field", "get" | "getObject", _, [target]) => {
            let name = vm.obj(o)?.get("#name").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let desc = vm.obj(o)?.get("#descriptor").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let value = if *target == Null {
                let declaring = vm.obj(o)?.get("#declaringClass").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
                vm.field(h, &Method::new(&declaring, &name, &desc))?
            } else {
                vm.obj(*target)?.get(&name).unwrap_or_else(|| Value::default_for(&desc).unwrap_or(Null))
            };
            box_field_value(vm, &desc, value)?
        }
        ("java/lang/reflect/Field", "set", _, [target, value]) => {
            let name = vm.obj(o)?.get("#name").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let desc = vm.obj(o)?.get("#descriptor").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let value = unbox_field_value(vm, &desc, *value)?;
            if *target != Null {
                vm.set(*target, &name, value)?;
            }
            Void
        }
        ("java/lang/reflect/Field", "getBoolean" | "getInt" | "getLong" | "getFloat" | "getDouble", _, [target]) => {
            let name = vm.obj(o)?.get("#name").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let value = if *target == Null {
                let declaring = vm.obj(o)?.get("#declaringClass").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
                let desc = vm.obj(o)?.get("#descriptor").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
                vm.field(h, &Method::new(&declaring, &name, &desc))?
            } else {
                vm.obj(*target)?.get(&name).unwrap_or(Null)
            };
            match n {
                "getBoolean" => I(value.boolean().unwrap_or(false) as i32),
                "getInt" => I(value.int().unwrap_or(0)),
                "getLong" => J(value.long().unwrap_or(0)),
                "getFloat" => F(value.float().unwrap_or(0.0)),
                _ => D(value.double().unwrap_or(0.0)),
            }
        }
        ("java/lang/reflect/Field", "toString", _, []) => {
            let name = vm.obj(o)?.get("#name").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            vm.string(&name)?
        }
        ("java/lang/reflect/Modifier", "isStatic" | "isTransient" | "isFinal" | "isPublic" | "isPrivate" | "isProtected" | "isAbstract" | "isSynchronized" | "isVolatile" | "isNative" | "isStrict" | "isInterface", _, [I(modifiers)]) => {
            let bit = match n {
                "isPublic" => 0x1,
                "isPrivate" => 0x2,
                "isProtected" => 0x4,
                "isStatic" => 0x8,
                "isFinal" => 0x10,
                "isSynchronized" => 0x20,
                "isVolatile" => 0x40,
                "isTransient" => 0x80,
                "isNative" => 0x100,
                "isInterface" => 0x200,
                "isAbstract" => 0x400,
                "isStrict" => 0x800,
                _ => 0,
            };
            I(((*modifiers & bit) != 0) as i32)
        }
        ("java/lang/Class", "getResourceAsStream", _, [_]) => vm.alloc("java/io/InputStream")?,
        ("java/lang/Class", "getResource", _, [_]) => Null,
        ("java/io/InputStream", "close", _, []) => Void,
        ("java/io/InputStream", "readAllBytes", _, []) => vm.sequence("[B", &[])?,
        ("java/io/InputStream", "read", _, _) => I(-1),
        ("java/io/InputStreamReader", "<init>", _, _) => Void,
        ("java/io/InputStreamReader", "close", _, []) => Void,
        ("java/io/BufferedReader", "<init>", _, _) => Void,
        ("java/util/Objects", "requireNonNullElse", _, [v, default]) => if *v == Null { *default } else { *v },
        ("java/util/Objects", "hash", _, _) => I(0),
        ("java/util/Objects", "toString", _, [v]) => {
            let text = vm.display(*v)?;
            vm.string(&text)?
        }
        ("java/util/concurrent/atomic/AtomicLong", "<init>", _, []) => Void,
        ("java/util/concurrent/atomic/AtomicLong", "<init>" | "set" | "lazySet", _, [J(v)]) => {
            vm.set(o, "#atomic", J(*v))?;
            Void
        }
        ("java/util/concurrent/atomic/AtomicLong", "get", _, []) => {
            vm.obj(o)?.get("#atomic").unwrap_or(J(0))
        }
        ("java/util/concurrent/atomic/AtomicLong", "incrementAndGet" | "getAndIncrement" | "decrementAndGet" | "getAndDecrement", _, []) => {
            let old = vm.obj(o)?.get("#atomic").unwrap_or(J(0)).long()?;
            let new = old.wrapping_add(if n.to_ascii_lowercase().contains("increment") { 1 } else { -1 });
            vm.set(o, "#atomic", J(new))?;
            J(if n.starts_with("get") { old } else { new })
        }
        ("java/util/concurrent/atomic/AtomicLong", "addAndGet" | "getAndAdd", _, [J(delta)]) => {
            let old = vm.obj(o)?.get("#atomic").unwrap_or(J(0)).long()?;
            let new = old.wrapping_add(*delta);
            vm.set(o, "#atomic", J(new))?;
            J(if n.starts_with("get") { old } else { new })
        }
        ("java/util/concurrent/atomic/AtomicLong", "compareAndSet", _, [J(expected), J(update)]) => {
            let old = vm.obj(o)?.get("#atomic").unwrap_or(J(0)).long()?;
            if old == *expected {
                vm.set(o, "#atomic", J(*update))?;
                I(1)
            } else {
                I(0)
            }
        }
        ("java/lang/Object" | "java/lang/Record", "<init>", "()V", []) => Void,
        ("java/lang/Object", "getClass", "()Ljava/lang/Class;", []) => {
            vm.intern("java/lang/Class", &vm.kind(o)?.to_owned())?
        }
        ("java/lang/Object" | "java/lang/String", "equals", "(Ljava/lang/Object;)Z", [x]) => {
            I(eq(vm, o, *x) as i32)
        }
        ("java/lang/Object" | "java/lang/String", "toString", "()Ljava/lang/String;", []) => {
            vm.string(&vm.display(o)?)?
        }
        ("java/lang/Enum", "<init>", "(Ljava/lang/String;I)V", [name, ordinal]) => {
            vm.set(o, "#name", *name)?;
            vm.set(o, "#ordinal", *ordinal)?;
            Void
        }
        ("java/lang/Enum", "ordinal", "()I", []) => {
            vm.obj(o)?.get("#ordinal").unwrap_or(I(0))
        }
        ("java/lang/Enum", "name" | "toString", "()Ljava/lang/String;", []) => {
            if let Some(name) = vm.obj(o)?.get("#name") {
                name
            } else {
                let text = vm.obj(o)?.text.clone();
                vm.string(&text)?
            }
        }
        ("java/util/Objects", "requireNonNull", _, [x, ..]) => {
            if *x != Null {
                *x
            } else {
                return Err(vm.exception("java/lang/NullPointerException"));
            }
        }
        ("java/util/Objects", "equals", _, [x, y]) => I(eq(vm, *x, *y) as i32),
        ("java/lang/String", "equalsIgnoreCase", _, [x]) => {
            I(vm.text(o)?.eq_ignore_ascii_case(vm.text(*x)?) as i32)
        }
        ("java/lang/String", "contains", _, [x]) => {
            I(vm.text(o)?.contains(vm.text(*x)?) as i32)
        }
        ("java/lang/String", "indexOf", _, [x]) => {
            let hay = vm.text(o)?.to_owned();
            let needle = vm.text(*x)?.to_owned();
            I(hay.find(&needle).map(|i| i as i32).unwrap_or(-1))
        }
        ("java/lang/String", "indexOf", _, [x, I(from)]) => {
            let hay = vm.text(o)?.to_owned();
            let needle = vm.text(*x)?.to_owned();
            let start = (*from).max(0) as usize;
            I(hay.get(start..).and_then(|s| s.find(&needle)).map(|i| (i + start) as i32).unwrap_or(-1))
        }
        ("java/lang/String", "lastIndexOf", _, [x]) => {
            let hay = vm.text(o)?.to_owned();
            let needle = vm.text(*x)?.to_owned();
            I(hay.rfind(&needle).map(|i| i as i32).unwrap_or(-1))
        }
        ("java/lang/String", "substring", _, [I(start)]) => {
            let text = vm.text(o)?.to_owned();
            let start = (*start).max(0) as usize;
            let sub = text.get(start..).ok_or_else(|| vm.exception("java/lang/StringIndexOutOfBoundsException"))?.to_owned();
            vm.string(&sub)?
        }
        ("java/lang/String", "substring", _, [I(start), I(end)]) => {
            let text = vm.text(o)?.to_owned();
            let start = (*start).max(0) as usize;
            let end = (*end).max(0) as usize;
            let sub = text.get(start..end).ok_or_else(|| vm.exception("java/lang/StringIndexOutOfBoundsException"))?.to_owned();
            vm.string(&sub)?
        }
        ("java/lang/String", "charAt", _, [I(i)]) => {
            let text = vm.text(o)?.to_owned();
            let c = text.chars().nth((*i).max(0) as usize).ok_or_else(|| vm.exception("java/lang/StringIndexOutOfBoundsException"))?;
            I(c as i32)
        }
        ("java/lang/String", "repeat", _, [I(n)]) => {
            let text = vm.text(o)?.to_owned();
            let n = (*n).max(0) as usize;
            if text.len().saturating_mul(n) > 65536 {
                return Err("string limit".into());
            }
            vm.string(&text.repeat(n))?
        }
        ("java/lang/String", "stripLeading", _, []) => {
            let text = vm.text(o)?.trim_start().to_owned();
            vm.string(&text)?
        }
        ("java/lang/String", "stripTrailing", _, []) => {
            let text = vm.text(o)?.trim_end().to_owned();
            vm.string(&text)?
        }
        ("java/lang/String", "compareTo", _, [x]) => {
            let a = vm.text(o)?.to_owned();
            let b = vm.text(*x)?.to_owned();
            I(a.cmp(&b) as i32)
        }
        ("java/lang/String", "compareToIgnoreCase", _, [x]) => {
            let a = vm.text(o)?.to_lowercase();
            let b = vm.text(*x)?.to_lowercase();
            I(a.cmp(&b) as i32)
        }
        ("java/lang/String", "toCharArray", _, []) => {
            let chars = vm.text(o)?.chars().map(|c| I(c as i32)).collect::<Vec<_>>();
            vm.sequence("[C", &chars)?
        }
        ("java/lang/String", "getBytes", _, _) => {
            let bytes = vm.text(o)?.bytes().map(|b| I(b as i32)).collect::<Vec<_>>();
            vm.sequence("[B", &bytes)?
        }
        ("java/lang/String", "intern", _, []) => o,
        ("java/lang/String", "isEmpty", "()Z", []) => I(vm.text(o)?.is_empty() as i32),
        ("java/lang/String", "length", "()I", []) => I(vm.text(o)?.encode_utf16().count() as i32),
        ("java/lang/String", "concat", _, [x]) => {
            vm.string(&format!("{}{}", vm.text(o)?, vm.text(*x)?))?
        }
        ("java/lang/String", "startsWith", _, [x]) => {
            I(vm.text(o)?.starts_with(vm.text(*x)?) as i32)
        }
        ("java/lang/String", "endsWith", _, [x]) => I(vm.text(o)?.ends_with(vm.text(*x)?) as i32),
        ("java/lang/String", "toUpperCase", _, [] | [_]) => {
            let text = vm.text(o)?.to_uppercase();
            vm.string(&text)?
        }
        ("java/lang/String", "toLowerCase", _, [] | [_]) => {
            vm.string(&vm.text(o)?.to_lowercase())?
        }
        ("java/lang/StringBuilder", "<init>", "()V", []) => Void,
        ("java/lang/StringBuilder", "append", _, [x]) => {
            let s = append_value_text(vm, *x, d)?;
            vm.reserve(s.len())?;
            vm.obj_mut(o)?.text.push_str(&s);
            o
        }
        ("java/lang/StringBuilder", "toString", _, []) => vm.string(&vm.text(o)?.to_owned())?,
        ("java/lang/Math", "abs", _, [I(i)]) => I(i.wrapping_abs()),
        ("java/lang/Math", "abs", _, [J(i)]) => J(i.wrapping_abs()),
        ("java/lang/Math", "abs", _, [F(v)]) => F(v.abs()),
        ("java/lang/Math", "abs", _, [D(v)]) => D(v.abs()),
        ("java/lang/Math", "min", _, [I(x), I(y)]) => I(*x.min(y)),
        ("java/lang/Math", "min", _, [J(x), J(y)]) => J(*x.min(y)),
        ("java/lang/Math", "min", _, [F(x), F(y)]) => F(x.min(*y)),
        ("java/lang/Math", "min", _, [D(x), D(y)]) => D(x.min(*y)),
        ("java/lang/Math", "max", _, [I(x), I(y)]) => I(*x.max(y)),
        ("java/lang/Math", "max", _, [J(x), J(y)]) => J(*x.max(y)),
        ("java/lang/Math", "max", _, [F(x), F(y)]) => F(x.max(*y)),
        ("java/lang/Math", "max", _, [D(x), D(y)]) => D(x.max(*y)),
        ("java/lang/Math", "ceil", _, [D(v)]) => D(v.ceil()),
        ("java/lang/Math", "floor", _, [D(v)]) => D(v.floor()),
        ("java/lang/Math", "round", _, [F(v)]) => I((v + 0.5).floor() as i32),
        ("java/lang/Math", "round", _, [D(v)]) => J((v + 0.5).floor() as i64),
        ("java/lang/Math", "sqrt", _, [D(v)]) => D(v.sqrt()),
        ("java/lang/Math", "pow", _, [D(a), D(b)]) => D(a.powf(*b)),
        ("java/lang/Math", "sin", _, [D(v)]) => D(v.sin()),
        ("java/lang/Math", "cos", _, [D(v)]) => D(v.cos()),
        ("java/lang/Math", "tan", _, [D(v)]) => D(v.tan()),
        ("java/lang/Math", "asin", _, [D(v)]) => D(v.asin()),
        ("java/lang/Math", "acos", _, [D(v)]) => D(v.acos()),
        ("java/lang/Math", "atan", _, [D(v)]) => D(v.atan()),
        ("java/lang/Math", "atan2", _, [D(y), D(x)]) => D(y.atan2(*x)),
        ("java/lang/Math", "exp", _, [D(v)]) => D(v.exp()),
        ("java/lang/Math", "log", _, [D(v)]) => D(v.ln()),
        ("java/lang/Math", "log10", _, [D(v)]) => D(v.log10()),
        ("java/lang/Math", "toRadians", _, [D(v)]) => D(v.to_radians()),
        ("java/lang/Math", "toDegrees", _, [D(v)]) => D(v.to_degrees()),
        ("java/lang/Math", "floorMod", _, [I(x), I(y)]) => I(x.rem_euclid(*y)),
        ("java/lang/Math", "floorMod", _, [J(x), J(y)]) => J(x.rem_euclid(*y)),
        ("java/lang/Math", "clamp", _, [I(v), I(lo), I(hi)]) => I((*v).clamp(*lo, *hi)),
        ("java/lang/Math", "clamp", _, [J(v), J(lo), J(hi)]) => J((*v).clamp(*lo, *hi)),
        ("java/lang/Math", "clamp", _, [F(v), F(lo), F(hi)]) => F(v.clamp(*lo, *hi)),
        ("java/lang/Math", "clamp", _, [D(v), D(lo), D(hi)]) => D(v.clamp(*lo, *hi)),
        ("java/lang/Math", "PI", _, []) => D(std::f64::consts::PI),
        ("java/lang/Math", "E", _, []) => D(std::f64::consts::E),
        ("java/lang/Integer", "MAX_VALUE", _, []) => I(i32::MAX),
        ("java/lang/Integer", "MIN_VALUE", _, []) => I(i32::MIN),
        ("java/lang/Long", "MAX_VALUE", _, []) => J(i64::MAX),
        ("java/lang/Long", "MIN_VALUE", _, []) => J(i64::MIN),
        ("java/lang/Double", "MAX_VALUE", _, []) => D(f64::MAX),
        ("java/lang/Double", "MIN_VALUE", _, []) => D(f64::MIN_POSITIVE),
        ("java/lang/Double", "POSITIVE_INFINITY", _, []) => D(f64::INFINITY),
        ("java/lang/Double", "NEGATIVE_INFINITY", _, []) => D(f64::NEG_INFINITY),
        ("java/lang/Double", "NaN", _, []) => D(f64::NAN),
        ("java/lang/Float", "MAX_VALUE", _, []) => F(f32::MAX),
        ("java/lang/Float", "MIN_VALUE", _, []) => F(f32::MIN_POSITIVE),
        ("java/lang/Float", "POSITIVE_INFINITY", _, []) => F(f32::INFINITY),
        ("java/lang/Float", "NEGATIVE_INFINITY", _, []) => F(f32::NEG_INFINITY),
        ("java/lang/Float", "NaN", _, []) => F(f32::NAN),
        ("java/lang/Integer", "compare", _, [I(a), I(b)]) => I(a.cmp(b) as i32),
        ("java/lang/Long", "compare", _, [J(a), J(b)]) => I(a.cmp(b) as i32),
        ("java/lang/Double", "compare", _, [D(a), D(b)]) => I(a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal) as i32),
        ("java/lang/Float", "compare", _, [F(a), F(b)]) => I(a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal) as i32),
        ("java/lang/Integer", "toString", _, [I(v)]) => vm.string(&v.to_string())?,
        ("java/lang/Long", "toString", _, [J(v)]) => vm.string(&v.to_string())?,
        ("java/lang/Double", "toString", _, [D(v)]) => vm.string(&super::java_double_string(*v))?,
        ("java/lang/Float", "toString", _, [F(v)]) => vm.string(&super::java_float_string(*v))?,
        ("java/lang/Boolean", "toString", _, [I(v)]) => vm.string(if *v != 0 { "true" } else { "false" })?,
        ("java/lang/Long", "parseLong", _, [v]) => J(vm.text(*v)?.parse().map_err(|_| vm.exception("java/lang/NumberFormatException"))?),
        ("java/lang/Double", "parseDouble", _, [v]) => D(vm.text(*v)?.parse().map_err(|_| vm.exception("java/lang/NumberFormatException"))?),
        ("java/lang/Float", "parseFloat", _, [v]) => F(vm.text(*v)?.parse().map_err(|_| vm.exception("java/lang/NumberFormatException"))?),
        ("java/lang/Boolean", "parseBoolean", _, [v]) => I(vm.text(*v)?.eq_ignore_ascii_case("true") as i32),
        ("java/lang/Float", "isFinite" | "isNaN" | "isInfinite", _, [F(v)]) => {
            let result = match n {
                "isFinite" => v.is_finite(),
                "isNaN" => v.is_nan(),
                _ => v.is_infinite(),
            };
            I(result as i32)
        }
        ("java/lang/Double", "isFinite" | "isNaN" | "isInfinite", _, [D(v)]) => {
            let result = match n {
                "isFinite" => v.is_finite(),
                "isNaN" => v.is_nan(),
                _ => v.is_infinite(),
            };
            I(result as i32)
        }
        ("java/lang/String", "isBlank", _, []) => {
            I(vm.text(o)?.chars().all(char::is_whitespace) as i32)
        }
        (
            "java/lang/Integer"
            | "java/lang/Long"
            | "java/lang/Float"
            | "java/lang/Double"
            | "java/lang/Short"
            | "java/lang/Byte"
            | "java/lang/Character"
            | "java/lang/Boolean",
            "valueOf",
            _,
            [v],
        ) if !matches!(v, Null | Ref(_)) => box_primitive(vm, c, *v)?,
        ("java/lang/Integer", "intValue", "()I", [])
        | ("java/lang/Boolean", "booleanValue", "()Z", [])
        | ("java/lang/Float", "floatValue", "()F", [])
        | ("java/lang/Long", "longValue", "()J", [])
        | ("java/lang/Double", "doubleValue", "()D", [])
        | ("java/lang/Short", "shortValue", "()S", [])
        | ("java/lang/Byte", "byteValue", "()B", [])
        | ("java/lang/Character", "charValue", "()C", []) => {
            vm.obj(o)?.get("#value").ok_or("not boxed")?
        }
        (
            "java/lang/IllegalArgumentException"
            | "java/lang/IllegalStateException"
            | "java/lang/Exception"
            | "java/lang/RuntimeException",
            "<init>",
            _,
            [],
        ) => Void,
        (
            "java/lang/IllegalArgumentException"
            | "java/lang/IllegalStateException"
            | "java/lang/Exception"
            | "java/lang/RuntimeException",
            "<init>",
            _,
            [msg],
        ) => {
            vm.set(o, "#message", *msg)?;
            Void
        }
        (class, "clone", _, []) if class.starts_with('[') => {
            vm.sequence(class, &vm.obj(o)?.elements.clone())?
        }
        ("java/util/stream/Stream", "of", _, [v]) if vm.kind(*v)?.starts_with('[') => {
            vm.sequence(c, &vm.obj(*v)?.elements.clone())?
        }
        ("java/util/stream/Stream", "of", _, [v]) => vm.sequence(c, &[*v])?,
        ("java/util/stream/Stream", "empty", _, []) => vm.alloc(c)?,
        ("java/util/stream/Stream", "close", _, []) => Void,
        ("java/util/stream/Stream", "onClose", _, [_]) => o,
        ("java/util/stream/Stream", "iterator", _, []) => {
            let list = vm.sequence("java/util/ArrayList", &vm.obj(o)?.elements.clone())?;
            let iterator = vm.alloc("java/util/Iterator")?;
            vm.set(iterator, "#list", list)?;
            vm.set(iterator, "#index", I(0))?;
            iterator
        }
        ("java/util/stream/Stream", "skip", _, [J(count)]) => {
            let values: Vec<Value> = vm
                .obj(o)?
                .elements
                .iter()
                .skip((*count).max(0) as usize)
                .copied()
                .collect();
            vm.sequence(c, &values)?
        }
        ("java/util/stream/Stream", "limit", _, [J(count)]) => {
            let values: Vec<Value> = vm
                .obj(o)?
                .elements
                .iter()
                .take((*count).max(0) as usize)
                .copied()
                .collect();
            vm.sequence(c, &values)?
        }
        ("java/util/stream/Stream", "distinct", _, []) => {
            let mut values = Vec::new();
            for x in vm.obj(o)?.elements.clone() {
                if !values.iter().any(|y| eq(vm, *y, x)) {
                    values.push(x);
                }
            }
            vm.sequence(c, &values)?
        }
        ("java/util/stream/Stream", "peek", _, [cb]) => {
            for x in vm.obj(o)?.elements.clone() {
                vm.apply(h, *cb, &[x])?;
            }
            o
        }
        ("java/util/stream/Stream", "toArray", _, []) => {
            let values = vm.obj(o)?.elements.clone();
            vm.sequence("[Ljava/lang/Object;", &values)?
        }
        (
            "java/util/stream/Stream",
            "filter" | "map" | "forEach" | "anyMatch" | "allMatch" | "noneMatch",
            _,
            [cb],
        ) => {
            let mut values = Vec::new();
            let mut yes = n != "anyMatch";
            for x in vm.obj(o)?.elements.clone() {
                let r = vm.apply(h, *cb, &[x])?;
                match n {
                    "filter" => {
                        if r.boolean()? {
                            values.push(x)
                        }
                    }
                    "map" => values.push(r),
                    "forEach" => (),
                    _ => {
                        if r.boolean()? == (n != "allMatch") {
                            yes = n == "anyMatch";
                            break;
                        }
                    }
                }
            }
            match n {
                "filter" | "map" => vm.sequence(c, &values)?,
                "forEach" => Void,
                _ => I(yes as i32),
            }
        }
        ("java/util/stream/Stream", "findFirst" | "findAny", _, []) => {
            let optional = vm.alloc("java/util/Optional")?;
            if let Some(&x) = vm.obj(o)?.elements.first() {
                vm.set(optional, "#some", x)?;
            }
            optional
        }
        ("java/util/stream/Stream", "collect", _, [collector]) => {
            let kind = vm.text(*collector).unwrap_or("toList").to_owned();
            let values = vm.obj(o)?.elements.clone();
            if kind == "joining" {
                let delim = vm.obj(*collector)?.get("#delimiter").map(|v| vm.display(v).unwrap_or_default()).unwrap_or_default();
                let parts = values.into_iter().map(|v| vm.display(v).unwrap_or_default()).collect::<Vec<_>>();
                vm.string(&parts.join(&delim))?
            } else if kind == "toSet" {
                vm.sequence("java/util/Set", &values)?
            } else {
                vm.sequence("java/util/List", &values)?
            }
        }
        ("java/util/stream/Stream", "sorted", _, _) => {
            let mut values = vm.obj(o)?.elements.clone();
            let mut keyed = Vec::new();
            for v in values.drain(..) {
                let key = if vm.kind(v).ok() == Some("java/util/Map$Entry") {
                    vm.obj(v)?.elements.first().copied().unwrap_or(Null)
                } else {
                    v
                };
                let text = vm.display(key).unwrap_or_default();
                keyed.push((text, v));
            }
            keyed.sort_by(|a, b| a.0.cmp(&b.0));
            let sorted = keyed.into_iter().map(|(_, v)| v).collect::<Vec<_>>();
            vm.sequence("java/util/stream/Stream", &sorted)?
        }
        ("java/util/stream/Stream", "toList", _, []) => {
            vm.sequence("java/util/List", &vm.obj(o)?.elements.clone())?
        }
        ("java/util/stream/Stream", "count", _, []) => J(vm.obj(o)?.elements.len() as i64),
        ("java/util/stream/Stream", "reduce", _, [op]) => {
            let out = vm.alloc("java/util/Optional")?;
            let mut it = vm.obj(o)?.elements.clone().into_iter();
            if let Some(mut v) = it.next() {
                for x in it {
                    v = vm.apply(h, *op, &[v, x])?;
                }
                vm.set(out, "#some", v)?;
            }
            out
        }
        ("java/util/Optional", "empty", _, []) => vm.alloc(c)?,
        ("java/util/Optional", "of" | "ofNullable", _, [x]) => {
            if *x == Null && n == "of" {
                return Err(vm.exception("java/lang/NullPointerException"));
            }
            let v = vm.alloc(c)?;
            if *x != Null {
                vm.set(v, "#some", *x)?;
            }
            v
        }
        ("java/util/Optional", "isPresent" | "isEmpty", _, []) => {
            I((vm.obj(o)?.get("#some").is_some() == (n == "isPresent")) as i32)
        }
        ("java/util/Optional", "orElseGet", _, [supplier]) => {
            if let Some(v) = vm.obj(o)?.get("#some") {
                v
            } else {
                vm.apply(h, *supplier, &[])?
            }
        }
        ("java/lang/Boolean", "getBoolean", _, [v]) => {
            let _ = vm.text(*v)?;
            I(0)
        }
        ("java/lang/reflect/Array", "newInstance", _, [class, I(len)]) => {
            if *len < 0 || *len > 65536 {
                return Err(vm.exception("java/lang/NegativeArraySizeException"));
            }
            let name = vm.text(*class)?.to_owned();
            let desc = match name.as_str() {
                "int" | "java.lang.Integer" => "[I".to_owned(),
                "long" | "java.lang.Long" => "[J".to_owned(),
                "float" | "java.lang.Float" => "[F".to_owned(),
                "double" | "java.lang.Double" => "[D".to_owned(),
                "boolean" | "java.lang.Boolean" => "[Z".to_owned(),
                "byte" | "java.lang.Byte" => "[B".to_owned(),
                "short" | "java.lang.Short" => "[S".to_owned(),
                "char" | "java.lang.Character" => "[C".to_owned(),
                _ => format!("[L{};", name.replace('.', "/")),
            };
            let default = Value::default_for(desc.strip_prefix('[').unwrap_or("Ljava/lang/Object;"))?;
            vm.sequence(&desc, &vec![default; *len as usize])?
        }
        ("java/util/Optional", "get" | "orElseThrow", _, []) => match vm.obj(o)?.get("#some") {
            Some(value) => value,
            None => return Err(vm.exception("java/util/NoSuchElementException")),
        },
        ("java/util/Optional", "orElse", _, [x]) => vm.obj(o)?.get("#some").unwrap_or(*x),
        ("java/util/Optional", "ifPresent", _, [fun]) => {
            if let Some(x) = vm.obj(o)?.get("#some") {
                vm.apply(h, *fun, &[x])?;
            }
            Void
        }
        ("java/util/Optional", "filter", _, [p]) => {
            if let Some(v) = vm.obj(o)?.get("#some")
                && !vm.apply(h, *p, &[v])?.boolean()?
            {
                vm.alloc(c)?
            } else {
                o
            }
        }
        ("java/util/Optional", "map" | "flatMap", _, [fun]) => {
            let Some(x) = vm.obj(o)?.get("#some") else {
                return Ok(Some(o));
            };
            let y = vm.apply(h, *fun, &[x])?;
            if n == "flatMap" {
                y
            } else {
                let v = vm.alloc(c)?;
                if y != Null {
                    vm.set(v, "#some", y)?;
                }
                v
            }
        }
        ("java/util/Collections", "emptyList", _, []) => vm.alloc("java/util/List")?,
        ("java/util/Collections", "emptySet", _, []) => vm.alloc("java/util/Set")?,
        ("java/util/Map", "of", _, _) if a.len() % 2 == 0 => vm.sequence(c, a)?,
        ("java/util/stream/Collectors", "joining", _, _) => {
            let c = vm.intern("java/util/stream/Collector", "joining")?;
            if let Some(delim) = a.first() {
                vm.set(c, "#delimiter", *delim)?;
            }
            c
        }
        ("java/util/stream/Collectors", "toList" | "toUnmodifiableList", _, []) => {
            vm.intern("java/util/stream/Collector", "toList")?
        }
        ("java/util/stream/Collectors", "toSet" | "toUnmodifiableSet", _, []) => {
            vm.intern("java/util/stream/Collector", "toSet")?
        }
        ("java/util/Arrays", "copyOf", _, [array, I(len)]) => {
            let mut values = vm.obj(*array)?.elements.clone();
            let len = (*len).max(0) as usize;
            values.resize(len, Null);
            vm.sequence(&vm.kind(*array)?.to_owned(), &values)?
        }
        ("java/util/Arrays", "copyOfRange", _, [array, I(from), I(to)]) => {
            let values = vm.obj(*array)?.elements.clone();
            let from = (*from).max(0) as usize;
            let to = (*to).max(0) as usize;
            let slice = values.get(from..to).unwrap_or(&[]).to_vec();
            vm.sequence(&vm.kind(*array)?.to_owned(), &slice)?
        }
        ("java/util/Arrays", "asList", _, [v]) => {
            if vm.kind(*v).map(|k| k.starts_with('[')).unwrap_or(false) {
                vm.sequence("java/util/List", &vm.obj(*v)?.elements.clone())?
            } else {
                vm.sequence("java/util/List", a)?
            }
        }
        ("java/util/Arrays", "asList", _, _) => vm.sequence("java/util/List", a)?,
        ("java/util/Arrays", "stream", _, [array]) => {
            vm.sequence("java/util/stream/Stream", &vm.obj(*array)?.elements.clone())?
        }
        ("java/util/Arrays", "sort", _, [array]) => {
            let mut values = vm.obj(*array)?.elements.clone();
            values.sort_by_key(|v| vm.display(*v).unwrap_or_default());
            vm.obj_mut(*array)?.elements = values;
            Void
        }
        ("java/util/Arrays", "fill", _, [array, value]) => {
            for slot in vm.obj_mut(*array)?.elements.iter_mut() {
                *slot = *value;
            }
            Void
        }
        ("java/util/Arrays", "toString", _, [array]) => {
            let values = vm.obj(*array)?.elements.clone();
            let parts = values.into_iter().map(|v| vm.display(v).unwrap_or_default()).collect::<Vec<_>>();
            vm.string(&format!("[{}]", parts.join(", ")))?
        }
        ("java/util/Arrays", "equals", _, [a, b]) => {
            let left = vm.obj(*a)?.elements.clone();
            let right = vm.obj(*b)?.elements.clone();
            I((left == right) as i32)
        }
        ("java/util/Map$Entry", "comparingByKey" | "comparingByValue", _, _) => {
            vm.intern("java/util/Comparator", "natural")?
        }
        ("java/util/Comparator", "comparing" | "comparingInt" | "comparingLong" | "comparingDouble" | "naturalOrder" | "reverseOrder", _, _) => {
            vm.intern("java/util/Comparator", "natural")?
        }
        ("java/util/Comparator", "reversed" | "thenComparing" | "thenComparingInt" | "thenComparingLong" | "thenComparingDouble", _, _) => o,
        ("java/util/Map$Entry", "getKey", _, []) => vm.obj(o)?.elements.first().copied().unwrap_or(Null),
        ("java/util/Map$Entry", "getValue", _, []) => vm.obj(o)?.elements.get(1).copied().unwrap_or(Null),
        ("java/util/Map$Entry", "setValue", _, [v]) => {
            let old = vm.obj(o)?.elements.get(1).copied().unwrap_or(Null);
            if let Some(slot) = vm.obj_mut(o)?.elements.get_mut(1) {
                *slot = *v;
            }
            old
        }
        ("java/util/Collections", "emptyMap", _, []) => vm.alloc("java/util/Map")?,
        ("java/util/Collections", "newSetFromMap", _, [_]) => {
            vm.sequence("java/util/Set", &[])?
        }
        ("java/util/Collections", "reverse", _, [list]) => {
            vm.obj_mut(*list)?.elements.reverse();
            Void
        }
        ("java/util/Collections", "swap", _, [list, I(a), I(b)]) => {
            let len = vm.obj(*list)?.elements.len();
            if *a < 0 || *b < 0 || *a as usize >= len || *b as usize >= len {
                return Err(vm.exception("java/lang/IndexOutOfBoundsException"));
            }
            vm.obj_mut(*list)?.elements.swap(*a as usize, *b as usize);
            Void
        }
        ("java/util/Collections", "fill", _, [list, value]) => {
            for slot in vm.obj_mut(*list)?.elements.iter_mut() {
                *slot = *value;
            }
            Void
        }
        ("java/util/Collections", "synchronizedMap" | "synchronizedSet" | "synchronizedList" | "unmodifiableMap" | "unmodifiableSet" | "unmodifiableList", _, [v]) => *v,
        ("java/util/concurrent/ConcurrentHashMap", "newKeySet", _, []) => {
            vm.alloc("java/util/concurrent/ConcurrentHashMap$KeySetView")?
        }
        ("java/util/concurrent/Executors", "newSingleThreadExecutor" | "newFixedThreadPool" | "newCachedThreadPool", _, _) => {
            vm.alloc("java/util/concurrent/ExecutorService")?
        }
        ("java/util/concurrent/ExecutorService", "shutdown" | "shutdownNow" | "execute", _, _) => Void,
        ("java/util/concurrent/ExecutorService", "isShutdown" | "isTerminated", _, []) => I(1),
        ("java/util/concurrent/ExecutorService", "awaitTermination", _, _) => I(1),
        ("java/util/concurrent/ExecutorService", "submit", _, _) => {
            vm.alloc("java/util/concurrent/CompletableFuture")?
        }
        ("it/unimi/dsi/fastutil/ints/IntArrayList", "<init>", _, _) => Void,
        ("it/unimi/dsi/fastutil/ints/IntArrayList", "add", _, _) => I(1),
        ("it/unimi/dsi/fastutil/ints/IntArrayList", "getInt" | "get", _, _) => I(0),
        ("it/unimi/dsi/fastutil/ints/IntArrayList", "size", _, []) => I(0),
        ("it/unimi/dsi/fastutil/ints/IntArrayList", "contains", _, _) => I(0),
        ("it/unimi/dsi/fastutil/ints/IntArrayList", "clear", _, []) => Void,
        ("it/unimi/dsi/fastutil/ints/IntArrayList", "toIntArray", _, []) => {
            vm.sequence("[I", &[])?
        }
        ("java/lang/String", "replace", _, [from, to])
            if d.starts_with("(Ljava/lang/CharSequence;") =>
        {
            let s = vm.text(o)?;
            let a = vm.text(*from)?;
            let b = vm.text(*to)?;
            let count = s.matches(a).count();
            if s.len()
                .saturating_add(count.saturating_mul(b.len().saturating_sub(a.len())))
                > 65536
            {
                return Err("string limit".into());
            }
            let out = s.replace(a, b);
            vm.charge((s.len() + out.len()) as u64)?;
            vm.string(&out)?
        }
        ("java/lang/String", "split", _, [delim]) => {
            let d = vm.text(*delim)?;
            if d.len() != 1 || ".^$*+?{}()[]|\\".contains(d) {
                return Err("regex split unsupported".into());
            }
            let s = vm.text(o)?;
            let mut parts = s.split(d).take(1025).map(str::to_owned).collect::<Vec<_>>();
            if parts.len() > 1024 {
                return Err("split limit".into());
            }
            if !s.is_empty() {
                while parts.last().is_some_and(String::is_empty) {
                    parts.pop();
                }
            }
            let vals = parts
                .iter()
                .map(|s| vm.string(s))
                .collect::<Result<Vec<_>>>()?;
            vm.sequence("[Ljava/lang/String;", &vals)?
        }
        ("java/lang/String", "trim" | "strip", _, []) => {
            vm.string(&vm.text(o)?.trim().to_owned())?
        }
        ("java/lang/Integer", "parseInt", _, [v]) => I(vm
            .text(*v)?
            .parse()
            .map_err(|_| vm.exception("java/lang/NumberFormatException"))?),
        ("com/google/common/collect/Multimap", "clear", _, []) => {
            vm.obj_mut(o)?.elements.clear();
            Void
        }
        ("com/google/common/collect/Multimap", "put", _, [k, v]) => {
            let entry = vm.sequence("java/util/Map$Entry", &[*k, *v])?;
            vm.reserve(32)?;
            vm.obj_mut(o)?.elements.push(entry);
            I(1)
        }
        ("com/google/common/collect/Multimap", "entries", _, []) => {
            vm.sequence("java/util/ArrayList", &vm.obj(o)?.elements.clone())?
        }
        ("com/google/common/collect/ImmutableListMultimap", "of", _, []) => vm.alloc(c)?,
        ("com/google/common/collect/ImmutableListMultimap", "copyOf", _, [v]) => {
            vm.sequence(c, &vm.obj(*v)?.elements.clone())?
        }
        ("com/google/common/collect/ArrayListMultimap", "create", _, []) => vm.alloc(c)?,
        ("java/util/List", "sort", _, [comparator]) => {
            let _ = comparator;
            let mut values = vm.obj(o)?.elements.clone();
            values.sort_by_key(|v| vm.display(*v).unwrap_or_default());
            vm.obj_mut(o)?.elements = values;
            Void
        }
        ("java/util/Random", "<init>", _, []) => {
            vm.set(o, "#seed", J(0x5DEECE66D))?;
            Void
        }
        ("java/util/Random", "<init>", _, [J(seed)]) => {
            vm.set(o, "#seed", J(*seed ^ 0x5DEECE66D))?;
            Void
        }
        ("java/util/Random", "nextInt", _, []) => {
            let seed = vm.obj(o)?.get("#seed").unwrap_or(J(0)).long()?;
            let next = seed.wrapping_mul(0x5DEECE66D).wrapping_add(0xB) & ((1i64 << 48) - 1);
            vm.set(o, "#seed", J(next))?;
            I((next >> 16) as i32)
        }
        ("java/util/Random", "nextInt", _, [I(bound)]) => {
            if *bound <= 0 {
                return Err(vm.exception("java/lang/IllegalArgumentException"));
            }
            let seed = vm.obj(o)?.get("#seed").unwrap_or(J(0)).long()?;
            let next = seed.wrapping_mul(0x5DEECE66D).wrapping_add(0xB) & ((1i64 << 48) - 1);
            vm.set(o, "#seed", J(next))?;
            I(((next >> 16) as i32).rem_euclid(*bound))
        }
        ("java/util/Random", "nextLong", _, []) => {
            let seed = vm.obj(o)?.get("#seed").unwrap_or(J(0)).long()?;
            let next = seed.wrapping_mul(0x5DEECE66D).wrapping_add(0xB) & ((1i64 << 48) - 1);
            vm.set(o, "#seed", J(next))?;
            J(next)
        }
        ("java/util/Random", "nextDouble" | "nextFloat", _, []) => {
            let seed = vm.obj(o)?.get("#seed").unwrap_or(J(0)).long()?;
            let next = seed.wrapping_mul(0x5DEECE66D).wrapping_add(0xB) & ((1i64 << 48) - 1);
            vm.set(o, "#seed", J(next))?;
            let value = ((next >> 16) as u32 as f64) / ((1u64 << 32) as f64);
            if n == "nextDouble" { D(value) } else { F(value as f32) }
        }
        ("java/util/Random", "nextBoolean", _, []) => {
            let seed = vm.obj(o)?.get("#seed").unwrap_or(J(0)).long()?;
            let next = seed.wrapping_mul(0x5DEECE66D).wrapping_add(0xB) & ((1i64 << 48) - 1);
            vm.set(o, "#seed", J(next))?;
            I(((next >> 16) & 1) as i32)
        }
        ("java/util/List" | "java/util/Set" | "java/util/Map", "copyOf", _, [v]) => {
            vm.sequence(c, &vm.obj(*v)?.elements.clone())?
        }
        ("java/util/List" | "java/util/Set", "of", _, values) => {
            if d.starts_with("([L") && values.len() == 1 {
                vm.sequence(c, &vm.obj(values[0])?.elements.clone())?
            } else {
                vm.sequence(c, values)?
            }
        }
        (
            "com/google/common/collect/ImmutableList" | "com/google/common/collect/ImmutableSet",
            "of",
            _,
            _,
        ) => vm.sequence(c, a)?,
        ("com/google/common/collect/Lists", "newArrayList", _, []) => {
            vm.alloc("java/util/ArrayList")?
        }
        ("com/google/common/collect/Sets", "newHashSet", _, []) => vm.alloc("java/util/HashSet")?,
        ("com/google/common/collect/HashBiMap", "create", _, []) => vm.alloc(c)?,
        ("com/google/common/collect/Maps", "newHashMap", _, []) => vm.alloc("java/util/HashMap")?,
        ("java/util/Iterator", "hasNext", _, []) => {
            let (list, idx) = iterator(vm, o)?;
            I((idx < vm.obj(list)?.elements.len()) as i32)
        }
        ("java/util/Iterator", "next", _, []) => {
            let (list, idx) = iterator(vm, o)?;
            let v = if vm.kind(list)? == "java/util/ServiceLoader" {
                service_instance(vm, h, list, idx)?
            } else {
                *vm.obj(list)?.elements.get(idx).ok_or("iterator end")?
            };
            vm.set(o, "#index", I(idx as i32 + 1))?;
            v
        }
        ("java/util/Date", "<init>", _, []) => {
            vm.set(o, "#millis", J(0))?;
            Void
        }
        ("java/util/Date", "<init>", _, [J(ms)]) => {
            vm.set(o, "#millis", J(*ms))?;
            Void
        }
        ("java/util/Date", "getTime", _, []) => {
            J(vm.obj(o)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0)))
        }
        ("java/util/Date", "setTime", _, [J(ms)]) => {
            vm.set(o, "#millis", J(*ms))?;
            Void
        }
        ("java/util/Date", "toString", _, []) => {
            let millis = vm.obj(o)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
            vm.string(&format_iso_millis(millis))?
        }
        ("java/util/Date", "equals", _, [other]) => {
            let left = vm.obj(o)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
            let right = if *other == Null { i64::MIN } else { vm.obj(*other)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0)) };
            I((*other != Null && left == right) as i32)
        }
        ("java/util/Date", "hashCode", _, []) => {
            let millis = vm.obj(o)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
            I((millis ^ (millis >> 32)) as i32)
        }
        ("java/util/Date", "compareTo", _, [other]) => {
            let left = vm.obj(o)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
            let right = vm.obj(*other)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
            I(left.cmp(&right) as i32)
        }
        ("java/util/Calendar", "<init>", _, _) => {
            if vm.obj(o)?.get("#millis").is_none() {
                vm.set(o, "#millis", J(0))?;
            }
            Void
        }
        ("java/util/Calendar", "getInstance", _, []) => {
            let cal = vm.alloc("java/util/Calendar")?;
            vm.set(cal, "#millis", J(0))?;
            let tz = vm.intern("java/util/TimeZone", "UTC")?;
            vm.set(cal, "#timezone", tz)?;
            cal
        }
        ("java/util/Calendar", "getInstance", _, [tz]) => {
            let cal = vm.alloc("java/util/Calendar")?;
            vm.set(cal, "#millis", J(0))?;
            vm.set(cal, "#timezone", *tz)?;
            cal
        }
        ("java/util/Calendar", "getInstance", _, [tz, _]) => {
            let cal = vm.alloc("java/util/Calendar")?;
            vm.set(cal, "#millis", J(0))?;
            vm.set(cal, "#timezone", *tz)?;
            cal
        }
        ("java/util/Calendar", "getTimeZone", _, []) => {
            if let Some(tz) = vm.obj(o)?.get("#timezone") {
                if tz != Null {
                    return Ok(Some(tz));
                }
            }
            vm.intern("java/util/TimeZone", "UTC")?
        }
        ("java/util/Calendar", "setTimeZone", _, [tz]) => {
            vm.set(o, "#timezone", *tz)?;
            Void
        }
        ("java/util/TimeZone", "getTimeZone", _, [id]) => {
            let id = vm.text(*id)?.to_owned();
            let tz = vm.intern("java/util/TimeZone", &id)?;
            let value = vm.string(&id)?;
            vm.set(tz, "#id", value)?;
            tz
        }
        ("java/util/TimeZone", "getDefault", _, []) => vm.intern("java/util/TimeZone", "UTC")?,
        ("java/util/TimeZone", "getID", _, []) => {
            if let Some(id) = vm.obj(o)?.get("#id") {
                if id != Null {
                    return Ok(Some(id));
                }
            }
            vm.string("UTC")?
        }
        ("java/util/TimeZone", "getRawOffset", _, []) => I(0),
        ("java/util/TimeZone", "getOffset", _, _) => I(0),
        ("java/util/TimeZone", "toString", _, []) => {
            let id = vm.obj(o)?.get("#id").unwrap_or(Null);
            if id != Null {
                vm.string(&vm.text(id)?.to_owned())?
            } else {
                vm.string("UTC")?
            }
        }
        ("java/util/Calendar", "getTimeInMillis", _, []) => {
            J(vm.obj(o)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0)))
        }
        ("java/util/Calendar", "setTimeInMillis", _, [J(ms)]) => {
            vm.set(o, "#millis", J(*ms))?;
            Void
        }
        ("java/util/Calendar", "getTime", _, []) => {
            let millis = vm.obj(o)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
            let date = vm.alloc("java/util/Date")?;
            vm.set(date, "#millis", J(millis))?;
            date
        }
        ("java/util/Calendar", "setTime", _, [date]) => {
            let millis = vm.obj(*date)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
            vm.set(o, "#millis", J(millis))?;
            Void
        }
        ("java/util/UUID", "<init>", _, [J(msb), J(lsb)]) => {
            let text = format!("{:016x}-{:04x}-{:04x}-{:04x}-{:012x}", *msb as u64, ((*msb as u64) >> 48) as u16, ((*msb as u64) >> 32) as u16, ((*lsb as u64) >> 48) as u16, (*lsb as u64) & 0xffff_ffff_ffff);
            let value = vm.string(&text)?;
            vm.set(o, "#value", value)?;
            Void
        }
        ("java/util/UUID", "fromString", _, [text]) => {
            let text = vm.text(*text)?.to_owned();
            let uuid = vm.named("java/util/UUID", &text)?;
            let value = vm.string(&text)?;
            vm.set(uuid, "#value", value)?;
            uuid
        }
        ("java/util/UUID", "toString", _, []) => vm.string(&uuid_text(vm, o))?,
        ("java/util/UUID", "getMostSignificantBits", _, []) => {
            let text = uuid_text(vm, o).replace('-', "");
            let bits = u64::from_str_radix(text.get(..16).unwrap_or("0"), 16).unwrap_or(0);
            J(bits as i64)
        }
        ("java/util/UUID", "getLeastSignificantBits", _, []) => {
            let text = uuid_text(vm, o).replace('-', "");
            let bits = u64::from_str_radix(text.get(16..32).unwrap_or("0"), 16).unwrap_or(0);
            J(bits as i64)
        }
        ("java/util/UUID", "equals", _, [other]) => {
            I((*other != Null && uuid_text(vm, o) == uuid_text(vm, *other)) as i32)
        }
        ("java/util/UUID", "hashCode", _, []) => {
            let text = uuid_text(vm, o);
            let mut hash = 0i32;
            for c in text.encode_utf16() {
                hash = hash.wrapping_mul(31).wrapping_add(c as i32);
            }
            I(hash)
        }
        ("java/math/BigDecimal", "<init>", _, [value]) => {
            let text = if vm.kind(*value).ok() == Some("java/lang/String") {
                vm.text(*value)?.to_owned()
            } else {
                vm.display(*value)?
            };
            let value = vm.string(&text)?;
            vm.set(o, "#value", value)?;
            Void
        }
        ("java/math/BigDecimal", "valueOf", _, [J(v)]) => {
            let number = vm.named("java/math/BigDecimal", &v.to_string())?;
            let value = vm.string(&v.to_string())?;
            vm.set(number, "#value", value)?;
            number
        }
        ("java/math/BigDecimal", "valueOf", _, [D(v)]) => {
            let text = v.to_string();
            let number = vm.named("java/math/BigDecimal", &text)?;
            let value = vm.string(&text)?;
            vm.set(number, "#value", value)?;
            number
        }
        ("java/math/BigDecimal", "toString" | "toPlainString", _, []) => vm.string(&big_text(vm, o))?,
        ("java/math/BigDecimal", "intValue" | "intValueExact", _, []) => {
            I(big_text(vm, o).parse::<f64>().unwrap_or(0.0) as i32)
        }
        ("java/math/BigDecimal", "longValue" | "longValueExact", _, []) => {
            J(big_text(vm, o).parse::<f64>().unwrap_or(0.0) as i64)
        }
        ("java/math/BigDecimal", "doubleValue", _, []) => D(big_text(vm, o).parse::<f64>().unwrap_or(0.0)),
        ("java/math/BigDecimal", "floatValue", _, []) => F(big_text(vm, o).parse::<f64>().unwrap_or(0.0) as f32),
        ("java/math/BigDecimal", "compareTo", _, [other]) => {
            let left = big_text(vm, o).parse::<f64>().unwrap_or(0.0);
            let right = big_text(vm, *other).parse::<f64>().unwrap_or(0.0);
            I(if left < right { -1 } else if left > right { 1 } else { 0 })
        }
        ("java/math/BigDecimal", "equals", _, [other]) => {
            I((*other != Null && big_text(vm, o) == big_text(vm, *other)) as i32)
        }
        ("java/math/BigDecimal", "hashCode", _, []) => {
            let mut hash = 0i32;
            for c in big_text(vm, o).encode_utf16() {
                hash = hash.wrapping_mul(31).wrapping_add(c as i32);
            }
            I(hash)
        }
        ("java/math/BigDecimal", "add" | "subtract" | "multiply" | "divide", _, [other]) => {
            let left = big_text(vm, o).parse::<f64>().unwrap_or(0.0);
            let right = big_text(vm, *other).parse::<f64>().unwrap_or(0.0);
            let result = match n {
                "add" => left + right,
                "subtract" => left - right,
                "multiply" => left * right,
                _ => {
                    if right == 0.0 {
                        return Err(vm.exception("java/lang/ArithmeticException"));
                    }
                    left / right
                }
            };
            let text = result.to_string();
            let number = vm.named("java/math/BigDecimal", &text)?;
            let value = vm.string(&text)?;
            vm.set(number, "#value", value)?;
            number
        }
        ("java/math/BigDecimal", "abs" | "negate", _, []) => {
            let value = big_text(vm, o).parse::<f64>().unwrap_or(0.0);
            let result = if n == "abs" { value.abs() } else { -value };
            let text = result.to_string();
            let number = vm.named("java/math/BigDecimal", &text)?;
            let value = vm.string(&text)?;
            vm.set(number, "#value", value)?;
            number
        }
        ("java/math/BigDecimal", "scale", _, []) => {
            let text = big_text(vm, o);
            let scale = text.split_once('.').map(|(_, frac)| frac.len() as i32).unwrap_or(0);
            I(scale)
        }
        ("java/math/BigDecimal", "toBigInteger", _, []) => {
            let text = big_text(vm, o);
            let integer = text.split('.').next().unwrap_or("0").to_owned();
            let number = vm.named("java/math/BigInteger", &integer)?;
            let value = vm.string(&integer)?;
            vm.set(number, "#value", value)?;
            number
        }
        ("java/math/BigInteger", "<init>", _, [value]) => {
            let text = if vm.kind(*value).ok() == Some("java/lang/String") {
                vm.text(*value)?.to_owned()
            } else {
                vm.display(*value)?
            };
            let value = vm.string(&text)?;
            vm.set(o, "#value", value)?;
            Void
        }
        ("java/math/BigInteger", "valueOf", _, [J(v)]) => {
            let text = v.to_string();
            let number = vm.named("java/math/BigInteger", &text)?;
            let value = vm.string(&text)?;
            vm.set(number, "#value", value)?;
            number
        }
        ("java/math/BigInteger", "toString", _, []) => vm.string(&big_text(vm, o))?,
        ("java/math/BigInteger", "intValue" | "intValueExact", _, []) => {
            I(big_text(vm, o).parse::<i128>().unwrap_or(0) as i32)
        }
        ("java/math/BigInteger", "longValue" | "longValueExact", _, []) => {
            J(big_text(vm, o).parse::<i128>().unwrap_or(0) as i64)
        }
        ("java/math/BigInteger", "doubleValue", _, []) => D(big_text(vm, o).parse::<f64>().unwrap_or(0.0)),
        ("java/math/BigInteger", "floatValue", _, []) => F(big_text(vm, o).parse::<f64>().unwrap_or(0.0) as f32),
        ("java/math/BigInteger", "add" | "subtract" | "multiply" | "divide" | "mod", _, [other]) => {
            let left = big_text(vm, o).parse::<i128>().unwrap_or(0);
            let right = big_text(vm, *other).parse::<i128>().unwrap_or(0);
            let result = match n {
                "add" => left + right,
                "subtract" => left - right,
                "multiply" => left * right,
                "divide" => {
                    if right == 0 {
                        return Err(vm.exception("java/lang/ArithmeticException"));
                    }
                    left / right
                }
                _ => {
                    if right == 0 {
                        return Err(vm.exception("java/lang/ArithmeticException"));
                    }
                    left % right
                }
            };
            let text = result.to_string();
            let number = vm.named("java/math/BigInteger", &text)?;
            let value = vm.string(&text)?;
            vm.set(number, "#value", value)?;
            number
        }
        ("java/math/BigInteger", "compareTo", _, [other]) => {
            let left = big_text(vm, o).parse::<i128>().unwrap_or(0);
            let right = big_text(vm, *other).parse::<i128>().unwrap_or(0);
            I(left.cmp(&right) as i32)
        }
        ("java/math/BigInteger", "equals", _, [other]) => {
            I((*other != Null && big_text(vm, o) == big_text(vm, *other)) as i32)
        }
        ("java/math/BigInteger", "hashCode", _, []) => {
            let mut hash = 0i32;
            for c in big_text(vm, o).encode_utf16() {
                hash = hash.wrapping_mul(31).wrapping_add(c as i32);
            }
            I(hash)
        }
        ("java/math/BigInteger", "abs" | "negate", _, []) => {
            let value = big_text(vm, o).parse::<i128>().unwrap_or(0);
            let result = if n == "abs" { value.abs() } else { -value };
            let text = result.to_string();
            let number = vm.named("java/math/BigInteger", &text)?;
            let value = vm.string(&text)?;
            vm.set(number, "#value", value)?;
            number
        }
        ("com/google/gson/internal/LazilyParsedNumber", "<init>", _, [value]) => {
            let text = if vm.kind(*value).ok() == Some("java/lang/String") {
                vm.text(*value)?.to_owned()
            } else {
                vm.display(*value)?
            };
            let value = vm.string(&text)?;
            vm.set(o, "#value", value)?;
            Void
        }
        ("com/google/gson/internal/LazilyParsedNumber", "toString", _, []) => vm.string(&big_text(vm, o))?,
        ("com/google/gson/internal/LazilyParsedNumber", "intValue", _, []) => {
            I(big_text(vm, o).parse::<f64>().unwrap_or(0.0) as i32)
        }
        ("com/google/gson/internal/LazilyParsedNumber", "longValue", _, []) => {
            J(big_text(vm, o).parse::<f64>().unwrap_or(0.0) as i64)
        }
        ("com/google/gson/internal/LazilyParsedNumber", "floatValue", _, []) => {
            F(big_text(vm, o).parse::<f64>().unwrap_or(0.0) as f32)
        }
        ("com/google/gson/internal/LazilyParsedNumber", "doubleValue", _, []) => {
            D(big_text(vm, o).parse::<f64>().unwrap_or(0.0))
        }
        ("com/google/gson/internal/LazilyParsedNumber", "equals", _, [other]) => {
            I((*other != Null && big_text(vm, o) == big_text(vm, *other)) as i32)
        }
        ("com/google/gson/internal/LazilyParsedNumber", "hashCode", _, []) => {
            let mut hash = 0i32;
            for c in big_text(vm, o).encode_utf16() {
                hash = hash.wrapping_mul(31).wrapping_add(c as i32);
            }
            I(hash)
        }
        ("java/util/BitSet", "<init>", _, _) => Void,
        ("java/util/BitSet", "set", _, [I(bit)]) => {
            let mut bits = bitset_bits(vm, o);
            if !bits.contains(bit) {
                bits.push(*bit);
                bits.sort_unstable();
                bitset_store(vm, o, &bits)?;
            }
            Void
        }
        ("java/util/BitSet", "set", _, [I(bit), I(value)]) => {
            let mut bits = bitset_bits(vm, o);
            if *value != 0 {
                if !bits.contains(bit) {
                    bits.push(*bit);
                }
            } else {
                bits.retain(|b| b != bit);
            }
            bits.sort_unstable();
            bitset_store(vm, o, &bits)?;
            Void
        }
        ("java/util/BitSet", "get", _, [I(bit)]) => I(bitset_bits(vm, o).contains(bit) as i32),
        ("java/util/BitSet", "clear", _, [I(bit)]) => {
            let mut bits = bitset_bits(vm, o);
            bits.retain(|b| b != bit);
            bitset_store(vm, o, &bits)?;
            Void
        }
        ("java/util/BitSet", "clear", _, []) => {
            bitset_store(vm, o, &[])?;
            Void
        }
        ("java/util/BitSet", "length", _, []) => {
            let bits = bitset_bits(vm, o);
            I(bits.last().map_or(0, |b| b + 1))
        }
        ("java/util/BitSet", "size", _, []) => {
            let bits = bitset_bits(vm, o);
            let length = bits.last().map_or(0, |b| b + 1);
            I(((length + 63) / 64 * 64).max(64))
        }
        ("java/util/BitSet", "cardinality", _, []) => I(bitset_bits(vm, o).len() as i32),
        ("java/util/BitSet", "nextSetBit", _, [I(from)]) => {
            let bits = bitset_bits(vm, o);
            I(bits.into_iter().find(|b| *b >= *from).unwrap_or(-1))
        }
        ("java/util/BitSet", "toString", _, []) => {
            let bits = bitset_bits(vm, o);
            let text = format!("{{{}}}", bits.iter().map(|b| b.to_string()).collect::<Vec<_>>().join(", "));
            vm.string(&text)?
        }
        ("java/util/BitSet", "toLongArray", _, []) => {
            let bits = bitset_bits(vm, o);
            let words = bits.last().map_or(0, |b| (*b as usize / 64) + 1);
            let mut out = Vec::new();
            for word in 0..words {
                let mut value = 0u64;
                for bit in &bits {
                    if (*bit as usize) / 64 == word {
                        value |= 1u64 << ((*bit as usize) % 64);
                    }
                }
                out.push(J(value as i64));
            }
            vm.sequence("[J", &out)?
        }
        ("java/util/BitSet", "toByteArray", _, []) => {
            let bits = bitset_bits(vm, o);
            let bytes = bits.last().map_or(0, |b| (*b as usize / 8) + 1);
            let mut out = Vec::new();
            for byte in 0..bytes {
                let mut value = 0u8;
                for bit in &bits {
                    if (*bit as usize) / 8 == byte {
                        value |= 1u8 << ((*bit as usize) % 8);
                    }
                }
                out.push(I(value as i32));
            }
            vm.sequence("[B", &out)?
        }
        ("java/util/Locale", "toString", _, []) => vm.string(&vm.text(o)?.to_owned())?,
        ("java/util/Locale", "getLanguage", _, []) => {
            let text = vm.text(o)?.to_owned();
            vm.string(text.split(['_', '-']).next().unwrap_or(""))?
        }
        ("java/util/Locale", "getCountry", _, []) => {
            let text = vm.text(o)?.to_owned();
            vm.string(text.split(['_', '-']).nth(1).unwrap_or(""))?
        }
        ("java/util/Locale", "forLanguageTag", _, [tag]) => {
            let text = vm.text(*tag)?.replace('-', "_");
            vm.intern("java/util/Locale", &text)?
        }
        ("java/util/Locale", "getDefault", _, []) => vm.intern("java/util/Locale", "en_US")?,
        ("java/util/Locale", "equals", _, [other]) => {
            I((*other != Null && vm.kind(*other).ok() == Some("java/util/Locale") && vm.text(o)? == vm.text(*other)?) as i32)
        }
        ("java/util/Locale", "hashCode", _, []) => {
            let mut hash = 0i32;
            for c in vm.text(o)?.encode_utf16() {
                hash = hash.wrapping_mul(31).wrapping_add(c as i32);
            }
            I(hash)
        }
        ("java/util/concurrent/atomic/AtomicLong", "<init>", _, [J(v)]) => {
            vm.set(o, "#atomic", J(*v))?;
            Void
        }
        ("java/util/concurrent/atomic/AtomicLong", "<init>", _, []) => {
            vm.set(o, "#atomic", J(0))?;
            Void
        }
        ("java/util/concurrent/atomic/AtomicLong", "get", _, []) => {
            J(vm.obj(o)?.get("#atomic").map_or(0, |v| v.long().unwrap_or(0)))
        }
        ("java/util/concurrent/atomic/AtomicLong", "set", _, [J(v)]) => {
            vm.set(o, "#atomic", J(*v))?;
            Void
        }
        ("java/util/concurrent/atomic/AtomicLong", "incrementAndGet" | "getAndIncrement" | "decrementAndGet" | "getAndDecrement", _, []) => {
            let old = vm.obj(o)?.get("#atomic").map_or(0, |v| v.long().unwrap_or(0));
            let new = old.wrapping_add(if n.contains("increment") { 1 } else { -1 });
            vm.set(o, "#atomic", J(new))?;
            J(if n.starts_with("get") { old } else { new })
        }
        ("java/util/concurrent/atomic/AtomicLong", "addAndGet" | "getAndAdd", _, [J(delta)]) => {
            let old = vm.obj(o)?.get("#atomic").map_or(0, |v| v.long().unwrap_or(0));
            let new = old.wrapping_add(*delta);
            vm.set(o, "#atomic", J(new))?;
            J(if n.starts_with("get") { old } else { new })
        }
        ("java/util/concurrent/atomic/AtomicLong", "compareAndSet", _, [J(expect), J(update)]) => {
            let old = vm.obj(o)?.get("#atomic").map_or(0, |v| v.long().unwrap_or(0));
            if old == *expect {
                vm.set(o, "#atomic", J(*update))?;
                I(1)
            } else {
                I(0)
            }
        }
        ("java/util/concurrent/atomic/AtomicIntegerArray", "<init>", _, [I(len)]) => {
            let values = vec![I(0); (*len).max(0) as usize];
            vm.obj_mut(o)?.elements = values;
            Void
        }
        ("java/util/concurrent/atomic/AtomicIntegerArray", "length", _, []) => {
            I(vm.obj(o)?.elements.len() as i32)
        }
        ("java/util/concurrent/atomic/AtomicIntegerArray", "get", _, [I(index)]) => {
            vm.obj(o)?.elements.get((*index).max(0) as usize).copied().unwrap_or(I(0))
        }
        ("java/util/concurrent/atomic/AtomicIntegerArray", "set", _, [I(index), I(value)]) => {
            let idx = (*index).max(0) as usize;
            if let Some(slot) = vm.obj_mut(o)?.elements.get_mut(idx) {
                *slot = I(*value);
            }
            Void
        }
        ("java/util/concurrent/atomic/AtomicIntegerArray", "getAndSet", _, [I(index), I(value)]) => {
            let idx = (*index).max(0) as usize;
            let old = vm.obj(o)?.elements.get(idx).copied().unwrap_or(I(0));
            if let Some(slot) = vm.obj_mut(o)?.elements.get_mut(idx) {
                *slot = I(*value);
            }
            old
        }
        ("java/util/concurrent/atomic/AtomicIntegerArray", "incrementAndGet" | "getAndIncrement" | "decrementAndGet" | "getAndDecrement", _, [I(index)]) => {
            let idx = (*index).max(0) as usize;
            let old = vm.obj(o)?.elements.get(idx).copied().unwrap_or(I(0)).int()?;
            let new = old.wrapping_add(if n.contains("increment") { 1 } else { -1 });
            if let Some(slot) = vm.obj_mut(o)?.elements.get_mut(idx) {
                *slot = I(new);
            }
            I(if n.starts_with("get") { old } else { new })
        }
        ("java/util/concurrent/atomic/AtomicIntegerArray", "addAndGet" | "getAndAdd", _, [I(index), I(delta)]) => {
            let idx = (*index).max(0) as usize;
            let old = vm.obj(o)?.elements.get(idx).copied().unwrap_or(I(0)).int()?;
            let new = old.wrapping_add(*delta);
            if let Some(slot) = vm.obj_mut(o)?.elements.get_mut(idx) {
                *slot = I(new);
            }
            I(if n.starts_with("get") { old } else { new })
        }
        ("java/util/concurrent/atomic/AtomicLongArray", "<init>", _, [I(len)]) => {
            let values = vec![J(0); (*len).max(0) as usize];
            vm.obj_mut(o)?.elements = values;
            Void
        }
        ("java/util/concurrent/atomic/AtomicLongArray", "length", _, []) => {
            I(vm.obj(o)?.elements.len() as i32)
        }
        ("java/util/concurrent/atomic/AtomicLongArray", "get", _, [I(index)]) => {
            vm.obj(o)?.elements.get((*index).max(0) as usize).copied().unwrap_or(J(0))
        }
        ("java/util/concurrent/atomic/AtomicLongArray", "set", _, [I(index), J(value)]) => {
            let idx = (*index).max(0) as usize;
            if let Some(slot) = vm.obj_mut(o)?.elements.get_mut(idx) {
                *slot = J(*value);
            }
            Void
        }
        ("java/util/concurrent/atomic/AtomicLongArray", "getAndSet", _, [I(index), J(value)]) => {
            let idx = (*index).max(0) as usize;
            let old = vm.obj(o)?.elements.get(idx).copied().unwrap_or(J(0));
            if let Some(slot) = vm.obj_mut(o)?.elements.get_mut(idx) {
                *slot = J(*value);
            }
            old
        }
        ("java/util/concurrent/atomic/AtomicLongArray", "incrementAndGet" | "getAndIncrement" | "decrementAndGet" | "getAndDecrement", _, [I(index)]) => {
            let idx = (*index).max(0) as usize;
            let old = vm.obj(o)?.elements.get(idx).copied().unwrap_or(J(0)).long()?;
            let new = old.wrapping_add(if n.contains("increment") { 1 } else { -1 });
            if let Some(slot) = vm.obj_mut(o)?.elements.get_mut(idx) {
                *slot = J(new);
            }
            J(if n.starts_with("get") { old } else { new })
        }
        ("java/util/concurrent/atomic/AtomicLongArray", "addAndGet" | "getAndAdd", _, [I(index), J(delta)]) => {
            let idx = (*index).max(0) as usize;
            let old = vm.obj(o)?.elements.get(idx).copied().unwrap_or(J(0)).long()?;
            let new = old.wrapping_add(*delta);
            if let Some(slot) = vm.obj_mut(o)?.elements.get_mut(idx) {
                *slot = J(new);
            }
            J(if n.starts_with("get") { old } else { new })
        }
        ("java/lang/StringBuilder", "<init>", _, [value]) => {
            let text = if vm.kind(*value).ok() == Some("java/lang/String") {
                vm.text(*value)?.to_owned()
            } else if let Ok(capacity) = value.int() {
                String::with_capacity(capacity.max(0) as usize)
            } else {
                vm.display(*value)?
            };
            vm.obj_mut(o)?.text = text;
            Void
        }
        ("java/lang/StringBuilder", "length", _, []) => I(vm.obj(o)?.text.encode_utf16().count() as i32),
        ("java/lang/StringBuilder", "isEmpty", _, []) => I(vm.obj(o)?.text.is_empty() as i32),
        ("java/lang/StringBuilder", "charAt", _, [I(index)]) => {
            let c = vm.obj(o)?.text.chars().nth((*index).max(0) as usize).ok_or_else(|| vm.exception("java/lang/StringIndexOutOfBoundsException"))?;
            I(c as i32)
        }
        ("java/lang/StringBuilder", "setLength", _, [I(len)]) => {
            let text = vm.obj(o)?.text.clone();
            let chars: Vec<char> = text.chars().collect();
            let len = (*len).max(0) as usize;
            let mut out: String = chars.iter().take(len).collect();
            while out.chars().count() < len {
                out.push(' ');
            }
            vm.obj_mut(o)?.text = out;
            Void
        }
        ("java/lang/StringBuilder", "setCharAt", _, [I(index), I(c)]) => {
            let text = vm.obj(o)?.text.clone();
            let mut chars: Vec<char> = text.chars().collect();
            let idx = (*index).max(0) as usize;
            if let Some(slot) = chars.get_mut(idx) {
                *slot = char::from_u32(*c as u32).unwrap_or(' ');
            }
            vm.obj_mut(o)?.text = chars.into_iter().collect();
            Void
        }
        ("java/lang/StringBuilder", "delete", _, [I(start), I(end)]) => {
            let text = vm.obj(o)?.text.clone();
            let chars: Vec<char> = text.chars().collect();
            let start = (*start).max(0) as usize;
            let end = (*end).max(0) as usize;
            let mut out: String = chars.iter().take(start.min(chars.len())).collect();
            out.extend(chars.iter().skip(end.min(chars.len())));
            vm.obj_mut(o)?.text = out;
            o
        }
        ("java/lang/StringBuilder", "deleteCharAt", _, [I(index)]) => {
            let text = vm.obj(o)?.text.clone();
            let mut chars: Vec<char> = text.chars().collect();
            let idx = (*index).max(0) as usize;
            if idx < chars.len() {
                chars.remove(idx);
            }
            vm.obj_mut(o)?.text = chars.into_iter().collect();
            o
        }
        ("java/lang/StringBuilder", "insert", _, [I(index), value]) => {
            let text = vm.obj(o)?.text.clone();
            let mut chars: Vec<char> = text.chars().collect();
            let idx = (*index).max(0) as usize;
            let insert = vm.display(*value)?;
            let mut out: String = chars.iter().take(idx.min(chars.len())).collect();
            out.push_str(&insert);
            out.extend(chars.iter().skip(idx.min(chars.len())));
            vm.obj_mut(o)?.text = out;
            o
        }
        ("java/lang/StringBuilder", "reverse", _, []) => {
            let text = vm.obj(o)?.text.clone();
            vm.obj_mut(o)?.text = text.chars().rev().collect();
            o
        }
        ("java/lang/StringBuilder", "substring", _, [I(start)]) => {
            let text = vm.obj(o)?.text.clone();
            let chars: Vec<char> = text.chars().collect();
            let start = (*start).max(0) as usize;
            let out: String = chars.iter().skip(start).collect();
            vm.string(&out)?
        }
        ("java/lang/StringBuilder", "substring", _, [I(start), I(end)]) => {
            let text = vm.obj(o)?.text.clone();
            let chars: Vec<char> = text.chars().collect();
            let start = (*start).max(0) as usize;
            let end = (*end).max(0) as usize;
            let out: String = chars.iter().skip(start).take(end.saturating_sub(start)).collect();
            vm.string(&out)?
        }
        ("java/lang/StringBuilder", "indexOf", _, [value]) => {
            let text = vm.obj(o)?.text.clone();
            let needle = vm.display(*value)?;
            I(text.find(&needle).map(|i| i as i32).unwrap_or(-1))
        }
        ("java/lang/StringBuffer", "<init>", _, [value]) => {
            let text = if vm.kind(*value).ok() == Some("java/lang/String") {
                vm.text(*value)?.to_owned()
            } else if let Ok(capacity) = value.int() {
                String::with_capacity(capacity.max(0) as usize)
            } else {
                vm.display(*value)?
            };
            vm.obj_mut(o)?.text = text;
            Void
        }
        ("java/lang/StringBuffer", "isEmpty", _, []) => I(vm.obj(o)?.text.is_empty() as i32),
        ("java/lang/StringBuffer", "setCharAt", _, [I(index), I(c)]) => {
            let text = vm.obj(o)?.text.clone();
            let mut chars: Vec<char> = text.chars().collect();
            let idx = (*index).max(0) as usize;
            if let Some(slot) = chars.get_mut(idx) {
                *slot = char::from_u32(*c as u32).unwrap_or(' ');
            }
            vm.obj_mut(o)?.text = chars.into_iter().collect();
            Void
        }
        ("java/lang/StringBuffer", "delete", _, [I(start), I(end)]) => {
            let text = vm.obj(o)?.text.clone();
            let chars: Vec<char> = text.chars().collect();
            let start = (*start).max(0) as usize;
            let end = (*end).max(0) as usize;
            let mut out: String = chars.iter().take(start.min(chars.len())).collect();
            out.extend(chars.iter().skip(end.min(chars.len())));
            vm.obj_mut(o)?.text = out;
            o
        }
        ("java/lang/StringBuffer", "reverse", _, []) => {
            let text = vm.obj(o)?.text.clone();
            vm.obj_mut(o)?.text = text.chars().rev().collect();
            o
        }
        ("java/lang/StringBuffer", "substring", _, [I(start)]) => {
            let text = vm.obj(o)?.text.clone();
            let chars: Vec<char> = text.chars().collect();
            let start = (*start).max(0) as usize;
            let out: String = chars.iter().skip(start).collect();
            vm.string(&out)?
        }
        ("java/lang/StringBuffer", "substring", _, [I(start), I(end)]) => {
            let text = vm.obj(o)?.text.clone();
            let chars: Vec<char> = text.chars().collect();
            let start = (*start).max(0) as usize;
            let end = (*end).max(0) as usize;
            let out: String = chars.iter().skip(start).take(end.saturating_sub(start)).collect();
            vm.string(&out)?
        }
        ("java/lang/Class", "getModifiers", _, []) => {
            let name = vm.text(o)?.to_owned();
            I(vm.classes.class_access(&name).unwrap_or(0) as i32)
        }
        ("java/lang/Class", "getInterfaces", _, []) => {
            let name = vm.text(o)?.to_owned();
            let interfaces = vm.classes.interfaces(&name).map(|v| v.to_vec()).unwrap_or_default();
            let mut values = Vec::new();
            for interface in interfaces {
                values.push(vm.intern("java/lang/Class", &interface)?);
            }
            vm.sequence("[Ljava/lang/Class;", &values)?
        }
        _ if c.starts_with("java/util/")
            || c == "java/lang/Iterable"
            || c.starts_with("com/google/common/collect/")
            || c == "net/minecraft/core/NonNullList" =>
        {
            return collections(vm, h, c, n, o, a);
        }
        _ => return Ok(None),
    };
    Ok(Some(result))
}
// The cache is an ordinary guest object so VM cloning and GC preserve its lifetime.
fn reload_services(vm: &mut Vm, loader: Value) -> Result<()> {
    let len = vm
        .classes
        .services
        .get(vm.text(loader)?)
        .map_or(0, Vec::len);
    let token = vm.alloc("java/lang/Object")?;
    vm.set(loader, "#epoch", token)?;
    let old = vm.obj(loader)?.elements.len();
    vm.reserve(len.saturating_sub(old) * size_of::<Value>())?;
    let entries = &mut vm.obj_mut(loader)?.elements;
    entries.clear();
    entries.resize(len, Null);
    Ok(())
}

fn provider_class(vm: &Vm, provider: Value) -> Result<String> {
    let idx = vm
        .obj(provider)?
        .get("#provider")
        .ok_or("invalid provider")?
        .int()? as usize;
    Ok(vm
        .classes
        .services
        .get(vm.text(provider)?)
        .and_then(|names| names.get(idx))
        .ok_or("unknown service provider")?
        .clone())
}

fn service_instance(vm: &mut Vm, h: &mut dyn Bindings, loader: Value, idx: usize) -> Result<Value> {
    let Some(&cached) = vm.obj(loader)?.elements.get(idx) else {
        return Err(vm.exception("java/util/NoSuchElementException"));
    };
    if cached != Null {
        return Ok(cached);
    }
    let class = vm
        .classes
        .services
        .get(vm.text(loader)?)
        .and_then(|names| names.get(idx))
        .ok_or("unknown service provider")?
        .clone();
    let epoch = vm.obj(loader)?.get("#epoch");
    let provider = vm.construct(h, &class, "()V", &[])?;
    if vm.obj(loader)?.get("#epoch") != epoch {
        return Err("service reloaded during initialization".into());
    }
    vm.obj_mut(loader)?.elements[idx] = provider;
    Ok(provider)
}

fn iterator(vm: &mut Vm, o: Value) -> Result<(Value, usize)> {
    let obj = vm.obj(o)?;
    if let Some(epoch) = obj.get("#epoch")
        && vm
            .obj(obj.get("#list").ok_or("invalid iterator")?)?
            .get("#epoch")
            != Some(epoch)
    {
        return Err(vm.exception("java/util/ConcurrentModificationException"));
    }
    Ok((
        obj.get("#list").ok_or("invalid iterator")?,
        obj.get("#index").unwrap_or(I(0)).int()? as usize,
    ))
}

fn collection_display(vm: &mut Vm, value: Value, depth: usize) -> Result<String> {
    if depth > 32 {
        return Err("display depth".into());
    }
    if value == Null {
        return Ok("null".into());
    }
    let class = vm.kind(value)?.to_owned();
    if class == "java/util/Map$Entry" {
        let elements = vm.obj(value)?.elements.clone();
        let key = elements.first().copied().unwrap_or(Null);
        let val = elements.get(1).copied().unwrap_or(Null);
        return Ok(format!(
            "{}={}",
            collection_display(vm, key, depth + 1)?,
            collection_display(vm, val, depth + 1)?
        ));
    }
    if is_a(&class, "java/util/Map") {
        let elements = vm.obj(value)?.elements.clone();
        let mut parts = Vec::new();
        for pair in elements.chunks_exact(2) {
            parts.push(format!(
                "{}={}",
                collection_display(vm, pair[0], depth + 1)?,
                collection_display(vm, pair[1], depth + 1)?
            ));
        }
        return Ok(format!("{{{}}}", parts.join(", ")));
    }
    if is_a(&class, "java/util/Collection") {
        let elements = vm.obj(value)?.elements.clone();
        let mut parts = Vec::new();
        for item in elements {
            parts.push(collection_display(vm, item, depth + 1)?);
        }
        return Ok(format!("[{}]", parts.join(", ")));
    }
    vm.display(value)
}

fn collections(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    c: &str,
    n: &str,
    o: Value,
    a: &[Value],
) -> Result<Option<Value>> {
    let map = is_a(c, "java/util/Map");
    if !map
        && !is_a(c, "java/util/Collection")
        && !matches!(c, "java/util/Collection" | "java/lang/Iterable")
    {
        return Ok(None);
    }
    let v = match (n, a) {
        ("<init>", []) | ("<init>", [I(_)]) => Void,
        ("<init>", [_, _, _]) => Void,
        ("<init>", [x]) => {
            let members = vm.obj(*x)?.elements.clone();
            vm.reserve(members.len() * 16)?;
            vm.obj_mut(o)?.elements = members;
            Void
        }
        ("isEmpty", []) => I(vm.obj(o)?.elements.is_empty() as i32),
        ("size", []) => I((vm.obj(o)?.elements.len() / if map { 2 } else { 1 }) as i32),
        ("clear", []) => {
            vm.obj_mut(o)?.elements.clear();
            Void
        }
        ("stream", []) if !map => {
            vm.sequence("java/util/stream/Stream", &vm.obj(o)?.elements.clone())?
        }
        ("iterator", []) if !map => {
            let i = vm.alloc("java/util/Iterator")?;
            vm.set(i, "#list", o)?;
            i
        }
        ("add", [x]) if !map => {
            if is_a(c, "java/util/Set") && vm.obj(o)?.elements.iter().any(|y| eq(vm, *x, *y)) {
                I(0)
            } else {
                vm.reserve(32)?;
                vm.obj_mut(o)?.elements.push(*x);
                I(1)
            }
        }
        ("get", [I(i)]) if !map => match vm.obj(o)?.elements.get(*i as usize) {
            Some(x) => *x,
            None => return Err(vm.exception("java/lang/IndexOutOfBoundsException")),
        },
        ("set", [I(i), v]) if !map => {
            let old = vm
                .obj_mut(o)?
                .elements
                .get_mut(*i as usize)
                .ok_or("list index")?;
            std::mem::replace(old, *v)
        }
        ("contains", [k]) if !map => I(vm.obj(o)?.elements.iter().any(|v| eq(vm, *v, *k)) as i32),
        ("forEach", [f]) if !map => {
            for e in vm.obj(o)?.elements.clone() {
                vm.apply(h, *f, &[e])?;
            }
            Void
        }
        ("forEach", [f]) if map => {
            let entries = vm.obj(o)?.elements.clone();
            for pair in entries.chunks_exact(2) {
                vm.apply(h, *f, &[pair[0], pair[1]])?;
            }
            Void
        }
        ("entrySet", []) if map => {
            let entries = vm.obj(o)?.elements.clone();
            let mut out = Vec::new();
            for pair in entries.chunks_exact(2) {
                out.push(vm.sequence("java/util/Map$Entry", &[pair[0], pair[1]])?);
            }
            vm.sequence("java/util/Set", &out)?
        }
        ("keySet" | "values", []) if map => {
            let offset = usize::from(n == "values");
            let entries = vm
                .obj(o)?
                .elements
                .iter()
                .skip(offset)
                .step_by(2)
                .copied()
                .collect::<Vec<_>>();
            vm.sequence(
                if offset == 0 {
                    "java/util/Set"
                } else {
                    "java/util/ArrayList"
                },
                &entries,
            )?
        }
        ("containsValue", [x]) if map => {
            vm.charge(vm.obj(o)?.elements.len() as u64)?;
            I(vm.obj(o)?
                .elements
                .iter()
                .skip(1)
                .step_by(2)
                .any(|v| eq(vm, *v, *x)) as i32)
        }
        ("putAll", [other]) if map => {
            let entries = vm.obj(*other)?.elements.clone();
            for pair in entries.chunks_exact(2) {
                let pos = vm.obj(o)?.elements.chunks_exact(2).position(|p| eq(vm, p[0], pair[0]));
                if let Some(i) = pos {
                    vm.obj_mut(o)?.elements[2 * i + 1] = pair[1];
                } else {
                    vm.reserve(64)?;
                    vm.obj_mut(o)?.elements.extend([pair[0], pair[1]]);
                }
            }
            Void
        }
        ("putIfAbsent", [k, v]) if map => {
            let pos = vm.obj(o)?.elements.chunks_exact(2).position(|p| eq(vm, p[0], *k));
            if let Some(i) = pos {
                vm.obj(o)?.elements[2 * i + 1]
            } else {
                vm.reserve(64)?;
                vm.obj_mut(o)?.elements.extend([*k, *v]);
                Null
            }
        }
        ("get" | "put" | "remove" | "getOrDefault" | "containsKey", [k, ..]) if map => {
            vm.charge(vm.obj(o)?.elements.len() as u64)?;
            let pos = vm
                .obj(o)?
                .elements
                .chunks_exact(2)
                .position(|pair| eq(vm, pair[0], *k));
            let old = pos.map(|i| vm.obj(o).unwrap().elements[2 * i + 1]);
            if n == "containsKey" {
                I(pos.is_some() as i32)
            } else if n == "getOrDefault" {
                old.unwrap_or(*a.get(1).ok_or("missing default")?)
            } else {
                if n == "remove"
                    && let Some(i) = pos
                {
                    vm.obj_mut(o)?.elements.drain(2 * i..2 * i + 2);
                }
                if n == "put" {
                    let value = *a.get(1).ok_or("missing value")?;
                    if c.ends_with("BiMap")
                        && vm
                            .obj(o)?
                            .elements
                            .chunks_exact(2)
                            .enumerate()
                            .any(|(i, pair)| pos != Some(i) && eq(vm, pair[1], value))
                    {
                        return Err(vm.exception("java/lang/IllegalArgumentException"));
                    }
                    if let Some(i) = pos {
                        vm.obj_mut(o)?.elements[2 * i + 1] = value;
                    } else {
                        vm.reserve(64)?;
                        vm.obj_mut(o)?.elements.extend([*k, value]);
                    }
                }
                old.unwrap_or(Null)
            }
        }
        ("toString", []) if !map || map => {
            let text = collection_display(vm, o, 0)?;
            vm.string(&text)?
        }
        _ => return Ok(None),
    };
    Ok(Some(v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Classes, Limits};

    #[test]
    fn system_properties_and_string_helpers() {
        let mut vm = Vm::new(Classes::default(), Limits::default());
        let key = vm.string("the_sift.checkForUpdates").unwrap();
        let default = vm.string("true").unwrap();
        let value = call(
            &mut vm,
            &mut (),
            &Method::new(
                "java/lang/System",
                "getProperty",
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            None,
            &[key, default],
        )
        .unwrap()
        .unwrap();
        assert_eq!(vm.text(value).unwrap(), "true");
        let blank = vm.string(" \t").unwrap();
        let result = call(
            &mut vm,
            &mut (),
            &Method::new("java/lang/String", "isBlank", "()Z"),
            Some(blank),
            &[],
        )
        .unwrap()
        .unwrap();
        assert_eq!(result, I(1));
    }
}
