//! A Java class file reader: enough of it to read what a block is made of.
//!
//! The constants that `gameplay-facts.json` carries — hardness, light, sound,
//! the map colour — are literals in the constructors of `Blocks`. They live in
//! the player's own `client.jar` as bytecode, so nothing has to be shipped to
//! read them: this crate reads the class files the player already has.
//!
//! Only the JVM subset a constructor uses is decoded.

use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub enum Constant {
    Utf8(String),
    Integer(i32),
    Float(f32),
    Long(i64),
    Double(f64),
    Class(String),
    String(String),
    Fieldref {
        class: String,
        name: String,
        kind: String,
    },
    Methodref {
        class: String,
        name: String,
        kind: String,
    },
    InterfaceMethodref {
        class: String,
        name: String,
        kind: String,
    },
    NameAndType {
        name: String,
        kind: String,
    },
    MethodHandle {
        reference: usize,
    },
    MethodType(String),
    Dynamic {
        name: String,
        kind: String,
    },
    InvokeDynamic {
        name: String,
        kind: String,
        bootstrap: usize,
    },
    Module(String),
    Package(String),
    Unused,
}

#[derive(Debug, Clone, Default)]
pub struct Member {
    pub access: u16,
    pub name: String,
    pub descriptor: String,
    pub code: Option<Code>,
}

#[derive(Debug, Clone, Default)]
pub struct Code {
    pub max_stack: u16,
    pub max_locals: u16,
    pub bytes: Vec<u8>,
}

/// One row of the `BootstrapMethods` attribute: the bootstrap and its arguments.
#[derive(Debug, Clone)]
pub struct Bootstrap {
    pub method: usize,
    pub arguments: Vec<usize>,
}

#[derive(Debug, Clone, Default)]
pub struct ClassFile {
    pub name: String,
    pub super_name: String,
    pub constants: Vec<Constant>,
    pub fields: Vec<Member>,
    pub methods: Vec<Member>,
    pub bootstraps: Vec<Bootstrap>,
}

#[derive(Debug)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn u1(&mut self) -> Result<u8, Error> {
        if self.at >= self.bytes.len() {
            return Err(Error("truncated".into()));
        }
        let value = self.bytes[self.at];
        self.at += 1;
        Ok(value)
    }

    fn u2(&mut self) -> Result<u16, Error> {
        Ok(((self.u1()? as u16) << 8) | self.u1()? as u16)
    }

    fn u4(&mut self) -> Result<u32, Error> {
        Ok(((self.u2()? as u32) << 16) | self.u2()? as u32)
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], Error> {
        if self.at + count > self.bytes.len() {
            return Err(Error("truncated".into()));
        }
        let slice = &self.bytes[self.at..self.at + count];
        self.at += count;
        Ok(slice)
    }

    fn skip(&mut self, count: usize) -> Result<(), Error> {
        self.take(count).map(|_| ())
    }
}

/// Parse a class file.
pub fn parse(bytes: &[u8]) -> Result<ClassFile, Error> {
    parse_inner(bytes, false, None, None)
}

/// For bounded metadata scans of arbitrary imported JARs. Limit repeated
/// name/descriptor expansion as well as the caller's cap on class bytes.
pub fn parse_limited(bytes: &[u8]) -> Result<ClassFile, Error> {
    parse_inner(bytes, true, None, None)
}

/// Information only needed by the callback interpreter. Ordinary resource
/// scans don't allocate these tables or change their permissive decoding.
#[derive(Debug, Default)]
pub struct Execution {
    pub access: u16,
    pub handles: HashMap<usize, u8>,
    pub interfaces: Vec<usize>,
    pub initializers: HashMap<usize, usize>,
    pub handlers: HashMap<usize, Vec<Handler>>,
}

#[derive(Debug, Clone, Copy)]
pub struct Handler {
    pub start: u16,
    pub end: u16,
    pub target: u16,
    pub catch: u16,
}

