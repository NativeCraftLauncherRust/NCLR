use super::{
    Bindings, Error, Lambda, Method, Result, Signature,
    Value::{self, *},
    Vm,
    class::Class,
    ir::{Body, Op},
    math, standard,
};
use hzr_bytecode::classfile::{self as cf, Constant};

impl Vm {
    pub fn call_static(
        &mut self,
        host: &mut dyn Bindings,
        m: &Method,
        args: &[Value],
    ) -> Result<Value> {
        self.invoke(host, 6, m, None, args)
    }
    pub fn construct(
        &mut self,
        host: &mut dyn Bindings,
        class: &str,
        desc: &str,
        args: &[Value],
    ) -> Result<Value> {
        self.invoke(host, 8, &Method::new(class, "<init>", desc), None, args)
    }
    pub fn call(
        &mut self,
        host: &mut dyn Bindings,
        receiver: Value,
        m: &Method,
        args: &[Value],
    ) -> Result<Value> {
        self.invoke(host, 5, m, Some(receiver), args)
    }
    pub fn apply(
        &mut self,
        host: &mut dyn Bindings,
        lambda: Value,
        args: &[Value],
    ) -> Result<Value> {
        let obj = self.obj(lambda)?;
        let fun = obj.lambda.clone().ok_or("not a lambda")?;
        let instantiated = Signature::parse(&fun.instantiated)?;
        if args.len() != instantiated.args.len() {
            return Err("lambda arity".into());
        }
        let captured = obj.elements.len();
        let mut values = obj.elements.clone();
        values.extend_from_slice(args);
        let (receiver, offset) = match fun.kind {
            6 | 8 => (None, 0),
            5 | 7 | 9 => (Some(*values.first().ok_or("missing method receiver")?), 1),
            _ => return Err("unsupported lambda handle".into()),
        };
        let sig = fun.target.signature()?;
        if values.len() != sig.args.len() + offset {
            return Err("lambda target arity".into());
        }
        for (idx, &ty) in sig.args.iter().enumerate() {
            let pos = idx + offset;
            // Captures are already expressed in the implementation's types.
            let source = pos
                .checked_sub(captured)
                .map(|i| instantiated.args[i])
                .unwrap_or(ty);
            values[pos] = self.adapt(values[pos], source, ty)?;
        }
        let value = self.invoke(host, fun.kind, &fun.target, receiver, &values[offset..])?;
        // A Consumer can discard a non-void result. A constructor's descriptor
        // ends with V, but its method handle supplies the new object.
        if instantiated.ret == "V" {
            return Ok(Void);
        }
        if fun.kind == 8 {
            return Ok(value);
        }
        self.adapt(value, sig.ret, instantiated.ret)
    }
    fn adapt(&mut self, v: Value, source: &str, ty: &str) -> Result<Value> {
        if v.matches(ty) {
            return Ok(v);
        }
        if ty.starts_with('L') {
            // Z/B/S/C/I all use the same operand-stack representation.
            let class = match (source, v) {
                ("Z", I(_)) => "java/lang/Boolean",
                ("B", I(_)) => "java/lang/Byte",
                ("S", I(_)) => "java/lang/Short",
                ("C", I(_)) => "java/lang/Character",
                (_, I(_)) => "java/lang/Integer",
                (_, F(_)) => "java/lang/Float",
                (_, J(_)) => "java/lang/Long",
                (_, D(_)) => "java/lang/Double",
                _ => return Err("expected boxed value".into()),
            };
            return standard::box_primitive(self, class, v);
        }
        let primitive = match v {
            Ref(_) => self
                .obj(v)?
                .get("#value")
                .ok_or("expected primitive wrapper")?,
            Null => return Err(self.exception("java/lang/NullPointerException")),
            _ => v,
        };
        if primitive.matches(ty) {
            return Ok(primitive);
        }
        match (primitive, ty) {
            (I(n), "J") => Ok(J(i64::from(n))),
            (I(n), "F") => Ok(F(n as f32)),
            (I(n), "D") => Ok(D(f64::from(n))),
            (J(n), "F") => Ok(F(n as f32)),
            (J(n), "D") => Ok(D(n as f64)),
            (F(n), "D") => Ok(D(f64::from(n))),
            _ => Err("incompatible lambda type".into()),
        }
    }
    fn enter(&mut self) -> Result<()> {
        self.charge(4)?;
        if self.depth >= self.limits.depth.min(64) {
            return Err("call depth exceeded".into());
        }
        self.depth += 1;
        Ok(())
    }
    fn invoke(
        &mut self,
        host: &mut dyn Bindings,
        kind: u8,
        m: &Method,
        receiver: Option<Value>,
        args: &[Value],
    ) -> Result<Value> {
        self.enter()?;
        let result = self.dispatch(host, kind, m, receiver, args);
        self.depth -= 1;
        result
    }
    fn dispatch(
        &mut self,
        host: &mut dyn Bindings,
        kind: u8,
        m: &Method,
        receiver: Option<Value>,
        args: &[Value],
    ) -> Result<Value> {
        let sig = m.signature()?;
        if args.len() != sig.args.len() || args.iter().zip(&sig.args).any(|(v, d)| !v.matches(d)) {
            return Err(Error::new(format!("wrong arguments {m:?}")));
        }
        if let Some(Null) = receiver {
            return Err(self.exception("java/lang/NullPointerException"));
        }
        if kind == 8 {
            if m.name != "<init>" || sig.ret != "V" {
                return Err("bad constructor".into());
            }
            self.initialize(host, &m.owner)?;
            let obj = self.alloc(&m.owner)?;
            self.invoke(host, 7, m, Some(obj), args)?;
            return Ok(obj);
        }
        if let Some(obj) = receiver
            && matches!(kind, 5 | 9)
            && let Some(lambda) = &self.obj(obj)?.lambda
            && lambda.name == m.name
        {
            if lambda.sam != m.desc {
                return Err("lambda SAM descriptor mismatch".into());
            }
            return self.apply(host, obj, args);
        }
        let mut target = m.clone();
        if matches!(kind, 5 | 9) {
            let actual = self.kind(receiver.ok_or("missing receiver")?)?;
            if self.classes.contains(actual) {
                target.owner = actual.to_owned();
            }
        }
        if kind == 6
            && let Some(v) = host.call_guest(self, &target, receiver, args)?
        {
            if !v.matches(sig.ret) {
                return Err(Error::new(format!("native return mismatch {target:?}")));
            }
            return Ok(v);
        }
        let mut native_parent = None;
        let mut count = 0;
        while let Some(cl) = self.classes.loaded.get(&target.owner).cloned() {
            count += 1;
            if count > 64 {
                return Err("inheritance depth".into());
            }
            if cl.index(&target).is_some()
                && self
                    .classes
                    .is_overlay_unmodified(&target.owner, &target.name, &target.desc)
            {
                native_parent = None;
                break;
            }
            if let Some(index) = cl.index(&target) {
                let method = &cl.file.methods[index];
                if method.access & 0x400 != 0 {
                    break;
                }
                if (method.access & 8 != 0) != (kind == 6) {
                    return Err("bad invocation kind".into());
                }
                if kind == 6 {
                    self.initialize(host, &target.owner)?;
                }
                let v = self.run(host, &cl, &target, cl.body(index)?, receiver, args)?;
                if !v.matches(sig.ret) {
                    return Err(Error::new(format!("bad return type {target:?}")));
                }
                return Ok(v);
            }
            if target.name == "<init>" {
                return Err(Error::new(format!("missing constructor {target:?}")));
            }
            target.owner = cl.file.super_name.clone();
            native_parent = Some(target.clone());
        }
        // A default interface method may not occur in the class chain.
        if (kind == 9 || kind == 5)
            && self.classes.contains(&m.owner)
            && target.owner != m.owner
            && self
                .classes
                .file(&m.owner)
                .is_some_and(|file| file.access & 0x0200 != 0)
        {
            return self.invoke(host, 7, m, receiver, args);
        }
        let external = if self.classes.contains(&m.owner) {
            native_parent.as_ref().unwrap_or(m)
        } else {
            m
        };
        let value = if let Some(v) = standard::call(self, host, external, receiver, args)? {
            v
        } else if let Some(v) = host.call(self, external, receiver, args)? {
            v
        } else {
            return Err(Error::new(format!(
                "unbound {}.{}{}",
                external.owner, external.name, external.desc
            )));
        };
        if !value.matches(sig.ret) {
            return Err(Error::new(format!("native return mismatch {external:?}")));
        }
        Ok(value)
    }

