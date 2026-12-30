use super::{Classes, Error, Method, Result, VirtualFs};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Value {
    I(i32),
    J(i64),
    F(f32),
    D(f64),
    Ref(u32),
    #[default]
    Null,
    Void,
}
use Value::*;
impl Value {
    pub fn int(self) -> Result<i32> {
        if let I(i) = self {
            Ok(i)
        } else {
            Err("expected int".into())
        }
    }
    pub fn long(self) -> Result<i64> {
        if let J(i) = self {
            Ok(i)
        } else {
            Err("expected long".into())
        }
    }
    pub fn float(self) -> Result<f32> {
        if let F(i) = self {
            Ok(i)
        } else {
            Err("expected float".into())
        }
    }
    pub fn double(self) -> Result<f64> {
        if let D(i) = self {
            Ok(i)
        } else {
            Err("expected double".into())
        }
    }
    pub fn id(self) -> Result<u32> {
        if let Ref(i) = self {
            Ok(i)
        } else {
            Err("expected reference".into())
        }
    }
    pub fn boolean(self) -> Result<bool> {
        Ok(self.int()? != 0)
    }
    pub fn width(self) -> usize {
        if matches!(self, J(_) | D(_)) { 2 } else { 1 }
    }
    pub fn default_for(desc: &str) -> Result<Self> {
        Ok(match desc.as_bytes().first() {
            Some(b'I' | b'B' | b'C' | b'S' | b'Z') => I(0),
            Some(b'J') => J(0),
            Some(b'F') => F(0.),
            Some(b'D') => D(0.),
            Some(b'[' | b'L') => Null,
            Some(b'V') => Void,
            _ => return Err("unknown descriptor".into()),
        })
    }
    pub fn matches(self, desc: &str) -> bool {
        match Self::default_for(desc) {
            Ok(Null) => matches!(self, Null | Ref(_)),
            Ok(v) => std::mem::discriminant(&self) == std::mem::discriminant(&v),
            _ => false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Lambda {
    pub name: String,
    pub kind: u8,
    pub target: Method,
    /// Erased interface descriptor and its instantiated parameter/return types.
    pub sam: String,
    pub instantiated: String,
}
impl Lambda {
    pub(crate) fn heap_bytes(&self) -> usize {
        self.name.len()
            + self.target.owner.len()
            + self.target.name.len()
            + self.target.desc.len()
            + self.sam.len()
            + self.instantiated.len()
            + 96
    }
}
#[derive(Debug, Clone, Default)]
pub struct Object {
    pub class: String,
    pub fields: BTreeMap<String, Value>,
    pub elements: Vec<Value>,
    pub text: String,
    pub bytes: Vec<u8>,
    pub lambda: Option<Lambda>,
}
impl Object {
    pub fn get(&self, key: &str) -> Option<Value> {
        self.fields.get(key).copied()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub instructions: u64,
    pub objects: usize,
    pub bytes: usize,
    pub depth: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            instructions: 400_000,
            objects: 24_000,
            bytes: 8 * 1024 * 1024,
            depth: 48,
        }
    }
}

/// Only the host can grant a native operation. No symbol lookup, raw
/// pointers or process-global registry is exposed to interpreted code.
pub trait Bindings {
    fn call(
        &mut self,
        _vm: &mut Vm,
        _m: &Method,
        _receiver: Option<Value>,
        _args: &[Value],
    ) -> Result<Option<Value>> {
        Ok(None)
    }
    fn get_static(&mut self, _vm: &mut Vm, _field: &Method) -> Result<Option<Value>> {
        Ok(None)
    }
    fn is_a(&self, _class: &str, _parent: &str) -> bool {
        false
    }
    fn call_guest(
        &mut self,
        _vm: &mut Vm,
        _m: &Method,
        _receiver: Option<Value>,
        _args: &[Value],
    ) -> Result<Option<Value>> {
        Ok(None)
    }
    fn call_override(
        &mut self,
        _vm: &mut Vm,
        _m: &Method,
        _receiver: Option<Value>,
        _args: &[Value],
    ) -> Result<Option<Value>> {
        Ok(None)
    }
    fn current_time_millis(&self) -> Option<i64> {
        None
    }
    fn nano_time(&self) -> Option<i64> {
        None
    }
    fn write_stream(&mut self, stream: &str, text: &str) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            use std::io::Write;
            if stream == "err" {
                let _ = std::io::stderr().write_all(text.as_bytes());
            } else {
                let _ = std::io::stdout().write_all(text.as_bytes());
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (stream, text);
        }
    }
    fn resource(&self, _name: &str) -> Option<Vec<u8>> {
        None
    }
}
impl Bindings for () {}

#[derive(Clone)]
pub struct Vm {
    pub classes: Classes,
    pub fs: VirtualFs,
    pub(crate) statics: HashMap<Method, Value>,
    pub(crate) started: HashSet<String>,
    pub(crate) failed: HashSet<String>,
    heap: BTreeMap<u32, Object>,
    interned: HashMap<(String, String), Value>,
    next_id: u32,
    pub(crate) depth: usize,
    pub(crate) fuel: u64,
    bytes: usize,
    pub(crate) limits: Limits,
    timezone: Option<crate::timezone::TimeZoneData>,
}
impl Vm {
    pub fn new(classes: Classes, limits: Limits) -> Self {
        Self {
            classes,
            fs: VirtualFs::default(),
            statics: HashMap::new(),
            started: HashSet::new(),
            failed: HashSet::new(),
            heap: BTreeMap::new(),
            interned: HashMap::new(),
            next_id: 0,
            depth: 0,
            fuel: limits.instructions,
            bytes: 0,
            limits,
            timezone: None,
        }
    }
    pub fn timezone(&mut self) -> crate::timezone::TimeZoneData {
        if let Some(timezone) = &self.timezone {
            return timezone.clone();
        }
        let timezone = crate::timezone::local();
        self.timezone = Some(timezone.clone());
        timezone
    }
    pub fn set_timezone(&mut self, timezone: crate::timezone::TimeZoneData) {
        self.timezone = Some(timezone);
    }
    pub fn identity_hash(&self, v: Value) -> Result<i32> {
        let id = v.id()?;
        let mut x = id;
        x ^= x >> 16;
        x = x.wrapping_mul(0x7feb_352d);
        x ^= x >> 15;
        x = x.wrapping_mul(0x846c_a68b);
        x ^= x >> 16;
        Ok(x as i32)
    }
    pub fn remaining(&self) -> u64 {
        self.fuel
    }
    pub fn charge(&mut self, n: u64) -> Result<()> {
        self.fuel = self
            .fuel
            .checked_sub(n)
            .ok_or("instruction budget exhausted")?;
        Ok(())
    }
    pub fn reserve(&mut self, n: usize) -> Result<()> {
        self.bytes = self
            .bytes
            .checked_add(n)
            .filter(|x| *x <= self.limits.bytes)
            .ok_or("heap budget exhausted")?;
        Ok(())
    }
    pub fn begin_callback(&mut self) -> Result<()> {
        if self.depth != 0 {
            return Err("nested budget reset".into());
        }
        self.fuel = self.limits.instructions;
        Ok(())
    }
    pub fn alloc(&mut self, class: &str) -> Result<Value> {
        if self.heap.len() >= self.limits.objects || class.len() > 1024 {
            return Err("object budget".into());
        }
        self.reserve(160 + class.len())?;
        self.next_id = self.next_id.checked_add(1).ok_or("handle limit")?;
        self.heap.insert(
            self.next_id,
            Object {
                class: class.to_owned(),
                ..Default::default()
            },
        );
        Ok(Ref(self.next_id))
    }
    pub fn obj(&self, v: Value) -> Result<&Object> {
        self.heap
            .get(&v.id()?)
            .ok_or_else(|| "stale reference".into())
    }
    pub fn obj_mut(&mut self, v: Value) -> Result<&mut Object> {
        self.heap
            .get_mut(&v.id()?)
            .ok_or_else(|| "stale reference".into())
    }
    pub fn text(&self, v: Value) -> Result<&str> {
        Ok(&self.obj(v)?.text)
    }
    pub fn kind(&self, v: Value) -> Result<&str> {
        Ok(&self.obj(v)?.class)
    }
    pub fn set(&mut self, v: Value, key: &str, val: Value) -> Result<()> {
        if !self.obj(v)?.fields.contains_key(key) {
            self.reserve(80 + key.len())?;
        }
        self.obj_mut(v)?.fields.insert(key.to_owned(), val);
        Ok(())
    }
    pub fn named(&mut self, class: &str, text: &str) -> Result<Value> {
        self.reserve(text.len())?;
        let v = self.alloc(class)?;
        self.obj_mut(v)?.text = text.into();
        Ok(v)
    }
    pub fn intern(&mut self, class: &str, text: &str) -> Result<Value> {
        let key = (class.to_owned(), text.to_owned());
        if let Some(v) = self.interned.get(&key) {
            return Ok(*v);
        }
        self.reserve(class.len() + text.len() + 64)?;
        let v = self.named(class, text)?;
        self.interned.insert(key, v);
        Ok(v)
    }
    pub fn string(&mut self, text: &str) -> Result<Value> {
        self.named("java/lang/String", text)
    }
    pub fn display(&self, x: Value) -> Result<String> {
        self.display_depth(x, 0)
    }
    fn display_depth(&self, x: Value, depth: usize) -> Result<String> {
        if depth > 32 {
            return Err("display depth".into());
        }
        Ok(match x {
            Null => "null".into(),
            I(v) => v.to_string(),
            J(v) => v.to_string(),
            F(v) => java_float_string(v),
            D(v) => java_double_string(v),
            Ref(_) => {
                let obj = self.obj(x)?;
                let class = obj.class.as_str();
                if let Some(display) = obj.get("#display") {
                    if let Ok(text) = self.text(display) {
                        return Ok(text.to_owned());
                    }
                }
                match class {
                    "java/lang/Boolean" => {
                        return Ok(obj
                            .get("#value")
                            .map_or(false, |v| v.boolean().unwrap_or(false))
                            .to_string());
                    }
                    "java/lang/Character" => {
                        let code = obj.get("#value").map_or(0, |v| v.int().unwrap_or(0));
                        return Ok(char::from_u32(code as u32)
                            .map(|c| c.to_string())
                            .unwrap_or_default());
                    }
                    "java/math/BigDecimal"
                    | "java/math/BigInteger"
                    | "com/google/gson/internal/LazilyParsedNumber" => {
                        if let Some(v) = obj.get("#value") {
                            return self.display_depth(v, depth + 1);
                        }
                    }
                    "java/util/UUID" | "java/net/URL" | "java/net/URI" => {
                        if let Some(v) = obj.get("#value").or_else(|| obj.get("#uri")) {
                            return self.display_depth(v, depth + 1);
                        }
                    }
                    "java/util/Date" => {
                        let millis = obj.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
                        let tz = self
                            .timezone
                            .clone()
                            .unwrap_or_else(crate::timezone::local);
                        return Ok(crate::timezone::format_date_java(millis, &tz));
                    }
                    "java/util/Calendar" => {
                        if let Some(v) = obj.get("#millis") {
                            return Ok(v.long().unwrap_or(0).to_string());
                        }
                    }
                    "java/util/TimeZone" => {
                        let id = obj
                            .get("#id")
                            .and_then(|v| self.text(v).ok())
                            .unwrap_or(&obj.text);
                        return Ok(crate::timezone::for_id(id).to_zone_info_string());
                    }
                    "java/util/Locale"
                    | "java/lang/Class"
                    | "java/lang/String"
                    | "java/lang/StringBuilder"
                    | "java/lang/StringBuffer"
                    | "java/io/StringWriter" => return Ok(obj.text.clone()),
                    "java/io/StringReader" => {
                        if let Some(v) = obj.get("#content") {
                            return self.display_depth(v, depth + 1);
                        }
                        return Ok(obj.text.clone());
                    }
                    "java/lang/reflect/Field" => {
                        if let Some(v) = obj.get("#name") {
                            return self.display_depth(v, depth + 1);
                        }
                    }
                    "java/util/concurrent/atomic/AtomicInteger"
                    | "java/util/concurrent/atomic/AtomicLong"
                    | "java/util/concurrent/atomic/AtomicBoolean" => {
                        if let Some(v) = obj.get("#atomic") {
                            return self.display_depth(v, depth + 1);
                        }
                    }
                    "java/util/BitSet" => {
                        let mut bits: Vec<i32> = obj
                            .elements
                            .iter()
                            .filter_map(|v| v.int().ok())
                            .collect();
                        bits.sort_unstable();
                        bits.dedup();
                        return Ok(format!(
                            "{{{}}}",
                            bits.iter()
                                .map(|b| b.to_string())
                                .collect::<Vec<_>>()
                                .join(", ")
                        ));
                    }
                    "java/util/Map$Entry" => {
                        let key = obj.elements.first().copied().unwrap_or(Null);
                        let value = obj.elements.get(1).copied().unwrap_or(Null);
                        return Ok(format!(
                            "{}={}",
                            self.display_depth(key, depth + 1)?,
                            self.display_depth(value, depth + 1)?
                        ));
                    }
                    "com/mojang/datafixers/util/Pair" => {
                        let first = obj.get("#first").unwrap_or(Null);
                        let second = obj.get("#second").unwrap_or(Null);
                        return Ok(format!(
                            "({}, {})",
                            self.display_depth(first, depth + 1)?,
                            self.display_depth(second, depth + 1)?
                        ));
                    }
                    "com/mojang/datafixers/util/Either" => {
                        if let Some(value) = obj.get("#left") {
                            return Ok(format!(
                                "Left[{}]",
                                self.display_depth(value, depth + 1)?
                            ));
                        }
                        if let Some(value) = obj.get("#right") {
                            return Ok(format!(
                                "Right[{}]",
                                self.display_depth(value, depth + 1)?
                            ));
                        }
                    }
                    _ if display_is_map(class) => {
                        let mut parts = Vec::new();
                        for pair in obj.elements.chunks_exact(2) {
                            parts.push(format!(
                                "{}={}",
                                self.display_depth(pair[0], depth + 1)?,
                                self.display_depth(pair[1], depth + 1)?
                            ));
                        }
                        return Ok(format!("{{{}}}", parts.join(", ")));
                    }
                    _ if display_is_list(class) || class.starts_with('[') => {
                        let mut parts = Vec::new();
                        for item in &obj.elements {
                            parts.push(self.display_depth(*item, depth + 1)?);
                        }
                        return Ok(format!("[{}]", parts.join(", ")));
                    }
                    _ => {}
                }
                if let Some(v) = obj.get("#value") {
                    if !matches!(v, Ref(_)) {
                        return self.display_depth(v, depth + 1);
                    }
                }
                if !obj.text.is_empty()
                    || class == "java/lang/String"
                    || class == "java/lang/StringBuilder"
                {
                    obj.text.clone()
                } else {
                    return Err(Error::new(format!("unsupported toString on {}", obj.class)));
                }
            }
            Void => return Err("void value".into()),
        })
    }
    pub fn sequence(&mut self, class: &str, values: &[Value]) -> Result<Value> {
        self.reserve(values.len() * size_of::<Value>())?;
        let v = self.alloc(class)?;
        self.obj_mut(v)?.elements = values.to_vec();
        Ok(v)
    }
    pub fn exception(&mut self, class: &str) -> Error {
        match self.alloc(class) {
            Ok(v) => Error::thrown(v, class),
            Err(e) => e,
        }
    }
    pub fn is_assignable(&self, host: &dyn Bindings, name: &str, parent: &str) -> bool {
        self.classes.is_a_with(name, parent, |n, p| {
            host.is_a(n, p) || super::standard::is_a(n, p)
        })
    }
    pub fn is_instance(&self, host: &dyn Bindings, v: Value, parent: &str) -> bool {
        let Ok(name) = self.kind(v) else {
            return false;
        };
        self.is_assignable(host, name, parent)
    }
    /// Collect only between callbacks. Host references must be supplied as
    /// roots. IDs are monotonic, so freed handles cannot alias new objects.
    pub fn collect(&mut self, roots: &[Value]) -> Result<usize> {
        if self.depth != 0 {
            return Err("collection during execution".into());
        }
        let mut stack = roots.to_vec();
        stack.extend(self.statics.values().copied());
        stack.extend(self.interned.values().copied());
        let mut live = HashSet::new();
        while let Some(v) = stack.pop() {
            if let Ref(id) = v
                && live.insert(id)
            {
                let obj = self.obj(v)?;
                stack.extend(obj.fields.values().copied());
                stack.extend(obj.elements.iter().copied());
            }
        }
        let old = self.heap.len();
        self.heap.retain(|id, _| live.contains(id));
        self.bytes = self
            .heap
            .values()
            .map(|o| {
                160 + o.class.len()
                    + o.text.capacity()
                    + o.bytes.capacity()
                    + o.elements.capacity() * size_of::<Value>()
                    + o.fields.keys().map(|k| k.len() + 80).sum::<usize>()
                    + o.lambda.as_ref().map_or(0, Lambda::heap_bytes)
            })
            .sum::<usize>()
            + self
                .interned
                .keys()
                .map(|(k, v)| k.len() + v.len() + 64)
                .sum::<usize>()
            + self
                .statics
                .keys()
                .map(|m| m.owner.len() + m.name.len() + m.desc.len() + 96)
                .sum::<usize>();
        Ok(old - self.heap.len())
    }
}

pub fn java_double_string(value: f64) -> String {
    if value.is_nan() {
        return "NaN".into();
    }
    if value.is_infinite() {
        return if value.is_sign_positive() {
            "Infinity".into()
        } else {
            "-Infinity".into()
        };
    }
    if value == 0.0 {
        return if value.is_sign_negative() {
            "-0.0".into()
        } else {
            "0.0".into()
        };
    }
    let abs = value.abs();
    if abs >= 1e7 || abs < 1e-3 {
        let text = format!("{value:e}");
        let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
        let mantissa = if mantissa.contains('.') {
            mantissa.to_owned()
        } else {
            format!("{mantissa}.0")
        };
        return format!("{mantissa}E{exponent}");
    }
    let text = value.to_string();
    if text.contains('.') || text.contains('e') || text.contains('E') {
        text
    } else {
        format!("{text}.0")
    }
}

pub fn java_float_string(value: f32) -> String {
    if value.is_nan() {
        return "NaN".into();
    }
    if value.is_infinite() {
        return if value.is_sign_positive() {
            "Infinity".into()
        } else {
            "-Infinity".into()
        };
    }
    if value == 0.0 {
        return if value.is_sign_negative() {
            "-0.0".into()
        } else {
            "0.0".into()
        };
    }
    let abs = value.abs();
    if abs >= 1e7 || abs < 1e-3 {
        let text = format!("{value:e}");
        let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
        let mantissa = if mantissa.contains('.') {
            mantissa.to_owned()
        } else {
            format!("{mantissa}.0")
        };
        return format!("{mantissa}E{exponent}");
    }
    let text = value.to_string();
    if text.contains('.') || text.contains('e') || text.contains('E') {
        text
    } else {
        format!("{text}.0")
    }
}

fn display_is_map(class: &str) -> bool {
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

fn display_is_list(class: &str) -> bool {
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