pub fn parse_executable(bytes: &[u8]) -> Result<(ClassFile, Execution), Error> {
    if bytes.len() > 256 * 1024 {
        return Err(Error("class size limit".into()));
    }
    let mut info = Execution::default();
    let class = parse_inner(bytes, true, Some(&mut info), None)?;
    Ok((class, info))
}

// JVM constants use modified UTF-8 (including UTF-16 surrogate pairs).
fn modified_utf8(bytes: &[u8]) -> Result<String, Error> {
    if let Ok(s) = std::str::from_utf8(bytes) {
        return Ok(s.to_owned());
    }
    let mut units = Vec::with_capacity(bytes.len());
    let mut b = bytes.iter().copied();
    while let Some(lead) = b.next() {
        let (mut unit, n) = match lead {
            1..=127 => (lead as u16, 0),
            0xc0..=0xdf => ((lead & 31) as u16, 1),
            0xe0..=0xef => ((lead & 15) as u16, 2),
            _ => return Err(Error("invalid modified UTF-8".into())),
        };
        for _ in 0..n {
            let c = b
                .next()
                .filter(|c| c & 0xc0 == 0x80)
                .ok_or_else(|| Error("invalid modified UTF-8".into()))?;
            unit = (unit << 6) | (c & 63) as u16;
        }
        if (n == 1 && (1..128).contains(&unit)) || (n == 2 && unit < 2048) {
            return Err(Error("overlong modified UTF-8".into()));
        }
        units.push(unit);
    }
    String::from_utf16(&units).map_err(|_| Error("unpaired UTF-16 surrogate".into()))
}

/// Only the static state analyser needs annotations. Keep normal loading and
/// execution independent of optional metadata on untrusted classes.
#[derive(Default)]
pub struct Annotations {
    pub class: Vec<Annotation>,
    pub methods: HashMap<usize, Vec<Annotation>>,
    budget: usize,
}
#[derive(Debug)]
pub struct Annotation {
    pub kind: String,
    pub values: HashMap<String, Vec<String>>,
}

pub fn parse_annotated(bytes: &[u8]) -> Result<(ClassFile, Annotations), Error> {
    let mut annotations = Annotations { budget: 32768, ..Default::default() };
    let class = parse_inner(bytes, true, None, Some(&mut annotations))?;
    Ok((class, annotations))
}

fn read_annotations(bytes: &[u8], pool: &[Constant], budget: &mut usize) -> Result<Vec<Annotation>, Error> {
    fn spend(n: usize, budget: &mut usize) -> Result<(), Error> {
        *budget = budget.checked_sub(n).ok_or_else(|| Error("annotation budget".into()))?;
        Ok(())
    }
    fn text(r: &mut Reader, pool: &[Constant], budget: &mut usize) -> Result<String,Error> {
        let Some(Constant::Utf8(s)) = pool.get(r.u2()? as usize) else {
            return Err(Error("invalid annotation reference".into()))
        };
        spend(s.len() + 1, budget)?;
        Ok(s.clone())
    }
    fn value(r: &mut Reader, pool: &[Constant], depth: usize, budget: &mut usize, out: &mut Vec<String>) -> Result<(),Error> {
        if depth > 12 { return Err(Error("annotation nesting limit".into())); }
        spend(1,budget)?;
        match r.u1()? {
            b'[' => for _ in 0..r.u2()? { value(r,pool,depth+1,budget,out)?; },
            b'@' => {
                let nested = annotation(r,pool,depth+1,budget)?;
                for (_,values) in nested.values {out.extend(values);}
            },
            b's' | b'c' => out.push(text(r,pool,budget)?),
            b'e' => r.skip(4)?,
            b'B'|b'C'|b'D'|b'F'|b'I'|b'J'|b'S'|b'Z' => r.skip(2)?,
            _ => return Err(Error("unknown annotation value type".into())),
        }
        Ok(())
    }
    fn annotation(r: &mut Reader, pool: &[Constant], depth: usize, budget: &mut usize) -> Result<Annotation,Error> {
        let kind = text(r,pool,budget)?;
        let mut values = HashMap::new();
        for _ in 0..r.u2()? {
            let key = text(r,pool,budget)?;
            let mut list = vec![];
            value(r,pool,depth+1,budget,&mut list)?;
            if values.insert(key,list).is_some() {return Err(Error("duplicate annotation key".into()))}
        }
        Ok(Annotation{kind,values})
    }
    let mut r=Reader{bytes,at:0};
    let list=(0..r.u2()?).map(|_|annotation(&mut r,pool,0,budget)).collect::<Result<_,_>>()?;
    if r.at!=bytes.len() {return Err(Error("trailing annotations".into()))}
    Ok(list)
}