    pub fn initialize(&mut self, host: &mut dyn Bindings, name: &str) -> Result<()> {
        if self.failed.contains(name) {
            return Err(Error::new(format!("failed initializer {name}")));
        }
        let Some(cl) = self.classes.loaded.get(name).cloned() else {
            return Ok(());
        };
        if self.started.contains(name) {
            return Ok(());
        }
        self.enter()?;
        self.started.insert(name.into());
        let result = self.init_class(host, &cl);
        self.depth -= 1;
        if result.is_err() {
            self.failed.insert(name.into());
        }
        result
    }
    fn init_class(&mut self, host: &mut dyn Bindings, cl: &Class) -> Result<()> {
        let name = &cl.file.name;
        for (&index, &constant) in &cl.info.initializers {
            let field = &cl.file.fields[index];
            if field.access & 8 != 0 {
                let v = self.constant(cl, constant)?;
                self.put_static(Method::new(name, &field.name, &field.descriptor), v)?;
            }
        }
        self.initialize(host, &cl.file.super_name)?;
        let m = Method::new(name, "<clinit>", "()V");
        if let Some(i) = cl.index(&m) {
            self.run(host, cl, &m, cl.body(i)?, None, &[])?;
        }
        Ok(())
    }
    fn constant(&mut self, cl: &Class, index: usize) -> Result<Value> {
        let cp = &cl.file.constants;
        Ok(match cp.get(index).ok_or("invalid ldc")? {
            Constant::Integer(v) => I(*v),
            Constant::Float(v) => F(*v),
            Constant::Long(v) => J(*v),
            Constant::Double(v) => D(*v),
            Constant::String(_) => self.intern(
                "java/lang/String",
                &cf::string_constant(cp, index).ok_or("missing string")?,
            )?,
            Constant::Class(_) => self.intern("java/lang/Class", &cl.class(index)?)?,
            _ => return Err("unsupported constant".into()),
        })
    }
    fn put_static(&mut self, field: Method, v: Value) -> Result<()> {
        if !v.matches(&field.desc) {
            return Err("invalid static value".into());
        }
        if !self.statics.contains_key(&field) {
            self.reserve(field.owner.len() + field.name.len() + field.desc.len() + 96)?;
        }
        self.statics.insert(field, v);
        Ok(())
    }
    fn static_owner(&self, field: &Method) -> Result<Method> {
        let mut target = field.clone();
        for _ in 0..64 {
            let Some(cl) = self.classes.loaded.get(&target.owner) else {
                return Ok(target);
            };
            if cl
                .file
                .fields
                .iter()
                .any(|f| f.access & 8 != 0 && f.name == field.name && f.descriptor == field.desc)
            {
                return Ok(target);
            }
            target.owner = cl.file.super_name.clone();
        }
        Err("static inheritance depth".into())
    }
    pub fn field(&mut self, host: &mut dyn Bindings, field: &Method) -> Result<Value> {
        let field = &self.static_owner(field)?;
        self.initialize(host, &field.owner)?;
        if let Some(v) = self.statics.get(field) {
            return Ok(*v);
        }
        if let Some(cl) = self.classes.loaded.get(&field.owner) {
            if cl
                .file
                .fields
                .iter()
                .any(|f| f.access & 8 != 0 && f.name == field.name && f.descriptor == field.desc)
            {
                return Value::default_for(&field.desc);
            }
        } else {
            let value = match (field.owner.as_str(), field.name.as_str()) {
                ("java/util/Locale", _) => {
                    let name = match field.name.as_str() {
                        "US" => "en_US",
                        "UK" => "en_GB",
                        "CANADA" => "en_CA",
                        "CANADA_FRENCH" => "fr_CA",
                        "FRANCE" => "fr_FR",
                        "GERMANY" => "de_DE",
                        "JAPAN" => "ja_JP",
                        "CHINA" | "PRC" | "SIMPLIFIED_CHINESE" => "zh_CN",
                        "TAIWAN" | "TRADITIONAL_CHINESE" => "zh_TW",
                        "KOREA" => "ko_KR",
                        "ITALY" => "it_IT",
                        "CHINESE" => "zh",
                        "ENGLISH" => "en",
                        "FRENCH" => "fr",
                        "GERMAN" => "de",
                        "ITALIAN" => "it",
                        "JAPANESE" => "ja",
                        "KOREAN" => "ko",
                        "ROOT" => "",
                        other => other,
                    };
                    Some(self.intern("java/util/Locale", name)?)
                }
                ("java/time/Duration", "ZERO") => {
                    let value = self.alloc("java/time/Duration")?;
                    self.set(value, "#seconds", J(0))?;
                    self.set(value, "#nanos", I(0))?;
                    Some(value)
                }
                ("java/time/Instant", "EPOCH") => {
                    let value = self.alloc("java/time/Instant")?;
                    self.set(value, "#seconds", J(0))?;
                    self.set(value, "#nanos", I(0))?;
                    Some(value)
                }
                ("java/util/Calendar" | "java/util/GregorianCalendar", _) => {
                    let value = match field.name.as_str() {
                        "ERA" => Some(0),
                        "YEAR" => Some(1),
                        "MONTH" => Some(2),
                        "WEEK_OF_YEAR" => Some(3),
                        "WEEK_OF_MONTH" => Some(4),
                        "DATE" | "DAY_OF_MONTH" => Some(5),
                        "DAY_OF_YEAR" => Some(6),
                        "DAY_OF_WEEK" => Some(7),
                        "DAY_OF_WEEK_IN_MONTH" => Some(8),
                        "AM_PM" => Some(9),
                        "HOUR" => Some(10),
                        "HOUR_OF_DAY" => Some(11),
                        "MINUTE" => Some(12),
                        "SECOND" => Some(13),
                        "MILLISECOND" => Some(14),
                        "ZONE_OFFSET" => Some(15),
                        "DST_OFFSET" => Some(16),
                        "FIELD_COUNT" => Some(17),
                        "SUNDAY" => Some(1),
                        "MONDAY" => Some(2),
                        "TUESDAY" => Some(3),
                        "WEDNESDAY" => Some(4),
                        "THURSDAY" => Some(5),
                        "FRIDAY" => Some(6),
                        "SATURDAY" => Some(7),
                        "JANUARY" => Some(0),
                        "FEBRUARY" => Some(1),
                        "MARCH" => Some(2),
                        "APRIL" => Some(3),
                        "MAY" => Some(4),
                        "JUNE" => Some(5),
                        "JULY" => Some(6),
                        "AUGUST" => Some(7),
                        "SEPTEMBER" => Some(8),
                        "OCTOBER" => Some(9),
                        "NOVEMBER" => Some(10),
                        "DECEMBER" => Some(11),
                        "AM" => Some(0),
                        "PM" => Some(1),
                        _ => None,
                    };
                    value.map(I)
                }
                ("java/util/TimeZone", "SHORT") => Some(I(0)),
                ("java/util/TimeZone", "LONG") => Some(I(1)),
                ("java/text/DateFormat" | "java/text/SimpleDateFormat", _) => {
                    let value = match field.name.as_str() {
                        "ERA" => Some(0),
                        "YEAR" => Some(1),
                        "MONTH" => Some(2),
                        "DATE" => Some(3),
                        "HOUR_OF_DAY" => Some(4),
                        "MINUTE" => Some(5),
                        "SECOND" => Some(6),
                        "MILLISECOND" => Some(7),
                        "DAY_OF_WEEK" => Some(8),
                        "DAY_OF_YEAR" => Some(9),
                        "DAY_OF_WEEK_IN_MONTH" => Some(10),
                        "AM_PM" => Some(11),
                        "HOUR" => Some(12),
                        "ZONE_OFFSET" => Some(13),
                        "DST_OFFSET" => Some(14),
                        "FIELD_COUNT" => Some(15),
                        "FULL" => Some(0),
                        "LONG" => Some(1),
                        "MEDIUM" => Some(2),
                        "SHORT" => Some(3),
                        "DEFAULT" => Some(2),
                        _ => None,
                    };
                    value.map(I)
                }
                (
                    "java/text/DateFormat$Field",
                    name,
                ) if matches!(
                    name,
                    "ERA"
                        | "YEAR"
                        | "MONTH"
                        | "DAY_OF_MONTH"
                        | "HOUR_OF_DAY1"
                        | "HOUR_OF_DAY0"
                        | "MINUTE"
                        | "SECOND"
                        | "MILLISECOND"
                        | "DAY_OF_WEEK"
                        | "DAY_OF_YEAR"
                        | "DAY_OF_WEEK_IN_MONTH"
                        | "WEEK_OF_YEAR"
                        | "WEEK_OF_MONTH"
                        | "AM_PM"
                        | "HOUR1"
                        | "HOUR0"
                        | "TIME_ZONE"
                ) => {
                    let (display, calendar_field) = match name {
                        "ERA" => ("era", 0),
                        "YEAR" => ("year", 1),
                        "MONTH" => ("month", 2),
                        "DAY_OF_MONTH" => ("day of month", 5),
                        "HOUR_OF_DAY1" => ("hour of day 1", -1),
                        "HOUR_OF_DAY0" => ("hour of day", 11),
                        "MINUTE" => ("minute", 12),
                        "SECOND" => ("second", 13),
                        "MILLISECOND" => ("millisecond", 14),
                        "DAY_OF_WEEK" => ("day of week", 7),
                        "DAY_OF_YEAR" => ("day of year", 6),
                        "DAY_OF_WEEK_IN_MONTH" => ("day of week in month", 8),
                        "WEEK_OF_YEAR" => ("week of year", 3),
                        "WEEK_OF_MONTH" => ("week of month", 4),
                        "AM_PM" => ("am pm", 9),
                        "HOUR1" => ("hour 1", -1),
                        "HOUR0" => ("hour", 10),
                        _ => ("time zone", -1),
                    };
                    let text = format!("java.text.DateFormat$Field({display})");
                    let value = self.intern("java/text/DateFormat$Field", &text)?;
                    if self.obj(value)?.get("#name").is_none() {
                        let name_value = self.string(display)?;
                        self.set(value, "#name", name_value)?;
                        self.set(value, "#field", I(calendar_field))?;
                    }
                    Some(value)
                }
                ("java/lang/Boolean", "TRUE" | "FALSE") => Some(standard::box_primitive(
                    self,
                    "java/lang/Boolean",
                    I((field.name == "TRUE") as i32),
                )?),
                (
                    "java/nio/file/StandardOpenOption"
                    | "java/nio/file/StandardCopyOption"
                    | "java/nio/file/LinkOption"
                    | "java/nio/file/StandardWatchEventKinds"
                    | "java/nio/file/attribute/PosixFilePermission"
                    | "java/nio/file/FileVisitResult"
                    | "java/nio/file/FileVisitOption"
                    | "java/nio/file/AccessMode"
                    | "java/nio/ByteOrder"
                    | "java/nio/channels/FileChannel$MapMode",
                    _,
                ) => Some(self.intern(&field.owner, &field.name)?),
                ("java/nio/charset/StandardCharsets", _) => {
                    let name = match field.name.as_str() {
                        "UTF_8" => "UTF-8",
                        "ISO_8859_1" => "ISO-8859-1",
                        "US_ASCII" => "US-ASCII",
                        "UTF_16" => "UTF-16",
                        "UTF_16BE" => "UTF-16BE",
                        "UTF_16LE" => "UTF-16LE",
                        _ => field.name.as_str(),
                    };
                    Some(self.intern("java/nio/charset/Charset", name)?)
                }
                ("java/io/File", "separator") => Some(self.string("/")?),
                ("java/io/File", "pathSeparator") => Some(self.string(":")?),
                ("java/lang/System", "out" | "err") => {
                    let stream = self.alloc("java/io/PrintStream")?;
                    let name = self.string(&field.name)?;
                    self.set(stream, "#stream", name)?;
                    Some(stream)
                }
                ("java/lang/System", "in") => Some(self.alloc("java/io/InputStream")?),
                ("java/lang/Integer", "MAX_VALUE") => Some(I(i32::MAX)),
                ("java/lang/Integer", "MIN_VALUE") => Some(I(i32::MIN)),
                ("java/lang/Integer", "SIZE") => Some(I(32)),
                ("java/lang/Integer", "BYTES") => Some(I(4)),
                ("java/lang/Long", "MAX_VALUE") => Some(J(i64::MAX)),
                ("java/lang/Long", "MIN_VALUE") => Some(J(i64::MIN)),
                ("java/lang/Long", "SIZE") => Some(I(64)),
                ("java/lang/Long", "BYTES") => Some(I(8)),
                ("java/lang/Short", "MAX_VALUE") => Some(I(i16::MAX as i32)),
                ("java/lang/Short", "MIN_VALUE") => Some(I(i16::MIN as i32)),
                ("java/lang/Short", "SIZE") => Some(I(16)),
                ("java/lang/Short", "BYTES") => Some(I(2)),
                ("java/lang/Byte", "MAX_VALUE") => Some(I(i8::MAX as i32)),
                ("java/lang/Byte", "MIN_VALUE") => Some(I(i8::MIN as i32)),
                ("java/lang/Byte", "SIZE") => Some(I(8)),
                ("java/lang/Byte", "BYTES") => Some(I(1)),
                ("java/lang/Character", "MAX_VALUE") => Some(I(0xFFFF)),
                ("java/lang/Character", "MIN_VALUE") => Some(I(0)),
                ("java/lang/Character", "MAX_CODE_POINT") => Some(I(0x10FFFF)),
                ("java/lang/Character", "MIN_CODE_POINT") => Some(I(0)),
                ("java/lang/Character", "MIN_SUPPLEMENTARY_CODE_POINT") => Some(I(0x10000)),
                ("java/lang/Character", "MIN_HIGH_SURROGATE") => Some(I(0xD800)),
                ("java/lang/Character", "MAX_HIGH_SURROGATE") => Some(I(0xDBFF)),
                ("java/lang/Character", "MIN_LOW_SURROGATE") => Some(I(0xDC00)),
                ("java/lang/Character", "MAX_LOW_SURROGATE") => Some(I(0xDFFF)),
                ("java/lang/Character", "MIN_SURROGATE") => Some(I(0xD800)),
                ("java/lang/Character", "MAX_SURROGATE") => Some(I(0xDFFF)),
                ("java/lang/Character", "SURROGATE_MIN") => Some(I(0xD800)),
                ("java/lang/Character", "SURROGATE_MAX") => Some(I(0xDFFF)),
                ("java/lang/Character", "SIZE") => Some(I(16)),
                ("java/lang/Character", "BYTES") => Some(I(2)),
                ("java/lang/Double", "MAX_VALUE") => Some(D(f64::MAX)),
                ("java/lang/Double", "MIN_VALUE") => Some(D(f64::MIN_POSITIVE)),
                ("java/lang/Double", "MIN_NORMAL") => Some(D(f64::MIN_POSITIVE)),
                ("java/lang/Double", "POSITIVE_INFINITY") => Some(D(f64::INFINITY)),
                ("java/lang/Double", "NEGATIVE_INFINITY") => Some(D(f64::NEG_INFINITY)),
                ("java/lang/Double", "NaN") => Some(D(f64::NAN)),
                ("java/lang/Double", "MAX_EXPONENT") => Some(I(1023)),
                ("java/lang/Double", "MIN_EXPONENT") => Some(I(-1022)),
                ("java/lang/Double", "SIZE") => Some(I(64)),
                ("java/lang/Double", "BYTES") => Some(I(8)),
                ("java/lang/Float", "MAX_VALUE") => Some(F(f32::MAX)),
                ("java/lang/Float", "MIN_VALUE") => Some(F(f32::MIN_POSITIVE)),
                ("java/lang/Float", "MIN_NORMAL") => Some(F(f32::MIN_POSITIVE)),
                ("java/lang/Float", "POSITIVE_INFINITY") => Some(F(f32::INFINITY)),
                ("java/lang/Float", "NEGATIVE_INFINITY") => Some(F(f32::NEG_INFINITY)),
                ("java/lang/Float", "NaN") => Some(F(f32::NAN)),
                ("java/lang/Float", "MAX_EXPONENT") => Some(I(127)),
                ("java/lang/Float", "MIN_EXPONENT") => Some(I(-126)),
                ("java/lang/Float", "SIZE") => Some(I(32)),
                ("java/lang/Float", "BYTES") => Some(I(4)),
                ("java/lang/Integer", "TYPE") => Some(self.intern("java/lang/Class", "int")?),
                ("java/lang/Long", "TYPE") => Some(self.intern("java/lang/Class", "long")?),
                ("java/lang/Short", "TYPE") => Some(self.intern("java/lang/Class", "short")?),
                ("java/lang/Byte", "TYPE") => Some(self.intern("java/lang/Class", "byte")?),
                ("java/lang/Character", "TYPE") => Some(self.intern("java/lang/Class", "char")?),
                ("java/lang/Boolean", "TYPE") => Some(self.intern("java/lang/Class", "boolean")?),
                ("java/lang/Float", "TYPE") => Some(self.intern("java/lang/Class", "float")?),
                ("java/lang/Double", "TYPE") => Some(self.intern("java/lang/Class", "double")?),
                ("java/lang/Void", "TYPE") => Some(self.intern("java/lang/Class", "void")?),
                ("java/lang/Math", "PI") => Some(D(std::f64::consts::PI)),
                ("java/lang/Math", "E") => Some(D(std::f64::consts::E)),
                ("java/util/regex/Pattern", "UNIX_LINES") => Some(I(1)),
                ("java/util/regex/Pattern", "CASE_INSENSITIVE") => Some(I(2)),
                ("java/util/regex/Pattern", "COMMENTS") => Some(I(4)),
                ("java/util/regex/Pattern", "MULTILINE") => Some(I(8)),
                ("java/util/regex/Pattern", "LITERAL") => Some(I(16)),
                ("java/util/regex/Pattern", "DOTALL") => Some(I(32)),
                ("java/util/regex/Pattern", "UNICODE_CASE") => Some(I(64)),
                ("java/util/regex/Pattern", "CANON_EQ") => Some(I(128)),
                ("java/util/regex/Pattern", "UNICODE_CHARACTER_CLASS") => Some(I(256)),
                ("java/lang/Thread$State", _) => Some(self.intern("java/lang/Thread$State", &field.name)?),
                ("java/math/RoundingMode", _) => Some(self.intern("java/math/RoundingMode", &field.name)?),
                ("java/util/concurrent/TimeUnit", _) => Some(self.intern("java/util/concurrent/TimeUnit", &field.name)?),
                ("java/util/Collections", "EMPTY_LIST" | "EMPTY_SET" | "EMPTY_MAP") => {
                    let class = match field.name.as_str() {
                        "EMPTY_LIST" => "java/util/List",
                        "EMPTY_SET" => "java/util/Set",
                        _ => "java/util/Map",
                    };
                    let value = self.alloc(class)?;
                    self.set(value, "#immutable", I(1))?;
                    Some(value)
                }
                ("java/util/zip/Deflater", _) => match field.name.as_str() {
                    "DEFLATED" => Some(I(8)),
                    "NO_COMPRESSION" => Some(I(0)),
                    "BEST_SPEED" => Some(I(1)),
                    "BEST_COMPRESSION" => Some(I(9)),
                    "DEFAULT_COMPRESSION" => Some(I(-1)),
                    "DEFAULT_STRATEGY" => Some(I(0)),
                    "FILTERED" => Some(I(1)),
                    "HUFFMAN_ONLY" => Some(I(2)),
                    "FIXED" => Some(I(3)),
                    _ => None,
                },
                ("java/util/zip/Inflater", _) => match field.name.as_str() {
                    "DEFAULT_COMPRESSION" => Some(I(-1)),
                    "FILTERED" => Some(I(1)),
                    "HUFFMAN_ONLY" => Some(I(2)),
                    "FIXED" => Some(I(3)),
                    _ => None,
                },
                ("java/util/zip/ZipEntry" | "java/util/zip/ZipOutputStream", "STORED") => Some(I(0)),
                ("java/util/zip/ZipEntry" | "java/util/zip/ZipOutputStream", "DEFLATED") => Some(I(8)),
                ("java/util/zip/GZIPInputStream", "GZIP_MAGIC") => Some(I(0x8B1F)),
                _ => host.get_static(self, field)?,
            };
            if let Some(v) = value {
                self.put_static(field.clone(), v)?;
                return Ok(v);
            }
        }
        Err(Error::new(format!(
            "unbound field {}.{} {}",
            field.owner, field.name, field.desc
        )))
    }
    fn dynamic(
        &mut self,
        host: &mut dyn Bindings,
        cl: &Class,
        n: usize,
        stack: &mut Vec<Value>,
    ) -> Result<()> {
        let (name, desc, b) = cl.dynamic(n)?;
        let sig = Signature::parse(&desc)?;
        let (_, bootstrap) = cl.handle(b.method)?;
        let start = stack
            .len()
            .checked_sub(sig.args.len())
            .ok_or("dynamic stack")?;
        let args = &stack[start..];
        let value = match (bootstrap.owner.as_str(), bootstrap.name.as_str()) {
            ("java/lang/invoke/LambdaMetafactory", "metafactory" | "altMetafactory") => {
                let (kind, target) =
                    cl.handle(*b.arguments.get(1).ok_or("missing lambda handle")?)?;
                let sam = cl.method_type(*b.arguments.first().ok_or("missing SAM lambda type")?)?;
                let instantiated = cl.method_type(
                    *b.arguments
                        .get(2)
                        .ok_or("missing instantiated lambda type")?,
                )?;
                let sam_sig = Signature::parse(&sam)?;
                let instantiated_sig = Signature::parse(&instantiated)?;
                if sam_sig.args.len() != instantiated_sig.args.len() {
                    return Err("lambda SAM arity mismatch".into());
                }
                let iface = sig
                    .ret
                    .strip_prefix('L')
                    .and_then(|s| s.strip_suffix(';'))
                    .ok_or("lambda interface")?;
                let lambda = Lambda {
                    name,
                    kind,
                    target: target.clone(),
                    sam,
                    instantiated,
                };
                self.reserve(lambda.heap_bytes())?;
                let obj = self.sequence(iface, args)?;
                self.obj_mut(obj)?.lambda = Some(lambda);
                obj
            }
            ("java/lang/invoke/StringConcatFactory", "makeConcatWithConstants" | "makeConcat") => {
                let mut constants = b.arguments.iter();
                let recipe = if bootstrap.name == "makeConcat" {
                    "\u{1}".repeat(args.len())
                } else {
                    cf::string_constant(
                        &cl.file.constants,
                        *constants.next().ok_or("concat recipe")?,
                    )
                    .ok_or("invalid concat")?
                };
                let mut params = args.iter().zip(&sig.args);
                let mut result = String::new();
                for c in recipe.chars() {
                    match c {
                        '\u{1}' => {
                            let (v, ty) = params.next().ok_or("concat arg")?;
                            match *ty {
                                "Z" => result.push_str(if v.boolean()? { "true" } else { "false" }),
                                "C" => result
                                    .push(char::from_u32(v.int()? as u32).ok_or("char encoding")?),
                                _ => result.push_str(&self.display(*v)?),
                            }
                        }
                        '\u{2}' => {
                            let val =
                                self.constant(cl, *constants.next().ok_or("concat const")?)?;
                            result.push_str(&self.display(val)?);
                        }
                        c => result.push(c),
                    }
                    if result.len() > 65536 {
                        return Err("concat size".into());
                    }
                }
                self.string(&result)?
            }
            ("java/lang/runtime/ObjectMethods", "bootstrap") => {
                let class_name = cl.class(*b.arguments.first().ok_or("missing record class")?)?;
                let names = cf::string_constant(
                    &cl.file.constants,
                    *b.arguments.get(1).ok_or("missing record names")?,
                )
                .ok_or("invalid record names")?;
                let components: Vec<&str> = if names.is_empty() {
                    Vec::new()
                } else {
                    names.split(';').collect()
                };
                let mut getters = Vec::new();
                for index in 0..components.len() {
                    let handle = *b
                        .arguments
                        .get(2 + index)
                        .ok_or("missing record getter")?;
                    let (handle_kind, getter) = cl.handle(handle)?;
                    let getter = if matches!(handle_kind, 1 | 2) {
                        Method::new(
                            &getter.owner,
                            &getter.name,
                            &format!("(){}", getter.desc),
                        )
                    } else {
                        getter.clone()
                    };
                    getters.push((handle_kind, getter));
                }
                let receiver = *args.first().ok_or("missing record receiver")?;
                match name.as_str() {
                    "toString" => {
                        let simple = class_name
                            .rsplit('/')
                            .next()
                            .unwrap_or(&class_name)
                            .rsplit('$')
                            .next()
                            .unwrap_or(&class_name);
                        let mut parts = Vec::new();
                        for (component, (handle_kind, getter)) in components.iter().zip(&getters) {
                            let value = if *handle_kind == 2 {
                                self.call_static(host, getter, &[])?
                            } else {
                                self.call(host, receiver, getter, &[])?
                            };
                            let text = standard::value_to_string(self, host, value)?;
                            parts.push(format!("{component}={text}"));
                        }
                        self.string(&format!("{simple}[{}]", parts.join(", ")))?
                    }
                    "equals" => {
                        let other = *args.get(1).ok_or("missing record argument")?;
                        let equal = if other == Null {
                            false
                        } else if !self.is_instance(host, other, &class_name) {
                            false
                        } else {
                            let mut equal = true;
                            for (handle_kind, getter) in &getters {
                                let left = if *handle_kind == 2 {
                                    self.call_static(host, getter, &[])?
                                } else {
                                    self.call(host, receiver, getter, &[])?
                                };
                                let right = if *handle_kind == 2 {
                                    self.call_static(host, getter, &[])?
                                } else {
                                    self.call(host, other, getter, &[])?
                                };
                                if !standard::equals_value(self, host, left, right)? {
                                    equal = false;
                                    break;
                                }
                            }
                            equal
                        };
                        I(equal as i32)
                    }
                    "hashCode" => {
                        let mut result: i32 = 0;
                        for (handle_kind, getter) in &getters {
                            let value = if *handle_kind == 2 {
                                self.call_static(host, getter, &[])?
                            } else {
                                self.call(host, receiver, getter, &[])?
                            };
                            let hash = standard::hash_value(self, host, value)?;
                            result = result.wrapping_mul(31).wrapping_add(hash);
                        }
                        I(result)
                    }
                    _ => return Err(Error::new(format!("unsupported record method {name}"))),
                }
            }
            ("java/lang/runtime/SwitchBootstraps", "typeSwitch") => {
                let selector = *args.first().ok_or("missing switch selector")?;
                let restart = args
                    .get(1)
                    .and_then(|v| v.int().ok())
                    .unwrap_or(0)
                    .max(0) as usize;
                if selector == Null {
                    return {
                        stack.truncate(start);
                        stack.push(I(-1));
                        Ok(())
                    };
                }
                let mut result = b.arguments.len() as i32;
                for (index, &argument) in b.arguments.iter().enumerate().skip(restart) {
                    let class_name = cl.class(argument)?;
                    if self.is_instance(host, selector, &class_name) {
                        result = index as i32;
                        break;
                    }
                }
                I(result)
            }
            ("java/lang/runtime/SwitchBootstraps", "enumSwitch") => {
                let selector = *args.first().ok_or("missing switch selector")?;
                let restart = args
                    .get(1)
                    .and_then(|v| v.int().ok())
                    .unwrap_or(0)
                    .max(0) as usize;
                let selector_name = if selector == Null {
                    None
                } else {
                    let kind = self.kind(selector)?.to_owned();
                    let method = Method::new(&kind, "name", "()Ljava/lang/String;");
                    match self.call(host, selector, &method, &[]) {
                        Ok(value) => self.text(value).ok().map(str::to_owned),
                        Err(_) => None,
                    }
                };
                if selector == Null {
                    return {
                        stack.truncate(start);
                        stack.push(I(-1));
                        Ok(())
                    };
                }
                let mut result = b.arguments.len() as i32;
                for (index, &argument) in b.arguments.iter().enumerate().skip(restart) {
                    if let Some(label) = cf::string_constant(&cl.file.constants, argument)
                        && selector_name.as_deref() == Some(label.as_str())
                    {
                        result = index as i32;
                        break;
                    }
                }
                I(result)
            }
            _ => return Err(Error::new(format!("unsupported bootstrap {bootstrap:?}"))),
        };
        stack.truncate(start);
        stack.push(value);
        Ok(())
    }
}