fn parse_inner(
    bytes: &[u8],
    limited: bool,
    mut exec: Option<&mut Execution>,
    mut annotations: Option<&mut Annotations>,
) -> Result<ClassFile, Error> {
    let mut reader = Reader { bytes, at: 0 };
    if reader.u4()? != 0xCAFE_BABE {
        return Err(Error("not a class file".into()));
    }
    let _minor = reader.u2()?;
    let _major = reader.u2()?;

    let count = reader.u2()? as usize;
    if limited && count > bytes.len() / 3 + 1 {
        return Err(Error("invalid constant count".into()));
    }
    let mut constants = vec![Constant::Unused; count];
    let mut index = 1;
    while index < count {
        let tag = reader.u1()?;
        let slot = index;
        if matches!(tag, 5 | 6) && index + 1 >= count {
            return Err(Error("missing second constant slot".into()));
        }
        constants[slot] = match tag {
            1 => {
                let length = reader.u2()? as usize;
                if limited && length > 1024 {
                    return Err(Error("class string limit".into()));
                }
                let text = reader.take(length)?;
                Constant::Utf8(if exec.is_some() {
                    modified_utf8(text)?
                } else {
                    String::from_utf8_lossy(text).into_owned()
                })
            }
            3 => Constant::Integer(reader.u4()? as i32),
            4 => Constant::Float(f32::from_bits(reader.u4()?)),
            5 => {
                let high = reader.u4()? as u64;
                let low = reader.u4()? as u64;
                index += 1;
                Constant::Long(((high << 32) | low) as i64)
            }
            6 => {
                let high = reader.u4()? as u64;
                let low = reader.u4()? as u64;
                index += 1;
                Constant::Double(f64::from_bits((high << 32) | low))
            }
            7 => Constant::Class(format!("#{}", reader.u2()?)),
            8 => Constant::String(format!("#{}", reader.u2()?)),
            9 => {
                let class = reader.u2()? as usize;
                let name_and_type = reader.u2()? as usize;
                Constant::Fieldref {
                    class: format!("#{class}"),
                    name: format!("#{name_and_type}"),
                    kind: "F".into(),
                }
            }
            10 | 11 => {
                let class = reader.u2()? as usize;
                let name_and_type = reader.u2()? as usize;
                let value = Constant::Methodref {
                    class: format!("#{class}"),
                    name: format!("#{name_and_type}"),
                    kind: if tag == 11 { "I".into() } else { "M".into() },
                };
                if tag == 11 {
                    Constant::InterfaceMethodref {
                        class: match &value {
                            Constant::Methodref { class, .. } => class.clone(),
                            _ => unreachable!(),
                        },
                        name: match &value {
                            Constant::Methodref { name, .. } => name.clone(),
                            _ => unreachable!(),
                        },
                        kind: "I".into(),
                    }
                } else {
                    value
                }
            }
            12 => Constant::NameAndType {
                name: format!("#{}", reader.u2()?),
                kind: format!("#{}", reader.u2()?),
            },
            15 => {
                let kind = reader.u1()?;
                if let Some(info) = &mut exec {
                    info.handles.insert(slot, kind);
                }
                Constant::MethodHandle {
                    reference: reader.u2()? as usize,
                }
            }
            16 => Constant::MethodType(format!("#{}", reader.u2()?)),
            17 | 18 => {
                let bootstrap = reader.u2()? as usize;
                let name_and_type = reader.u2()? as usize;
                Constant::InvokeDynamic {
                    name: format!("#{name_and_type}"),
                    kind: if tag == 17 { "D".into() } else { "I".into() },
                    bootstrap,
                }
            }
            19 | 20 => Constant::Module(format!("#{}", reader.u2()?)),
            other => return Err(Error(format!("constant tag {other} at {index}"))),
        };
        index += 1;
    }

    let access = reader.u2()?;
    if let Some(info) = &mut exec {
        info.access = access;
    }
    let this_class = reader.u2()? as usize;
    let super_class = reader.u2()? as usize;
    let name = class_name(&constants, this_class);
    let super_name = class_name(&constants, super_class);

    let interfaces = reader.u2()? as usize;
    if let Some(info) = &mut exec {
        if interfaces > 256 {
            return Err(Error("interface limit".into()));
        }
        for _ in 0..interfaces {
            info.interfaces.push(reader.u2()? as usize);
        }
    } else {
        reader.skip(interfaces * 2)?;
    }

    let mut fields = Vec::new();
    let field_count = reader.u2()? as usize;
    if limited && field_count > 1024 {
        return Err(Error("class member limit".into()));
    }
    for _ in 0..field_count {
        fields.push(read_member(
            &mut reader,
            &constants,
            exec.as_deref_mut(),
            false,
            fields.len(),
            None,
        )?);
    }

    let mut methods = Vec::new();
    let method_count = reader.u2()? as usize;
    if limited && method_count > 1024 {
        return Err(Error("class member limit".into()));
    }
    for _ in 0..method_count {
        methods.push(read_member(
            &mut reader,
            &constants,
            exec.as_deref_mut(),
            true,
            methods.len(),
            annotations.as_deref_mut(),
        )?);
    }

    // Static scans can opt in to class and method annotation metadata.
    let mut bootstraps = Vec::new();
    let attribute_count = reader.u2()? as usize;
    for _ in 0..attribute_count {
        let name_index = reader.u2()? as usize;
        let length = reader.u4()? as usize;
        let body = reader.take(length)?;
        if let Some(a) = annotations.as_deref_mut().filter(|_| matches!(constants.get(name_index), Some(Constant::Utf8(s))
                if matches!(s.as_str(),"RuntimeInvisibleAnnotations" | "RuntimeVisibleAnnotations")))
        {
            a.class.extend(read_annotations(body, &constants, &mut a.budget)?);
        }
        let is_bootstrap = matches!(
            constants.get(name_index),
            Some(Constant::Utf8(text)) if text == "BootstrapMethods"
        );
        if !is_bootstrap {
            continue;
        }
        let mut inner = Reader { bytes: body, at: 0 };
        let count = inner.u2()? as usize;
        for _ in 0..count {
            let method = inner.u2()? as usize;
            let argument_count = inner.u2()? as usize;
            let mut arguments = Vec::with_capacity(argument_count);
            for _ in 0..argument_count {
                arguments.push(inner.u2()? as usize);
            }
            bootstraps.push(Bootstrap { method, arguments });
        }
    }

    if exec.is_some() && (reader.at != bytes.len() || name.is_empty()) {
        return Err(Error("invalid executable class".into()));
    }
    Ok(ClassFile {
        name,
        super_name,
        constants,
        fields,
        methods,
        bootstraps,
    })
}

pub fn class_name(constants: &[Constant], index: usize) -> String {
    match constants.get(index) {
        Some(Constant::Class(reference)) => {
            let inner: usize = reference.trim_start_matches('#').parse().unwrap_or(0);
            match constants.get(inner) {
                Some(Constant::Utf8(text)) => text.clone(),
                _ => String::new(),
            }
        }
        _ => String::new(),
    }
}

fn read_member(
    reader: &mut Reader<'_>,
    constants: &[Constant],
    mut exec: Option<&mut Execution>,
    method: bool,
    index: usize,
    mut annotations: Option<&mut Annotations>,
) -> Result<Member, Error> {
    let access = reader.u2()?;
    let name_index = reader.u2()? as usize;
    let descriptor_index = reader.u2()? as usize;
    let attribute_count = reader.u2()? as usize;
    let mut code = None;
    for _ in 0..attribute_count {
        let name_index = reader.u2()? as usize;
        let length = reader.u4()? as usize;
        let body = reader.take(length)?;
        if let Some(a) = annotations.as_deref_mut().filter(|_| matches!(constants.get(name_index), Some(Constant::Utf8(s))
                if matches!(s.as_str(),"RuntimeInvisibleAnnotations" | "RuntimeVisibleAnnotations")))
        {
            a.methods.entry(index).or_default().extend(read_annotations(body, constants, &mut a.budget)?);
        }
        let is_code =
            matches!(constants.get(name_index), Some(Constant::Utf8(text)) if text == "Code");
        if let Some(info) = &mut exec {
            if !method
                && matches!(constants.get(name_index), Some(Constant::Utf8(s)) if s == "ConstantValue")
            {
                let value = u16::from_be_bytes(
                    body.try_into()
                        .map_err(|_| Error("invalid ConstantValue".into()))?,
                );
                info.initializers.insert(index, usize::from(value));
            }
            if is_code && (!method || code.is_some()) {
                return Err(Error("invalid Code attribute".into()));
            }
        }
        if is_code {
            let mut inner = Reader { bytes: body, at: 0 };
            let max_stack = inner.u2()?;
            let max_locals = inner.u2()?;
            let code_length = inner.u4()? as usize;
            let bytes = inner.take(code_length)?.to_vec();
            if let Some(info) = &mut exec {
                let count = inner.u2()?;
                if count > 1024 || code_length == 0 || code_length > 65535 {
                    return Err(Error("method size limit".into()));
                }
                for _ in 0..count {
                    info.handlers.entry(index).or_default().push(Handler {
                        start: inner.u2()?,
                        end: inner.u2()?,
                        target: inner.u2()?,
                        catch: inner.u2()?,
                    });
                }
                for _ in 0..inner.u2()? {
                    inner.u2()?;
                    let n = inner.u4()? as usize;
                    inner.skip(n)?;
                }
                if inner.at != body.len() {
                    return Err(Error("invalid Code length".into()));
                }
            }
            code = Some(Code {
                max_stack,
                max_locals,
                bytes,
            });
        }
    }
    Ok(Member {
        access,
        name: utf8(constants, name_index),
        descriptor: utf8(constants, descriptor_index),
        code,
    })
}