struct Frame {
    locals: Vec<Value>,
    stack: Vec<Value>,
    pc: usize,
}
impl Frame {
    fn pop(&mut self) -> Result<Value> {
        self.stack
            .pop()
            .ok_or_else(|| "operand stack underflow".into())
    }
    fn write(&mut self, i: usize, v: Value) -> Result<()> {
        if v.width() == 2 {
            *self.locals.get_mut(i + 1).ok_or("invalid wide slot")? = Void;
        }
        *self.locals.get_mut(i).ok_or("bad local index")? = v;
        Ok(())
    }
    fn args(&mut self, count: usize) -> Result<Vec<Value>> {
        let start = self
            .stack
            .len()
            .checked_sub(count)
            .ok_or("missing arguments")?;
        Ok(self.stack.split_off(start))
    }
}

impl Vm {
    fn run(
        &mut self,
        host: &mut dyn Bindings,
        cl: &Class,
        m: &Method,
        body: &Body,
        receiver: Option<Value>,
        args: &[Value],
    ) -> Result<Value> {
        let mut f = Frame {
            locals: vec![Void; body.locals],
            stack: Vec::with_capacity(body.stack),
            pc: 0,
        };
        let mut index = 0;
        for v in receiver.into_iter().chain(args.iter().copied()) {
            f.write(index, v)?;
            index += v.width();
        }
        loop {
            self.charge(1)?;
            let pc = f.pc;
            let op = *body.ops.get(pc).ok_or("execution fell off method")?;
            f.pc += 1;
            match self.step(host, cl, body, &mut f, op) {
                Ok(None) => {
                    if f.stack.len() > body.stack {
                        return Err("stack overflow".into());
                    }
                }
                Ok(Some(v)) => return Ok(v),
                Err(err) => {
                    if let Some(v) = err.exception
                        && let Some((_, _, to, _)) =
                            body.handlers.iter().find(|(lo, hi, _, catch)| {
                                (*lo..*hi).contains(&pc)
                                    && (*catch == 0
                                        || cl
                                            .class(*catch as usize)
                                            .is_ok_and(|s| self.is_instance(host, v, &s)))
                            })
                    {
                        f.stack.clear();
                        f.stack.push(v);
                        f.pc = *to;
                    } else {
                        return Err(err.at(m, pc));
                    }
                }
            }
        }
    }
    fn step(
        &mut self,
        host: &mut dyn Bindings,
        cl: &Class,
        body: &Body,
        f: &mut Frame,
        op: Op,
    ) -> Result<Option<Value>> {
        let Op { code, arg, extra } = op;
        let n = arg as usize;
        match code {
            0 => (),
            1 => f.stack.push(Null),
            2..=8 => f.stack.push(I(code as i32 - 3)),
            9 | 10 => f.stack.push(J(i64::from(code - 9))),
            11..=13 => f.stack.push(F(f32::from(code - 11))),
            14 | 15 => f.stack.push(D(f64::from(code - 14))),
            0x10 | 0x11 => f.stack.push(I(arg)),
            0x12..=0x14 => f.stack.push(self.constant(cl, n)?),
            0x15..=0x19 => {
                let v = f.locals[n];
                if v == Void {
                    return Err("uninitialized local".into());
                }
                f.stack.push(v);
            }
            0x36..=0x3a => {
                let v = f.pop()?;
                f.write(n, v)?;
            }
            0x2e..=0x35 | 0x4f..=0x56 => {
                let value = if code >= 0x4f { Some(f.pop()?) } else { None };
                let idx = f.pop()?.int()? as usize;
                let array = f.pop()?;
                if array == Null {
                    return Err(self.exception("java/lang/NullPointerException"));
                }
                if !self.kind(array)?.starts_with('[') {
                    return Err("not an array".into());
                }
                if idx >= self.obj(array)?.elements.len() {
                    return Err(self.exception("java/lang/ArrayIndexOutOfBoundsException"));
                }
                if let Some(v) = value {
                    let v = match code {
                        0x54 => I(v.int()? as i8 as i32),
                        0x55 => I(v.int()? as u16 as i32),
                        0x56 => I(v.int()? as i16 as i32),
                        _ => v,
                    };
                    if !v.matches(&self.kind(array)?[1..]) {
                        return Err("array value type".into());
                    }
                    self.obj_mut(array)?.elements[idx] = v;
                } else {
                    f.stack.push(self.obj(array)?.elements[idx]);
                }
            }
            0x57..=0x5f => math::shuffle(&mut f.stack, code)?,
            0x60..=0x83 | 0x85..=0x98 => {
                let b = if matches!(code,0x74..=0x77|0x85..=0x93) {
                    Void
                } else {
                    f.pop()?
                };
                let a = f.pop()?;
                f.stack.push(math::arithmetic(self, code, a, b)?);
            }
            0x84 => f.locals[n] = I(f.locals[n].int()?.wrapping_add(extra as i32)),
            0x99..=0xa6 | 0xc6 | 0xc7 => {
                let b = match code {
                    0x99..=0x9e => I(0),
                    0xc6 | 0xc7 => Null,
                    _ => f.pop()?,
                };
                if math::compare(code, f.pop()?, b)? {
                    f.pc = n;
                }
            }
            0xa7 | 0xc8 => f.pc = n,
            0xa8 | 0xc9 => {
                f.stack.push(I(f.pc as i32));
                f.pc = n;
            }
            0xa9 => {
                let address = f.locals[n].int()?;
                if address < 0 || address as usize >= body.ops.len() {
                    return Err("invalid return address".into());
                }
                f.pc = address as usize;
            }
            0xaa | 0xab => {
                let k = f.pop()?.int()?;
                let cases = &body.cases[extra as usize];
                f.pc = cases
                    .binary_search_by_key(&k, |e| e.0)
                    .map(|i| cases[i].1)
                    .unwrap_or(n);
            }
            0xac..=0xb0 => return Ok(Some(f.pop()?)),
            0xb1 => return Ok(Some(Void)),
            0xb2 => f.stack.push(self.field(host, cl.reference(n)?)?),
            0xb3 => {
                let field = self.static_owner(cl.reference(n)?)?;
                if !self.classes.contains(&field.owner) {
                    return Err("external static field is read-only".into());
                }
                self.initialize(host, &field.owner)?;
                self.put_static(field.clone(), f.pop()?)?;
            }
            0xb4 | 0xb5 => {
                let field = cl.reference(n)?;
                let value = if code == 0xb5 { Some(f.pop()?) } else { None };
                let o = f.pop()?;
                if o == Null {
                    return Err(self.exception("java/lang/NullPointerException"));
                }
                if field.name.starts_with('#') || field.name.is_empty() {
                    return Err("invalid field".into());
                }
                if let Some(v) = value {
                    if !v.matches(&field.desc) {
                        return Err("invalid field type".into());
                    }
                    self.set(o, &field.name, v)?;
                } else {
                    let v = if let Some(val) = self.obj(o)?.get(&field.name) {
                        val
                    } else if self.classes.contains(&field.owner) {
                        Value::default_for(&field.desc)?
                    } else {
                        return Err(Error::new(format!(
                            "unbound instance field {}.{}",
                            field.owner, field.name
                        )));
                    };
                    f.stack.push(v);
                }
            }
            0xb6..=0xb9 => {
                let m = cl.reference(n)?;
                let args = f.args(m.signature()?.args.len())?;
                let r = if code == 0xb8 { None } else { Some(f.pop()?) };
                let kind = match code {
                    0xb6 => 5,
                    0xb7 => 7,
                    0xb8 => 6,
                    _ => 9,
                };
                let v = self.invoke(host, kind, m, r, &args)?;
                if v != Void {
                    f.stack.push(v);
                }
            }
            0xba => self.dynamic(host, cl, n, &mut f.stack)?,
            0xbb => {
                let class = cl.class(n)?;
                self.initialize(host, &class)?;
                f.stack.push(self.alloc(&class)?);
            }
            0xbc | 0xbd | 0xc5 => {
                let desc = match code {
                    0xbc => match n {
                        4 => "[Z",
                        5 => "[C",
                        6 => "[F",
                        7 => "[D",
                        8 => "[B",
                        9 => "[S",
                        10 => "[I",
                        11 => "[J",
                        _ => return Err("invalid primitive array".into()),
                    }
                    .to_owned(),
                    0xbd => {
                        let name = cl.class(n)?;
                        if name.starts_with('[') {
                            format!("[{name}")
                        } else {
                            format!("[L{name};")
                        }
                    }
                    _ => cl.class(n)?,
                };
                let sizes = f.args(if code == 0xc5 { extra as usize } else { 1 })?;
                f.stack.push(self.array(&desc, &sizes)?);
            }
            0xbe => {
                let v = f.pop()?;
                if v == Null {
                    return Err(self.exception("java/lang/NullPointerException"));
                }
                f.stack.push(I(self.obj(v)?.elements.len() as i32));
            }
            0xbf => {
                let o = f.pop()?;
                return Err(if o == Null {
                    self.exception("java/lang/NullPointerException")
                } else {
                    Error::thrown(o, self.kind(o)?)
                });
            }
            0xc2 | 0xc3 => {
                let o = f.pop()?;
                if o == Null {
                    return Err(self.exception("java/lang/NullPointerException"));
                }
            }
            0xc0 | 0xc1 => {
                let v = f.pop()?;
                let target = cl.class(n)?;
                let fits = self.is_instance(host, v, &target);
                if code == 0xc1 {
                    f.stack.push(I(fits as i32));
                } else if fits || v == Null {
                    f.stack.push(v);
                } else {
                    let class = self.kind(v)?.to_owned();
                    let mut failure = self.exception("java/lang/ClassCastException");
                    failure.message.push_str(&format!(" ({class} to {target})"));
                    return Err(failure);
                }
            }
            _ => return Err(Error::new(format!("unsupported operation {code:#x}"))),
        }
        Ok(None)
    }
    fn array(&mut self, desc: &str, sizes: &[Value]) -> Result<Value> {
        let component = desc.strip_prefix('[').ok_or("invalid array descriptor")?;
        let len = sizes[0].int()?;
        if len < 0 {
            return Err(self.exception("java/lang/NegativeArraySizeException"));
        }
        if len > 65536 {
            return Err("array limit".into());
        }
        self.reserve(len as usize * size_of::<Value>())?;
        self.charge(len as u64)?;
        let v = self.alloc(desc)?;
        let mut elements = vec![Value::default_for(component)?; len as usize];
        if sizes.len() > 1 {
            for x in &mut elements {
                *x = self.array(component, &sizes[1..])?;
            }
        }
        self.obj_mut(v)?.elements = elements;
        Ok(v)
    }
}