pub fn utf8(constants: &[Constant], index: usize) -> String {
    match constants.get(index) {
        Some(Constant::Utf8(text)) => text.clone(),
        _ => String::new(),
    }
}

/// Resolve a `CONSTANT_MethodType` entry to its method descriptor.
pub fn method_type(constants: &[Constant], index: usize) -> Option<String> {
    let reference = match constants.get(index)? {
        Constant::MethodType(reference) => reference,
        _ => return None,
    };
    let inner: usize = reference.trim_start_matches('#').parse().ok()?;
    Some(utf8(constants, inner)).filter(|descriptor| !descriptor.is_empty())
}

impl ClassFile {
    pub fn method(&self, name: &str) -> Option<&Member> {
        self.methods.iter().find(|member| member.name == name)
    }
}

/// Resolve a constant-pool entry to (class, name, descriptor) for a method call.
pub fn method_ref(constants: &[Constant], index: usize) -> Option<(String, String, String)> {
    let reference = match constants.get(index)? {
        Constant::Methodref { class, name, .. }
        | Constant::InterfaceMethodref { class, name, .. } => (class.clone(), name.clone()),
        _ => return None,
    };
    let class_index: usize = reference.0.trim_start_matches('#').parse().ok()?;
    let nat_index: usize = reference.1.trim_start_matches('#').parse().ok()?;
    let class = class_name(constants, class_index);
    let (name, descriptor) = match constants.get(nat_index)? {
        Constant::NameAndType { name, kind } => {
            let name_index: usize = name.trim_start_matches('#').parse().ok()?;
            let kind_index: usize = kind.trim_start_matches('#').parse().ok()?;
            (utf8(constants, name_index), utf8(constants, kind_index))
        }
        _ => return None,
    };
    Some((class, name, descriptor))
}

/// Resolve a field reference to (class, name, descriptor).
pub fn field_ref(constants: &[Constant], index: usize) -> Option<(String, String, String)> {
    let (class, name_and_type) = match constants.get(index)? {
        Constant::Fieldref { class, name, .. } => (class.clone(), name.clone()),
        _ => return None,
    };
    let class_index: usize = class.trim_start_matches('#').parse().ok()?;
    let nat_index: usize = name_and_type.trim_start_matches('#').parse().ok()?;
    let class = class_name(constants, class_index);
    let (name, descriptor) = match constants.get(nat_index)? {
        Constant::NameAndType { name, kind } => {
            let name_index: usize = name.trim_start_matches('#').parse().ok()?;
            let kind_index: usize = kind.trim_start_matches('#').parse().ok()?;
            (utf8(constants, name_index), utf8(constants, kind_index))
        }
        _ => return None,
    };
    Some((class, name, descriptor))
}

/// The `Utf8` value behind an `ldc` index, when it is a string constant.
pub fn string_constant(constants: &[Constant], index: usize) -> Option<String> {
    match constants.get(index)? {
        Constant::String(reference) => {
            let inner: usize = reference.trim_start_matches('#').parse().ok()?;
            match constants.get(inner)? {
                Constant::Utf8(text) => Some(text.clone()),
                _ => None,
            }
        }
        Constant::Utf8(text) => Some(text.clone()),
        _ => None,
    }
}

/// Split a method descriptor into parameter types and a return type.
pub fn descriptor_types(descriptor: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes: Vec<char> = descriptor.chars().collect();
    let mut at = 0;
    while at < bytes.len() {
        let c = bytes[at];
        if c == '(' || c == ')' {
            at += 1;
            continue;
        }
        if c == '[' {
            let start = at;
            while at < bytes.len() && bytes[at] == '[' {
                at += 1;
            }
            if at < bytes.len() {
                if bytes[at] == 'L' {
                    while at < bytes.len() && bytes[at] != ';' {
                        at += 1;
                    }
                }
                at += 1;
            }
            out.push(bytes[start..at.min(bytes.len())].iter().collect());
            continue;
        }
        if c == 'L' {
            let start = at;
            while at < bytes.len() && bytes[at] != ';' {
                at += 1;
            }
            at += 1;
            out.push(bytes[start..at.min(bytes.len())].iter().collect());
            continue;
        }
        out.push(c.to_string());
        at += 1;
    }
    out
}

/// A quick index of the class names a file mentions, for reporting.
pub fn class_names(constants: &[Constant]) -> HashMap<String, usize> {
    let mut out = HashMap::new();
    for constant in constants {
        if let Constant::Class(reference) = constant {
            let index: usize = reference.trim_start_matches('#').parse().unwrap_or(0);
            let name = class_name(constants, index);
            if !name.is_empty() {
                *out.entry(name).or_insert(0) += 1;
            }
        }
    }
    out
}
