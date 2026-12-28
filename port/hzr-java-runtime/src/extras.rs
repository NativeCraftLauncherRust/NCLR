//! Additional JDK surfaces used by mods: time durations, properties, text
//! parsing, encodings, digests, checksums, formatting and method handles.
use super::{
    Bindings, Method, Result,
    Value::{self, *},
    Vm,
};
use crate::standard;

const DURATION: &str = "java/time/Duration";
const PROPERTIES: &str = "java/util/Properties";
const TOKENIZER: &str = "java/util/StringTokenizer";
const SCANNER: &str = "java/util/Scanner";
const BASE64: &str = "java/util/Base64";
const ENCODER: &str = "java/util/Base64$Encoder";
const DECODER: &str = "java/util/Base64$Decoder";
const MESSAGE_DIGEST: &str = "java/security/MessageDigest";
const SECURE_RANDOM: &str = "java/security/SecureRandom";
const CRC32: &str = "java/util/zip/CRC32";
const ADLER32: &str = "java/util/zip/Adler32";
const ENUMERATION: &str = "java/util/Enumeration";
const PATTERN: &str = "java/util/regex/Pattern";

fn text(vm: &mut Vm, value: Value) -> Result<String> {
    if value == Null {
        return Err(vm.exception("java/lang/NullPointerException"));
    }
    vm.text(value).map(str::to_owned)
}

fn bytes(vm: &mut Vm, value: Value) -> Result<Vec<u8>> {
    if value == Null {
        return Err(vm.exception("java/lang/NullPointerException"));
    }
    standard::bytes_of(vm, value)
}

fn byte_array(vm: &mut Vm, data: &[u8]) -> Result<Value> {
    standard::byte_array(vm, data)
}

fn string_array(vm: &mut Vm, items: &[String]) -> Result<Value> {
    let mut values = Vec::with_capacity(items.len());
    for item in items {
        values.push(vm.string(item)?);
    }
    vm.sequence("[Ljava/lang/String;", &values)
}

fn object_array(vm: &mut Vm, items: &[Value]) -> Result<Value> {
    vm.sequence("[Ljava/lang/Object;", items)
}

fn read_all_text(vm: &mut Vm, h: &mut dyn Bindings, source: Value) -> Result<String> {
    if source == Null {
        return Err(vm.exception("java/lang/NullPointerException"));
    }
    let kind = vm.kind(source)?.to_owned();
    if kind == "java/lang/String" {
        return text(vm, source);
    }
    if kind == "java/io/File" {
        let path = vm
            .obj(source)?
            .get("#path")
            .map(|v| vm.text(v).unwrap_or("").to_owned())
            .unwrap_or_default();
        let data = vm
            .fs
            .read(&path)
            .map_err(|_| vm.exception("java/io/IOException"))?
            .ok_or_else(|| vm.exception("java/io/FileNotFoundException"))?;
        return Ok(String::from_utf8_lossy(&data).into_owned());
    }
    if kind == "java/nio/file/Path" {
        let path = vm.text(source)?.to_owned();
        let data = vm
            .fs
            .read(&path)
            .map_err(|_| vm.exception("java/io/IOException"))?
            .ok_or_else(|| vm.exception("java/io/FileNotFoundException"))?;
        return Ok(String::from_utf8_lossy(&data).into_owned());
    }
    if standard::is_a(&kind, "java/io/Reader") {
        if let Some(content) = vm.obj(source)?.get("#content") {
            let value = vm.text(content)?.to_owned();
            let len = value.chars().count() as i32;
            vm.set(source, "#pos", I(len))?;
            return Ok(value);
        }
        let mut out = String::new();
        loop {
            let buffer = vm.sequence("[C", &[I(0); 1024])?;
            let read = vm.call(
                h,
                source,
                &Method::new(&kind, "read", "([C)I"),
                &[buffer],
            )?;
            let count = read.int().unwrap_or(-1);
            if count <= 0 {
                break;
            }
            for item in vm.obj(buffer)?.elements.iter().take(count as usize) {
                if let Some(c) = char::from_u32(item.int()? as u32) {
                    out.push(c);
                }
            }
        }
        return Ok(out);
    }
    if standard::is_a(&kind, "java/io/InputStream") {
        let data = standard::stream_read_all(vm, source)?;
        let raw = standard::bytes_of(vm, data)?;
        return Ok(String::from_utf8_lossy(&raw).into_owned());
    }
    if kind == "java/lang/StringBuilder" || kind == "java/lang/StringBuffer" {
        return Ok(vm.obj(source)?.text.clone());
    }
    Ok(vm.display(source)?)
}

fn write_all_text(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    target: Value,
    data: &str,
) -> Result<()> {
    if target == Null {
        return Err(vm.exception("java/lang/NullPointerException"));
    }
    let kind = vm.kind(target)?.to_owned();
    if kind == "java/io/File" {
        let path = vm
            .obj(target)?
            .get("#path")
            .map(|v| vm.text(v).unwrap_or("").to_owned())
            .unwrap_or_default();
        vm.fs
            .write(&path, data.as_bytes())
            .map_err(|_| vm.exception("java/io/IOException"))?;
        return Ok(());
    }
    if kind == "java/nio/file/Path" {
        let path = vm.text(target)?.to_owned();
        vm.fs
            .write(&path, data.as_bytes())
            .map_err(|_| vm.exception("java/io/IOException"))?;
        return Ok(());
    }
    if kind == "java/io/PrintWriter" || kind == "java/io/PrintStream" {
        return standard::print_write(vm, h, target, data);
    }
    if standard::is_a(&kind, "java/io/Writer")
        || kind == "java/lang/StringBuilder"
        || kind == "java/lang/StringBuffer"
    {
        return standard::writer_append(vm, target, data);
    }
    if standard::is_a(&kind, "java/io/OutputStream") {
        return standard::stream_write(vm, target, data.as_bytes());
    }
    Ok(())
}

fn duration_parts(vm: &Vm, value: Value) -> Result<(i64, i32)> {
    let seconds = vm
        .obj(value)?
        .get("#seconds")
        .map_or(0, |v| v.long().unwrap_or(0));
    let nanos = vm
        .obj(value)?
        .get("#nanos")
        .map_or(0, |v| v.int().unwrap_or(0));
    Ok((seconds, nanos))
}

fn duration_new(vm: &mut Vm, seconds: i64, nanos: i64) -> Result<Value> {
    let seconds = seconds.saturating_add(nanos.div_euclid(1_000_000_000));
    let nanos = nanos.rem_euclid(1_000_000_000);
    let value = vm.alloc(DURATION)?;
    vm.set(value, "#seconds", J(seconds))?;
    vm.set(value, "#nanos", I(nanos as i32))?;
    Ok(value)
}

fn duration_from_nanos(vm: &mut Vm, nanos: i128) -> Result<Value> {
    let seconds = nanos.div_euclid(1_000_000_000);
    let rest = nanos.rem_euclid(1_000_000_000);
    let seconds = i64::try_from(seconds).map_err(|_| vm.exception("java/lang/ArithmeticException"))?;
    duration_new(vm, seconds, rest as i64)
}

fn duration_nanos(vm: &Vm, value: Value) -> Result<i128> {
    let (seconds, nanos) = duration_parts(vm, value)?;
    Ok(i128::from(seconds) * 1_000_000_000 + i128::from(nanos))
}

fn duration_to_string(seconds: i64, nanos: i32) -> String {
    if seconds == 0 && nanos == 0 {
        return "PT0S".into();
    }
    let negative = seconds < 0;
    let (abs_seconds, abs_nanos) = if negative {
        let total = i128::from(seconds) * 1_000_000_000 + i128::from(nanos);
        let abs = -total;
        ((abs / 1_000_000_000) as i64, (abs % 1_000_000_000) as i32)
    } else {
        (seconds, nanos)
    };
    let hours = abs_seconds / 3600;
    let minutes = (abs_seconds % 3600) / 60;
    let secs = abs_seconds % 60;
    let sign = if negative { "-" } else { "" };
    let mut out = String::from("PT");
    if hours != 0 {
        out.push_str(&format!("{sign}{hours}H"));
    }
    if minutes != 0 {
        out.push_str(&format!("{sign}{minutes}M"));
    }
    if secs != 0 || abs_nanos != 0 {
        if abs_nanos == 0 {
            out.push_str(&format!("{sign}{secs}S"));
        } else {
            let mut fraction = format!("{abs_nanos:09}");
            while fraction.ends_with('0') {
                fraction.pop();
            }
            out.push_str(&format!("{sign}{secs}.{fraction}S"));
        }
    }
    out
}

fn parse_duration(vm: &mut Vm, input: &str) -> Result<Value> {
    let mut text = input.trim();
    let mut negative = false;
    if let Some(rest) = text.strip_prefix('-') {
        negative = true;
        text = rest;
    } else if let Some(rest) = text.strip_prefix('+') {
        text = rest;
    }
    let Some(rest) = text.strip_prefix('P') else {
        return Err(vm.exception("java/time/DateTimeException"));
    };
    let mut chars = rest.chars().peekable();
    let mut seconds: i128 = 0;
    let mut nanos: i128 = 0;
    let mut in_time = false;
    let mut any = false;
    while let Some(&c) = chars.peek() {
        if c == 'T' {
            in_time = true;
            chars.next();
            continue;
        }
        let mut number = String::new();
        while let Some(&d) = chars.peek() {
            if d.is_ascii_digit() || d == '.' || d == '-' || d == '+' {
                number.push(d);
                chars.next();
            } else {
                break;
            }
        }
        let Some(unit) = chars.next() else {
            return Err(vm.exception("java/time/DateTimeException"));
        };
        if number.is_empty() {
            return Err(vm.exception("java/time/DateTimeException"));
        }
        any = true;
        match unit {
            'D' if !in_time => {
                let days: i128 = number.parse().map_err(|_| vm.exception("java/time/DateTimeException"))?;
                seconds = seconds.saturating_add(days * 86_400);
            }
            'H' if in_time => {
                let hours: i128 = number.parse().map_err(|_| vm.exception("java/time/DateTimeException"))?;
                seconds = seconds.saturating_add(hours * 3600);
            }
            'M' if in_time => {
                let minutes: i128 = number.parse().map_err(|_| vm.exception("java/time/DateTimeException"))?;
                seconds = seconds.saturating_add(minutes * 60);
            }
            'S' if in_time => {
                let value: f64 = number.parse().map_err(|_| vm.exception("java/time/DateTimeException"))?;
                let whole = value.trunc() as i128;
                let frac = ((value.fract().abs()) * 1_000_000_000.0).round() as i128;
                seconds = seconds.saturating_add(whole);
                nanos = nanos.saturating_add(frac);
            }
            _ => return Err(vm.exception("java/time/DateTimeException")),
        }
    }
    if !any {
        return Err(vm.exception("java/time/DateTimeException"));
    }
    let total = seconds * 1_000_000_000 + nanos;
    let total = if negative { -total } else { total };
    duration_from_nanos(vm, total)
}

fn properties_get(vm: &Vm, props: Value, key: &str) -> Result<Option<Value>> {
    let elements = vm.obj(props)?.elements.clone();
    for pair in elements.chunks_exact(2) {
        if vm.text(pair[0]).ok() == Some(key) {
            return Ok(Some(pair[1]));
        }
    }
    if let Some(defaults) = vm.obj(props)?.get("#defaults") {
        if defaults != Null {
            return properties_get(vm, defaults, key);
        }
    }
    Ok(None)
}

fn properties_set(vm: &mut Vm, props: Value, key: &str, value: Value) -> Result<Value> {
    let mut elements = vm.obj(props)?.elements.clone();
    let mut old = Null;
    if let Some(pos) = elements
        .chunks_exact(2)
        .position(|pair| vm.text(pair[0]).ok() == Some(key))
    {
        old = elements[2 * pos + 1];
        elements[2 * pos + 1] = value;
    } else {
        let key_value = vm.string(key)?;
        elements.extend([key_value, value]);
    }
    vm.obj_mut(props)?.elements = elements;
    Ok(old)
}

fn properties_keys(vm: &Vm, props: Value, out: &mut Vec<String>) -> Result<()> {
    for pair in vm.obj(props)?.elements.chunks_exact(2) {
        if let Ok(key) = vm.text(pair[0]) {
            if !out.iter().any(|existing| existing == key) {
                out.push(key.to_owned());
            }
        }
    }
    if let Some(defaults) = vm.obj(props)?.get("#defaults") {
        if defaults != Null {
            properties_keys(vm, defaults, out)?;
        }
    }
    Ok(())
}

fn parse_properties(input: &str) -> Vec<(String, String)> {
    let mut entries = Vec::new();
    let mut logical = String::new();
    for raw in input.lines() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if logical.is_empty() {
            let trimmed = line.trim_start();
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('!') {
                continue;
            }
        }
        let mut chars = line.chars().peekable();
        let mut current = String::new();
        let mut escaped = false;
        while let Some(c) = chars.next() {
            if escaped {
                current.push('\\');
                current.push(c);
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else {
                current.push(c);
            }
        }
        if escaped {
            logical.push_str(&current);
            continue;
        }
        logical.push_str(&current);
        let line = std::mem::take(&mut logical);
        let mut key = String::new();
        let mut value = String::new();
        let mut chars = line.chars().peekable();
        let mut escaped = false;
        let mut separator = false;
        while let Some(c) = chars.next() {
            if escaped {
                key.push(match c {
                    't' => '\t',
                    'n' => '\n',
                    'r' => '\r',
                    'f' => '\u{000c}',
                    other => other,
                });
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if !separator && (c == '=' || c == ':' || c.is_whitespace()) {
                separator = true;
                if c.is_whitespace() {
                    while let Some(&next) = chars.peek() {
                        if next.is_whitespace() {
                            chars.next();
                        } else {
                            break;
                        }
                    }
                    if matches!(chars.peek(), Some('=' | ':')) {
                        chars.next();
                    }
                }
                while let Some(&next) = chars.peek() {
                    if next.is_whitespace() {
                        chars.next();
                    } else {
                        break;
                    }
                }
            } else if !separator {
                key.push(c);
            } else {
                value.push(c);
            }
        }
        let mut clean = String::new();
        let mut escaped = false;
        for c in value.chars() {
            if escaped {
                clean.push(match c {
                    't' => '\t',
                    'n' => '\n',
                    'r' => '\r',
                    'f' => '\u{000c}',
                    other => other,
                });
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else {
                clean.push(c);
            }
        }
        entries.push((key, clean));
    }
    entries
}

fn escape_property(text: &str, key: bool) -> String {
    let mut out = String::new();
    for (index, c) in text.chars().enumerate() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ' ' if key || index == 0 => out.push_str("\\ "),
            '=' | ':' | '#' | '!' if key => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

fn tokenizer_delims(vm: &Vm, o: Value) -> Result<(String, String, bool, usize)> {
    let text = vm
        .obj(o)?
        .get("#text")
        .map(|v| vm.text(v).unwrap_or("").to_owned())
        .unwrap_or_default();
    let delims = vm
        .obj(o)?
        .get("#delims")
        .map(|v| vm.text(v).unwrap_or("").to_owned())
        .unwrap_or_else(|| " \t\n\r\u{000c}".into());
    let return_delims = vm
        .obj(o)?
        .get("#returnDelims")
        .map(|v| v.boolean().unwrap_or(false))
        .unwrap_or(false);
    let pos = vm
        .obj(o)?
        .get("#pos")
        .map(|v| v.int().unwrap_or(0))
        .unwrap_or(0)
        .max(0) as usize;
    Ok((text, delims, return_delims, pos))
}

fn tokenizer_next(vm: &mut Vm, o: Value) -> Result<Option<String>> {
    let (text, delims, return_delims, pos) = tokenizer_delims(vm, o)?;
    let chars: Vec<char> = text.chars().collect();
    let is_delim = |c: char| delims.contains(c);
    let mut at = pos;
    if at >= chars.len() {
        return Ok(None);
    }
    if return_delims && is_delim(chars[at]) {
        vm.set(o, "#pos", I((at + 1) as i32))?;
        return Ok(Some(chars[at].to_string()));
    }
    while at < chars.len() && is_delim(chars[at]) {
        at += 1;
    }
    if at >= chars.len() {
        vm.set(o, "#pos", I(at as i32))?;
        return Ok(None);
    }
    let start = at;
    while at < chars.len() && !is_delim(chars[at]) {
        at += 1;
    }
    vm.set(o, "#pos", I(at as i32))?;
    Ok(Some(chars[start..at].iter().collect()))
}

fn scanner_delimiter(vm: &mut Vm, o: Value) -> Result<(String, u32)> {
    if let Some(delim) = vm.obj(o)?.get("#delimiter") {
        if delim != Null {
            let kind = vm.kind(delim)?.to_owned();
            if kind == PATTERN {
                let pattern = vm
                    .obj(delim)?
                    .get("#pattern")
                    .map(|v| vm.text(v).unwrap_or("").to_owned())
                    .unwrap_or_default();
                let flags = vm
                    .obj(delim)?
                    .get("#flags")
                    .map(|v| v.int().unwrap_or(0))
                    .unwrap_or(0);
                return Ok((pattern, flags as u32));
            }
            return Ok((vm.text(delim)?.to_owned(), 0));
        }
    }
    Ok(("\\s+".into(), 0))
}

fn scanner_skip_delimiter(vm: &mut Vm, o: Value) -> Result<usize> {
    let text = vm
        .obj(o)?
        .get("#text")
        .map(|v| vm.text(v).unwrap_or("").to_owned())
        .unwrap_or_default();
    let chars: Vec<char> = text.chars().collect();
    let mut pos = vm
        .obj(o)?
        .get("#pos")
        .map(|v| v.int().unwrap_or(0))
        .unwrap_or(0)
        .max(0) as usize;
    let (pattern, flags) = scanner_delimiter(vm, o)?;
    let regex = crate::regex::Regex::compile(&pattern, flags)
        .map_err(|_| vm.exception("java/util/regex/PatternSyntaxException"))?;
    if pos < chars.len() {
        let rest: String = chars[pos..].iter().collect();
        if let Some(found) = regex.looking_at(&rest) {
            if found.end > 0 {
                pos += found.end;
            }
        }
    }
    vm.set(o, "#pos", I(pos as i32))?;
    Ok(pos)
}

fn scanner_next_token(vm: &mut Vm, o: Value) -> Result<Option<String>> {
    let pos = scanner_skip_delimiter(vm, o)?;
    let text = vm
        .obj(o)?
        .get("#text")
        .map(|v| vm.text(v).unwrap_or("").to_owned())
        .unwrap_or_default();
    let chars: Vec<char> = text.chars().collect();
    if pos >= chars.len() {
        return Ok(None);
    }
    let (pattern, flags) = scanner_delimiter(vm, o)?;
    let regex = crate::regex::Regex::compile(&pattern, flags)
        .map_err(|_| vm.exception("java/util/regex/PatternSyntaxException"))?;
    let rest: String = chars[pos..].iter().collect();
    let end = regex
        .find(&rest, 0)
        .map(|found| pos + found.start)
        .unwrap_or(chars.len());
    let token: String = chars[pos..end].iter().collect();
    vm.set(o, "#pos", I(end as i32))?;
    Ok(Some(token))
}

fn scanner_peek_token(vm: &mut Vm, o: Value) -> Result<Option<String>> {
    let saved = vm
        .obj(o)?
        .get("#pos")
        .map(|v| v.int().unwrap_or(0))
        .unwrap_or(0);
    let token = scanner_next_token(vm, o)?;
    vm.set(o, "#pos", I(saved))?;
    Ok(token)
}

fn scanner_next_line(vm: &mut Vm, o: Value) -> Result<Option<String>> {
    let text = vm
        .obj(o)?
        .get("#text")
        .map(|v| vm.text(v).unwrap_or("").to_owned())
        .unwrap_or_default();
    let chars: Vec<char> = text.chars().collect();
    let pos = vm
        .obj(o)?
        .get("#pos")
        .map(|v| v.int().unwrap_or(0))
        .unwrap_or(0)
        .max(0) as usize;
    if pos >= chars.len() {
        return Ok(None);
    }
    let mut end = pos;
    while end < chars.len() && chars[end] != '\n' && chars[end] != '\r' {
        end += 1;
    }
    let line: String = chars[pos..end].iter().collect();
    let mut next = end;
    if next < chars.len() {
        if chars[next] == '\r' && next + 1 < chars.len() && chars[next + 1] == '\n' {
            next += 2;
        } else {
            next += 1;
        }
    }
    vm.set(o, "#pos", I(next as i32))?;
    Ok(Some(line))
}

fn parse_scanner_int(vm: &mut Vm, token: &str, radix: u32) -> Result<i32> {
    if !(2..=36).contains(&radix) {
        return Err(vm.exception("java/lang/IllegalArgumentException"));
    }
    i32::from_str_radix(token.trim(), radix).map_err(|_| vm.exception("java/util/InputMismatchException"))
}

fn parse_scanner_long(vm: &mut Vm, token: &str, radix: u32) -> Result<i64> {
    if !(2..=36).contains(&radix) {
        return Err(vm.exception("java/lang/IllegalArgumentException"));
    }
    i64::from_str_radix(token.trim(), radix).map_err(|_| vm.exception("java/util/InputMismatchException"))
}

fn parse_scanner_double(vm: &mut Vm, token: &str) -> Result<f64> {
    token
        .trim()
        .parse::<f64>()
        .map_err(|_| vm.exception("java/util/InputMismatchException"))
}

fn parse_scanner_bool(vm: &mut Vm, token: &str) -> Result<bool> {
    match token.trim().to_ascii_lowercase().as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(vm.exception("java/util/InputMismatchException")),
    }
}

pub fn call(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    m: &Method,
    receiver: Option<Value>,
    a: &[Value],
) -> Result<Option<Value>> {
    let o = receiver.unwrap_or(Null);
    let owner = m.owner.as_str();
    let n = m.name.as_str();
    let d = m.desc.as_str();
    let receiver_kind = if o == Null {
        String::new()
    } else {
        vm.kind(o).unwrap_or("").to_owned()
    };
    let class = if receiver_kind.is_empty() {
        owner
    } else {
        receiver_kind.as_str()
    };
    if receiver_kind == "java/lang/reflect/Proxy" && n != "getClass" {
        if let Some(handler) = vm.obj(o)?.get("#handler") {
            if handler != Null {
                return Ok(Some(proxy_invoke(vm, h, o, handler, m, a)?));
            }
        }
    }
    let v = match (class, n, d, a) {
        (DURATION, "<init>", _, [J(seconds), J(nanos)]) => {
            let value = duration_new(vm, *seconds, *nanos)?;
            vm.obj_mut(o)?.fields = vm.obj(value)?.fields.clone();
            Void
        }
        (DURATION, "ofMillis", _, [J(millis)]) => duration_new(vm, 0, millis.saturating_mul(1_000_000))?,
        (DURATION, "ofNanos", _, [J(nanos)]) => duration_new(vm, 0, *nanos)?,
        (DURATION, "ofSeconds", _, [J(seconds)]) => duration_new(vm, *seconds, 0)?,
        (DURATION, "ofSeconds", _, [J(seconds), J(nanos)]) => duration_new(vm, *seconds, *nanos)?,
        (DURATION, "ofMinutes", _, [J(minutes)]) => duration_new(vm, minutes.saturating_mul(60), 0)?,
        (DURATION, "ofHours", _, [J(hours)]) => duration_new(vm, hours.saturating_mul(3600), 0)?,
        (DURATION, "ofDays", _, [J(days)]) => duration_new(vm, days.saturating_mul(86_400), 0)?,
        (DURATION, "of", _, [other]) => {
            let (seconds, nanos) = duration_parts(vm, *other)?;
            duration_new(vm, seconds, i64::from(nanos))?
        }
        (DURATION, "between", _, [start, end]) => {
            let start = instant_parts(vm, *start)?;
            let end = instant_parts(vm, *end)?;
            let total = (i128::from(end.0) - i128::from(start.0)) * 1_000_000_000
                + i128::from(end.1)
                - i128::from(start.1);
            duration_from_nanos(vm, total)?
        }
        (DURATION, "parse", _, [input]) => {
            let input = text(vm, *input)?;
            parse_duration(vm, &input)?
        }
        (DURATION, "getSeconds", _, []) => J(duration_parts(vm, o)?.0),
        (DURATION, "getNano", _, []) => I(duration_parts(vm, o)?.1),
        (DURATION, "toNanos", _, []) => {
            let nanos = duration_nanos(vm, o)?;
            J(i64::try_from(nanos).map_err(|_| vm.exception("java/lang/ArithmeticException"))?)
        }
        (DURATION, "toMillis", _, []) => {
            let nanos = duration_nanos(vm, o)?;
            J(i64::try_from(nanos / 1_000_000).map_err(|_| vm.exception("java/lang/ArithmeticException"))?)
        }
        (DURATION, "toSeconds", _, []) => J(duration_parts(vm, o)?.0),
        (DURATION, "toMinutes", _, []) => J(duration_parts(vm, o)?.0 / 60),
        (DURATION, "toHours", _, []) => J(duration_parts(vm, o)?.0 / 3600),
        (DURATION, "toDays", _, []) => J(duration_parts(vm, o)?.0 / 86_400),
        (DURATION, "toDaysPart", _, []) => J(duration_parts(vm, o)?.0 / 86_400),
        (DURATION, "toHoursPart", _, []) => J((duration_parts(vm, o)?.0 / 3600) % 24),
        (DURATION, "toMinutesPart", _, []) => J((duration_parts(vm, o)?.0 / 60) % 60),
        (DURATION, "toSecondsPart", _, []) => J(duration_parts(vm, o)?.0 % 60),
        (DURATION, "toMillisPart", _, []) => I(duration_parts(vm, o)?.1 / 1_000_000),
        (DURATION, "toNanosPart", _, []) => I(duration_parts(vm, o)?.1),
        (DURATION, "isZero", _, []) => I((duration_parts(vm, o)? == (0, 0)) as i32),
        (DURATION, "isNegative", _, []) => I((duration_parts(vm, o)?.0 < 0) as i32),
        (DURATION, "negated", _, []) => {
            let (seconds, nanos) = duration_parts(vm, o)?;
            duration_from_nanos(vm, -duration_nanos(vm, o)?)?
        }
        (DURATION, "abs", _, []) => {
            let (seconds, nanos) = duration_parts(vm, o)?;
            if seconds < 0 {
                duration_from_nanos(vm, -duration_nanos(vm, o)?)?
            } else {
                duration_new(vm, seconds, i64::from(nanos))?
            }
        }
        (DURATION, "plus", _, [other]) => {
            let (seconds, nanos) = duration_parts(vm, o)?;
            let (other_seconds, other_nanos) = duration_parts(vm, *other)?;
            duration_new(vm, seconds.saturating_add(other_seconds), i64::from(nanos) + i64::from(other_nanos))?
        }
        (DURATION, "minus", _, [other]) => {
            let (seconds, nanos) = duration_parts(vm, o)?;
            let (other_seconds, other_nanos) = duration_parts(vm, *other)?;
            duration_new(vm, seconds.saturating_sub(other_seconds), i64::from(nanos) - i64::from(other_nanos))?
        }
        (DURATION, "plusSeconds", _, [J(value)]) => {
            let (seconds, nanos) = duration_parts(vm, o)?;
            duration_new(vm, seconds.saturating_add(*value), i64::from(nanos))?
        }
        (DURATION, "minusSeconds", _, [J(value)]) => {
            let (seconds, nanos) = duration_parts(vm, o)?;
            duration_new(vm, seconds.saturating_sub(*value), i64::from(nanos))?
        }
        (DURATION, "plusMillis", _, [J(value)]) => {
            let (seconds, nanos) = duration_parts(vm, o)?;
            duration_new(vm, seconds, i64::from(nanos) + value.saturating_mul(1_000_000))?
        }
        (DURATION, "minusMillis", _, [J(value)]) => {
            let (seconds, nanos) = duration_parts(vm, o)?;
            duration_new(vm, seconds, i64::from(nanos) - value.saturating_mul(1_000_000))?
        }
        (DURATION, "plusNanos", _, [J(value)]) => {
            let (seconds, nanos) = duration_parts(vm, o)?;
            duration_new(vm, seconds, i64::from(nanos) + *value)?
        }
        (DURATION, "minusNanos", _, [J(value)]) => {
            let (seconds, nanos) = duration_parts(vm, o)?;
            duration_new(vm, seconds, i64::from(nanos) - *value)?
        }
        (DURATION, "plusMinutes", _, [J(value)]) => {
            let (seconds, nanos) = duration_parts(vm, o)?;
            duration_new(vm, seconds.saturating_add(value.saturating_mul(60)), i64::from(nanos))?
        }
        (DURATION, "minusMinutes", _, [J(value)]) => {
            let (seconds, nanos) = duration_parts(vm, o)?;
            duration_new(vm, seconds.saturating_sub(value.saturating_mul(60)), i64::from(nanos))?
        }
        (DURATION, "plusHours", _, [J(value)]) => {
            let (seconds, nanos) = duration_parts(vm, o)?;
            duration_new(vm, seconds.saturating_add(value.saturating_mul(3600)), i64::from(nanos))?
        }
        (DURATION, "minusHours", _, [J(value)]) => {
            let (seconds, nanos) = duration_parts(vm, o)?;
            duration_new(vm, seconds.saturating_sub(value.saturating_mul(3600)), i64::from(nanos))?
        }
        (DURATION, "plusDays", _, [J(value)]) => {
            let (seconds, nanos) = duration_parts(vm, o)?;
            duration_new(vm, seconds.saturating_add(value.saturating_mul(86_400)), i64::from(nanos))?
        }
        (DURATION, "minusDays", _, [J(value)]) => {
            let (seconds, nanos) = duration_parts(vm, o)?;
            duration_new(vm, seconds.saturating_sub(value.saturating_mul(86_400)), i64::from(nanos))?
        }
        (DURATION, "multipliedBy", _, [J(value)]) => {
            let total = duration_nanos(vm, o)?.saturating_mul(i128::from(*value));
            duration_from_nanos(vm, total)?
        }
        (DURATION, "dividedBy", _, [J(value)]) => {
            if *value == 0 {
                return Err(vm.exception("java/lang/ArithmeticException"));
            }
            let total = duration_nanos(vm, o)? / i128::from(*value);
            duration_from_nanos(vm, total)?
        }
        (DURATION, "withSeconds", _, [J(value)]) => {
            let (_, nanos) = duration_parts(vm, o)?;
            duration_new(vm, *value, i64::from(nanos))?
        }
        (DURATION, "withNanos", _, [I(value)]) => {
            let (seconds, _) = duration_parts(vm, o)?;
            duration_new(vm, seconds, i64::from(*value))?
        }
        (DURATION, "toString", _, []) => {
            let (seconds, nanos) = duration_parts(vm, o)?;
            vm.string(&duration_to_string(seconds, nanos))?
        }
        (DURATION, "equals", _, [other]) => {
            let equal = *other != Null
                && vm.kind(*other).ok() == Some(DURATION)
                && duration_parts(vm, o)? == duration_parts(vm, *other)?;
            I(equal as i32)
        }
        (DURATION, "compareTo", _, [other]) => {
            let left = duration_parts(vm, o)?;
            let right = duration_parts(vm, *other)?;
            I(left.cmp(&right) as i32)
        }
        (DURATION, "hashCode", _, []) => {
            let (seconds, nanos) = duration_parts(vm, o)?;
            I((seconds as i32 ^ (seconds >> 32) as i32).wrapping_add(51i32.wrapping_mul(nanos)))
        }
        (PROPERTIES, "<init>", _, []) => Void,
        (PROPERTIES, "<init>", _, [defaults]) => {
            vm.set(o, "#defaults", *defaults)?;
            Void
        }
        (PROPERTIES, "setProperty", _, [key, value]) => {
            let key = text(vm, *key)?;
            properties_set(vm, o, &key, *value)?
        }
        (PROPERTIES, "getProperty", _, [key]) => {
            let key = text(vm, *key)?;
            properties_get(vm, o, &key)?.unwrap_or(Null)
        }
        (PROPERTIES, "getProperty", _, [key, default]) => {
            let key = text(vm, *key)?;
            properties_get(vm, o, &key)?.unwrap_or(*default)
        }
        (PROPERTIES, "stringPropertyNames", _, []) => {
            let mut keys = Vec::new();
            properties_keys(vm, o, &mut keys)?;
            let mut values = Vec::new();
            for key in keys {
                if let Some(value) = properties_get(vm, o, &key)? {
                    if vm.kind(value).ok() == Some("java/lang/String") {
                        values.push(vm.string(&key)?);
                    }
                }
            }
            vm.sequence("java/util/HashSet", &values)?
        }
        (PROPERTIES, "propertyNames", _, []) => {
            let mut keys = Vec::new();
            properties_keys(vm, o, &mut keys)?;
            let mut values = Vec::new();
            for key in keys {
                values.push(vm.string(&key)?);
            }
            let enumeration = vm.alloc(ENUMERATION)?;
            let items = object_array(vm, &values)?;
            vm.set(enumeration, "#items", items)?;
            vm.set(enumeration, "#index", I(0))?;
            enumeration
        }
        (PROPERTIES, "load", _, [source]) => {
            let input = read_all_text(vm, h, *source)?;
            let entries = parse_properties(&input);
            let mut elements = vm.obj(o)?.elements.clone();
            for (key, value) in entries {
                let value_value = vm.string(&value)?;
                if let Some(pos) = elements
                    .chunks_exact(2)
                    .position(|pair| vm.text(pair[0]).ok() == Some(key.as_str()))
                {
                    elements[2 * pos + 1] = value_value;
                } else {
                    let key_value = vm.string(&key)?;
                    elements.extend([key_value, value_value]);
                }
            }
            vm.obj_mut(o)?.elements = elements;
            Void
        }
        (PROPERTIES, "store", _, [target, comments]) => {
            let mut out = String::new();
            if *comments != Null {
                let comment = text(vm, *comments)?;
                out.push('#');
                out.push_str(&comment.replace('\n', "\n#"));
                out.push('\n');
            }
            let elements = vm.obj(o)?.elements.clone();
            for pair in elements.chunks_exact(2) {
                let key = vm.text(pair[0]).unwrap_or("").to_owned();
                let value = vm.text(pair[1]).unwrap_or("").to_owned();
                out.push_str(&escape_property(&key, true));
                out.push('=');
                out.push_str(&escape_property(&value, false));
                out.push('\n');
            }
            write_all_text(vm, h, *target, &out)?;
            Void
        }
        (PROPERTIES, "list", _, [target]) => {
            let mut out = String::new();
            out.push_str("-- listing properties --\n");
            let elements = vm.obj(o)?.elements.clone();
            for pair in elements.chunks_exact(2) {
                let key = vm.text(pair[0]).unwrap_or("").to_owned();
                let value = vm.text(pair[1]).unwrap_or("").to_owned();
                out.push_str(&format!("{key}={value}\n"));
            }
            write_all_text(vm, h, *target, &out)?;
            Void
        }
        (PROPERTIES, "clone", _, []) => {
            let copy = vm.alloc(PROPERTIES)?;
            vm.obj_mut(copy)?.elements = vm.obj(o)?.elements.clone();
            if let Some(defaults) = vm.obj(o)?.get("#defaults") {
                vm.set(copy, "#defaults", defaults)?;
            }
            copy
        }
        (ENUMERATION, "hasMoreElements", _, []) => {
            let index = vm.obj(o)?.get("#index").map_or(0, |v| v.int().unwrap_or(0));
            let len = vm
                .obj(o)?
                .get("#items")
                .map(|v| vm.obj(v).map(|x| x.elements.len()).unwrap_or(0))
                .unwrap_or(0);
            I((index < len as i32) as i32)
        }
        (ENUMERATION, "nextElement", _, []) => {
            let index = vm.obj(o)?.get("#index").map_or(0, |v| v.int().unwrap_or(0));
            let items = vm.obj(o)?.get("#items").unwrap_or(Null);
            let value = if items == Null {
                None
            } else {
                vm.obj(items)?.elements.get(index.max(0) as usize).copied()
            };
            match value {
                Some(value) => {
                    vm.set(o, "#index", I(index + 1))?;
                    value
                }
                None => return Err(vm.exception("java/util/NoSuchElementException")),
            }
        }
        (TOKENIZER, "<init>", _, [source]) => {
            vm.set(o, "#text", *source)?;
            let delims = vm.string(" \t\n\r\u{000c}")?;
            vm.set(o, "#delims", delims)?;
            vm.set(o, "#returnDelims", I(0))?;
            vm.set(o, "#pos", I(0))?;
            Void
        }
        (TOKENIZER, "<init>", _, [source, delims]) => {
            vm.set(o, "#text", *source)?;
            vm.set(o, "#delims", *delims)?;
            vm.set(o, "#returnDelims", I(0))?;
            vm.set(o, "#pos", I(0))?;
            Void
        }
        (TOKENIZER, "<init>", _, [source, delims, return_delims]) => {
            vm.set(o, "#text", *source)?;
            vm.set(o, "#delims", *delims)?;
            vm.set(o, "#returnDelims", *return_delims)?;
            vm.set(o, "#pos", I(0))?;
            Void
        }
        (TOKENIZER, "hasMoreTokens" | "hasMoreElements", _, []) => {
            let saved = vm.obj(o)?.get("#pos").map_or(0, |v| v.int().unwrap_or(0));
            let more = tokenizer_next(vm, o)?.is_some();
            vm.set(o, "#pos", I(saved))?;
            I(more as i32)
        }
        (TOKENIZER, "nextToken", _, []) => match tokenizer_next(vm, o)? {
            Some(token) => vm.string(&token)?,
            None => return Err(vm.exception("java/util/NoSuchElementException")),
        },
        (TOKENIZER, "nextToken", _, [delims]) => {
            vm.set(o, "#delims", *delims)?;
            match tokenizer_next(vm, o)? {
                Some(token) => vm.string(&token)?,
                None => return Err(vm.exception("java/util/NoSuchElementException")),
            }
        }
        (TOKENIZER, "nextElement", _, []) => match tokenizer_next(vm, o)? {
            Some(token) => vm.string(&token)?,
            None => return Err(vm.exception("java/util/NoSuchElementException")),
        },
        (TOKENIZER, "countTokens", _, []) => {
            let saved = vm.obj(o)?.get("#pos").map_or(0, |v| v.int().unwrap_or(0));
            let mut count = 0;
            while tokenizer_next(vm, o)?.is_some() {
                count += 1;
            }
            vm.set(o, "#pos", I(saved))?;
            I(count)
        }
        (SCANNER, "<init>", _, [source]) => {
            let input = read_all_text(vm, h, *source)?;
            let value = vm.string(&input)?;
            vm.set(o, "#text", value)?;
            vm.set(o, "#pos", I(0))?;
            vm.set(o, "#closed", I(0))?;
            Void
        }
        (SCANNER, "useDelimiter", _, [pattern]) => {
            let kind = vm.kind(*pattern)?.to_owned();
            if kind == PATTERN {
                vm.set(o, "#delimiter", *pattern)?;
            } else {
                let source = text(vm, *pattern)?;
                let compiled = crate::regex::Regex::compile(&source, 0)
                    .map_err(|_| vm.exception("java/util/regex/PatternSyntaxException"))?;
                let pattern_value = vm.alloc(PATTERN)?;
                let source_value = vm.string(&source)?;
                vm.set(pattern_value, "#pattern", source_value)?;
                vm.set(pattern_value, "#flags", I(compiled.flags() as i32))?;
                vm.set(o, "#delimiter", pattern_value)?;
            }
            o
        }
        (SCANNER, "delimiter", _, []) => {
            let (pattern, flags) = scanner_delimiter(vm, o)?;
            let value = vm.alloc(PATTERN)?;
            let source = vm.string(&pattern)?;
            vm.set(value, "#pattern", source)?;
            vm.set(value, "#flags", I(flags as i32))?;
            value
        }
        (SCANNER, "hasNext", _, []) => {
            let token = scanner_peek_token(vm, o)?;
            I(token.is_some() as i32)
        }
        (SCANNER, "next", _, []) => match scanner_next_token(vm, o)? {
            Some(token) => vm.string(&token)?,
            None => return Err(vm.exception("java/util/NoSuchElementException")),
        },
        (SCANNER, "hasNextLine", _, []) => {
            let text = vm
                .obj(o)?
                .get("#text")
                .map(|v| vm.text(v).unwrap_or("").to_owned())
                .unwrap_or_default();
            let pos = vm.obj(o)?.get("#pos").map_or(0, |v| v.int().unwrap_or(0)).max(0) as usize;
            I((pos < text.chars().count()) as i32)
        }
        (SCANNER, "nextLine", _, []) => match scanner_next_line(vm, o)? {
            Some(line) => vm.string(&line)?,
            None => return Err(vm.exception("java/util/NoSuchElementException")),
        },
        (SCANNER, "hasNextInt", _, []) => {
            let token = scanner_peek_token(vm, o)?;
            I(token.is_some_and(|t| t.trim().parse::<i32>().is_ok()) as i32)
        }
        (SCANNER, "nextInt", _, []) => {
            let token = scanner_next_token(vm, o)?.ok_or_else(|| vm.exception("java/util/NoSuchElementException"))?;
            I(parse_scanner_int(vm, &token, 10)?)
        }
        (SCANNER, "nextInt", _, [I(radix)]) => {
            let token = scanner_next_token(vm, o)?.ok_or_else(|| vm.exception("java/util/NoSuchElementException"))?;
            I(parse_scanner_int(vm, &token, *radix as u32)?)
        }
        (SCANNER, "hasNextLong", _, []) => {
            let token = scanner_peek_token(vm, o)?;
            I(token.is_some_and(|t| t.trim().parse::<i64>().is_ok()) as i32)
        }
        (SCANNER, "nextLong", _, []) => {
            let token = scanner_next_token(vm, o)?.ok_or_else(|| vm.exception("java/util/NoSuchElementException"))?;
            J(parse_scanner_long(vm, &token, 10)?)
        }
        (SCANNER, "hasNextDouble", _, []) => {
            let token = scanner_peek_token(vm, o)?;
            I(token.is_some_and(|t| t.trim().parse::<f64>().is_ok()) as i32)
        }
        (SCANNER, "nextDouble", _, []) => {
            let token = scanner_next_token(vm, o)?.ok_or_else(|| vm.exception("java/util/NoSuchElementException"))?;
            D(parse_scanner_double(vm, &token)?)
        }
        (SCANNER, "hasNextBoolean", _, []) => {
            let token = scanner_peek_token(vm, o)?;
            I(token.is_some_and(|t| matches!(t.trim().to_ascii_lowercase().as_str(), "true" | "false")) as i32)
        }
        (SCANNER, "nextBoolean", _, []) => {
            let token = scanner_next_token(vm, o)?.ok_or_else(|| vm.exception("java/util/NoSuchElementException"))?;
            I(parse_scanner_bool(vm, &token)? as i32)
        }
        (SCANNER, "close", _, []) => {
            vm.set(o, "#closed", I(1))?;
            Void
        }
        (BASE64, "getEncoder", _, []) => base64_encoder(vm, false, false, true, 0, "\n")?,
        (BASE64, "getUrlEncoder", _, []) => base64_encoder(vm, true, false, true, 0, "\n")?,
        (BASE64, "getMimeEncoder", _, []) => base64_encoder(vm, false, true, true, 76, "\r\n")?,
        (BASE64, "getMimeEncoder", _, [I(line), separator]) => {
            let sep = bytes(vm, *separator)?;
            let sep = String::from_utf8_lossy(&sep).into_owned();
            base64_encoder(vm, false, true, true, *line, &sep)?
        }
        (BASE64, "getDecoder", _, []) => base64_decoder(vm, false, false)?,
        (BASE64, "getUrlDecoder", _, []) => base64_decoder(vm, true, false)?,
        (BASE64, "getMimeDecoder", _, []) => base64_decoder(vm, false, true)?,
        (ENCODER, "encode", _, [input]) => {
            let data = bytes(vm, *input)?;
            let encoded = base64_encode_value(vm, o, &data)?;
            byte_array(vm, encoded.as_bytes())?
        }
        (ENCODER, "encodeToString", _, [input]) => {
            let data = bytes(vm, *input)?;
            let encoded = base64_encode_value(vm, o, &data)?;
            vm.string(&encoded)?
        }
        (ENCODER, "encode", _, [input, output]) => {
            let data = bytes(vm, *input)?;
            let encoded = base64_encode_value(vm, o, &data)?;
            let raw = encoded.as_bytes();
            let mut elements = vm.obj(*output)?.elements.clone();
            let count = raw.len().min(elements.len());
            for (index, byte) in raw.iter().take(count).enumerate() {
                elements[index] = I(i32::from(*byte));
            }
            vm.obj_mut(*output)?.elements = elements;
            I(count as i32)
        }
        (ENCODER, "withoutPadding", _, []) => {
            let url = vm.obj(o)?.get("#url").map_or(0, |v| v.int().unwrap_or(0)) != 0;
            let mime = vm.obj(o)?.get("#mime").map_or(0, |v| v.int().unwrap_or(0)) != 0;
            let line = vm.obj(o)?.get("#lineLength").map_or(0, |v| v.int().unwrap_or(0));
            let sep = vm.obj(o)?.get("#lineSeparator").map(|v| vm.text(v).unwrap_or("\n").to_owned()).unwrap_or_else(|| "\n".into());
            base64_encoder(vm, url, mime, false, line, &sep)?
        }
        (ENCODER, "withPadding", _, []) => {
            let url = vm.obj(o)?.get("#url").map_or(0, |v| v.int().unwrap_or(0)) != 0;
            let mime = vm.obj(o)?.get("#mime").map_or(0, |v| v.int().unwrap_or(0)) != 0;
            let line = vm.obj(o)?.get("#lineLength").map_or(0, |v| v.int().unwrap_or(0));
            let sep = vm.obj(o)?.get("#lineSeparator").map(|v| vm.text(v).unwrap_or("\n").to_owned()).unwrap_or_else(|| "\n".into());
            base64_encoder(vm, url, mime, true, line, &sep)?
        }
        (DECODER, "decode", _, [input]) => {
            let raw = if vm.kind(*input).ok() == Some("java/lang/String") {
                text(vm, *input)?.into_bytes()
            } else {
                bytes(vm, *input)?
            };
            let url = vm.obj(o)?.get("#url").map_or(0, |v| v.int().unwrap_or(0)) != 0;
            let mime = vm.obj(o)?.get("#mime").map_or(0, |v| v.int().unwrap_or(0)) != 0;
            let decoded = base64_decode(vm, &raw, url, mime)?;
            byte_array(vm, &decoded)?
        }
        (DECODER, "decode", _, [input, output]) => {
            let raw = if vm.kind(*input).ok() == Some("java/lang/String") {
                text(vm, *input)?.into_bytes()
            } else {
                bytes(vm, *input)?
            };
            let url = vm.obj(o)?.get("#url").map_or(0, |v| v.int().unwrap_or(0)) != 0;
            let mime = vm.obj(o)?.get("#mime").map_or(0, |v| v.int().unwrap_or(0)) != 0;
            let decoded = base64_decode(vm, &raw, url, mime)?;
            let mut elements = vm.obj(*output)?.elements.clone();
            let count = decoded.len().min(elements.len());
            for (index, byte) in decoded.iter().take(count).enumerate() {
                elements[index] = I(i32::from(*byte));
            }
            vm.obj_mut(*output)?.elements = elements;
            I(count as i32)
        }
        (MESSAGE_DIGEST, "getInstance", _, [algorithm, ..]) => {
            let algorithm = text(vm, *algorithm)?;
            let normalized = normalize_digest(&algorithm);
            if digest_length(&normalized).is_none() {
                return Err(vm.exception("java/security/NoSuchAlgorithmException"));
            }
            let value = vm.alloc(MESSAGE_DIGEST)?;
            let algorithm_value = vm.string(&algorithm)?;
            vm.set(value, "#algorithm", algorithm_value)?;
            let empty = byte_array(vm, &[])?;
            vm.set(value, "#data", empty)?;
            value
        }
        (MESSAGE_DIGEST, "update", _, [I(byte)]) => {
            let mut data = digest_data(vm, o)?;
            data.push(*byte as u8);
            let value = byte_array(vm, &data)?;
            vm.set(o, "#data", value)?;
            Void
        }
        (MESSAGE_DIGEST, "update", _, [input]) => {
            let mut data = digest_data(vm, o)?;
            data.extend(bytes(vm, *input)?);
            let value = byte_array(vm, &data)?;
            vm.set(o, "#data", value)?;
            Void
        }
        (MESSAGE_DIGEST, "update", _, [input, I(offset), I(length)]) => {
            let input = bytes(vm, *input)?;
            let start = (*offset).max(0) as usize;
            let end = start.saturating_add((*length).max(0) as usize).min(input.len());
            let mut data = digest_data(vm, o)?;
            data.extend(input.get(start..end).unwrap_or(&[]));
            let value = byte_array(vm, &data)?;
            vm.set(o, "#data", value)?;
            Void
        }
        (MESSAGE_DIGEST, "digest", _, []) => {
            let data = digest_data(vm, o)?;
            let algorithm = vm.obj(o)?.get("#algorithm").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let normalized = normalize_digest(&algorithm);
            let result = digest_bytes(&normalized, &data).ok_or_else(|| vm.exception("java/security/NoSuchAlgorithmException"))?;
            let empty = byte_array(vm, &[])?;
            vm.set(o, "#data", empty)?;
            byte_array(vm, &result)?
        }
        (MESSAGE_DIGEST, "digest", _, [input]) => {
            let mut data = digest_data(vm, o)?;
            data.extend(bytes(vm, *input)?);
            let algorithm = vm.obj(o)?.get("#algorithm").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let normalized = normalize_digest(&algorithm);
            let result = digest_bytes(&normalized, &data).ok_or_else(|| vm.exception("java/security/NoSuchAlgorithmException"))?;
            let empty = byte_array(vm, &[])?;
            vm.set(o, "#data", empty)?;
            byte_array(vm, &result)?
        }
        (MESSAGE_DIGEST, "reset", _, []) => {
            let empty = byte_array(vm, &[])?;
            vm.set(o, "#data", empty)?;
            Void
        }
        (MESSAGE_DIGEST, "getAlgorithm", _, []) => vm.obj(o)?.get("#algorithm").unwrap_or(Null),
        (MESSAGE_DIGEST, "getDigestLength", _, []) => {
            let algorithm = vm.obj(o)?.get("#algorithm").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            I(digest_length(&normalize_digest(&algorithm)).unwrap_or(0) as i32)
        }
        (MESSAGE_DIGEST, "isEqual", _, [left, right]) => {
            let left = bytes(vm, *left)?;
            let right = bytes(vm, *right)?;
            I((left == right) as i32)
        }
        (MESSAGE_DIGEST, "clone", _, []) => {
            let copy = vm.alloc(MESSAGE_DIGEST)?;
            vm.obj_mut(copy)?.fields = vm.obj(o)?.fields.clone();
            copy
        }
        (SECURE_RANDOM, "<init>", _, []) => {
            let seed = secure_seed(vm, o)?;
            vm.set(o, "#state", J(seed))?;
            Void
        }
        (SECURE_RANDOM, "<init>", _, [seed]) => {
            let mut state = secure_seed(vm, o)?;
            for byte in bytes(vm, *seed)? {
                state = state.rotate_left(7) ^ i64::from(byte);
            }
            vm.set(o, "#state", J(state))?;
            Void
        }
        (SECURE_RANDOM, "nextBytes", _, [buffer]) => {
            let mut elements = vm.obj(*buffer)?.elements.clone();
            for slot in elements.iter_mut() {
                let value = secure_next(vm, o)?;
                *slot = I((value >> 56) as i32);
            }
            vm.obj_mut(*buffer)?.elements = elements;
            Void
        }
        (SECURE_RANDOM, "nextInt", _, []) => I((secure_next(vm, o)? >> 32) as i32),
        (SECURE_RANDOM, "nextInt", _, [I(bound)]) => {
            if *bound <= 0 {
                return Err(vm.exception("java/lang/IllegalArgumentException"));
            }
            I((secure_next(vm, o)? % (*bound as u64)) as i32)
        }
        (SECURE_RANDOM, "nextLong", _, []) => J(secure_next(vm, o)? as i64),
        (SECURE_RANDOM, "nextDouble", _, []) => D(((secure_next(vm, o)? >> 11) as f64) / ((1u64 << 53) as f64)),
        (SECURE_RANDOM, "nextFloat", _, []) => F(((secure_next(vm, o)? >> 40) as f32) / ((1u32 << 24) as f32)),
        (SECURE_RANDOM, "nextBoolean", _, []) => I((secure_next(vm, o)? >> 63) as i32),
        (SECURE_RANDOM, "setSeed", _, [J(seed)]) => {
            let state = secure_seed(vm, o)? ^ *seed;
            vm.set(o, "#state", J(state))?;
            Void
        }
        (SECURE_RANDOM, "setSeed", _, [seed]) => {
            let mut state = secure_seed(vm, o)?;
            for byte in bytes(vm, *seed)? {
                state = state.rotate_left(7) ^ i64::from(byte);
            }
            vm.set(o, "#state", J(state))?;
            Void
        }
        (SECURE_RANDOM, "generateSeed", _, [I(count)]) => {
            let count = (*count).max(0) as usize;
            let mut out = Vec::with_capacity(count);
            for _ in 0..count {
                out.push((secure_next(vm, o)? >> 56) as u8);
            }
            byte_array(vm, &out)?
        }
        (CRC32, "<init>", _, []) => {
            vm.set(o, "#value", J(0))?;
            Void
        }
        (CRC32, "update", _, [I(byte)]) => {
            let current = vm.obj(o)?.get("#value").map_or(0, |v| v.long().unwrap_or(0)) as u32;
            let next = crc32_update(current, &[*byte as u8]);
            vm.set(o, "#value", J(i64::from(next)))?;
            Void
        }
        (CRC32, "update", _, [input]) => {
            let current = vm.obj(o)?.get("#value").map_or(0, |v| v.long().unwrap_or(0)) as u32;
            let next = crc32_update(current, &bytes(vm, *input)?);
            vm.set(o, "#value", J(i64::from(next)))?;
            Void
        }
        (CRC32, "update", _, [input, I(offset), I(length)]) => {
            let input = bytes(vm, *input)?;
            let start = (*offset).max(0) as usize;
            let end = start.saturating_add((*length).max(0) as usize).min(input.len());
            let current = vm.obj(o)?.get("#value").map_or(0, |v| v.long().unwrap_or(0)) as u32;
            let next = crc32_update(current, input.get(start..end).unwrap_or(&[]));
            vm.set(o, "#value", J(i64::from(next)))?;
            Void
        }
        (CRC32, "getValue", _, []) => J(vm.obj(o)?.get("#value").map_or(0, |v| v.long().unwrap_or(0))),
        (CRC32, "reset", _, []) => {
            vm.set(o, "#value", J(0))?;
            Void
        }
        (ADLER32, "<init>", _, []) => {
            vm.set(o, "#value", J(1))?;
            Void
        }
        (ADLER32, "update", _, [I(byte)]) => {
            let current = vm.obj(o)?.get("#value").map_or(1, |v| v.long().unwrap_or(1)) as u32;
            let next = adler32_update(current, &[*byte as u8]);
            vm.set(o, "#value", J(i64::from(next)))?;
            Void
        }
        (ADLER32, "update", _, [input]) => {
            let current = vm.obj(o)?.get("#value").map_or(1, |v| v.long().unwrap_or(1)) as u32;
            let next = adler32_update(current, &bytes(vm, *input)?);
            vm.set(o, "#value", J(i64::from(next)))?;
            Void
        }
        (ADLER32, "update", _, [input, I(offset), I(length)]) => {
            let input = bytes(vm, *input)?;
            let start = (*offset).max(0) as usize;
            let end = start.saturating_add((*length).max(0) as usize).min(input.len());
            let current = vm.obj(o)?.get("#value").map_or(1, |v| v.long().unwrap_or(1)) as u32;
            let next = adler32_update(current, input.get(start..end).unwrap_or(&[]));
            vm.set(o, "#value", J(i64::from(next)))?;
            Void
        }
        (ADLER32, "getValue", _, []) => J(vm.obj(o)?.get("#value").map_or(1, |v| v.long().unwrap_or(1))),
        (ADLER32, "reset", _, []) => {
            vm.set(o, "#value", J(1))?;
            Void
        }
        ("java/text/SimpleDateFormat", "<init>", _, a) => {
            let locale = locale_from_args(vm, a);
            let pattern = if a.is_empty() {
                "M/d/yy, h:mm a".to_owned()
            } else {
                text(vm, a[0])?
            };
            let value = date_format_object(vm, &pattern, &locale)?;
            for (k, v) in vm.obj(value)?.fields.clone() {
                vm.set(o, &k, v)?;
            }
            Void
        }
        ("java/text/SimpleDateFormat", "applyPattern", _, [pattern]) => {
            let pattern = text(vm, *pattern)?;
            let value = vm.string(&pattern)?;
            vm.set(o, "#pattern", value)?;
            Void
        }
        ("java/text/SimpleDateFormat", "toPattern", _, []) => {
            vm.obj(o)?.get("#pattern").unwrap_or(Null)
        }
        ("java/text/SimpleDateFormat", "setTimeZone", _, [tz]) => {
            vm.set(o, "#timezone", *tz)?;
            Void
        }
        ("java/text/SimpleDateFormat", "getTimeZone", _, []) => {
            match vm.obj(o)?.get("#timezone") {
                Some(tz) if tz != Null => tz,
                _ => standard::default_timezone_object(vm)?,
            }
        }
        ("java/text/SimpleDateFormat", "setLenient", _, [I(value)]) => {
            vm.set(o, "#lenient", I(*value))?;
            Void
        }
        ("java/text/SimpleDateFormat", "isLenient", _, []) => {
            vm.obj(o)?.get("#lenient").unwrap_or(I(1))
        }
        ("java/text/SimpleDateFormat", "format", _, [date]) => {
            let text = simple_date_format_text(vm, o, *date)?;
            vm.string(&text)?
        }
        ("java/text/SimpleDateFormat", "format", _, [date, buffer, position]) => {
            let (text, ranges) = simple_date_format_parts(vm, o, *date)?;
            let start = vm.obj(*buffer)?.text.chars().count() as i32;
            vm.obj_mut(*buffer)?.text.push_str(&text);
            if vm.kind(*position).ok() == Some("java/text/FieldPosition") {
                let attribute = vm.obj(*position)?.get("#attribute").unwrap_or(Null);
                let attribute_name = date_field_attribute_name(vm, attribute);
                let field = vm.obj(*position)?.get("#field").and_then(|v| v.int().ok()).unwrap_or(0);
                let matched = if let Some(name) = attribute_name {
                    ranges.iter().find(|range| range.attribute == name)
                } else if field >= 0 {
                    ranges.iter().find(|range| range.field == field)
                } else {
                    None
                };
                if let Some(range) = matched {
                    vm.set(*position, "#begin", I(start + range.start))?;
                    vm.set(*position, "#end", I(start + range.end))?;
                }
            }
            *buffer
        }
        ("java/text/SimpleDateFormat", "parse", _, [input]) => {
            let input = text(vm, *input)?;
            let millis = simple_date_parse_millis(vm, o, &input)?;
            let date = vm.alloc("java/util/Date")?;
            vm.set(date, "#millis", J(millis))?;
            date
        }
        ("java/text/SimpleDateFormat", "parse", _, [input, position]) => {
            let input = text(vm, *input)?;
            match simple_date_parse_parts(vm, o, &input) {
                Ok((millis, consumed)) => {
                    vm.set(*position, "#index", I(consumed as i32))?;
                    vm.set(*position, "#errorIndex", I(-1))?;
                    let date = vm.alloc("java/util/Date")?;
                    vm.set(date, "#millis", J(millis))?;
                    date
                }
                Err(_) => {
                    vm.set(*position, "#errorIndex", I(0))?;
                    Null
                }
            }
        }
        ("java/text/SimpleDateFormat", "getDateFormatSymbols", _, []) => {
            let symbols = match vm.obj(o)?.get("#symbols") {
                Some(symbols) if symbols != Null => symbols,
                _ => {
                    let locale = vm.obj(o)?.get("#locale").and_then(|v| vm.text(v).ok()).map(str::to_owned).unwrap_or_else(crate::timezone::default_locale);
                    let symbols = vm.alloc("java/text/DateFormatSymbols")?;
                    date_symbols_init(vm, symbols, &locale)?;
                    vm.set(o, "#symbols", symbols)?;
                    symbols
                }
            };
            clone_date_symbols(vm, symbols)?
        }
        ("java/text/SimpleDateFormat", "setDateFormatSymbols", _, [symbols]) => {
            let copy = clone_date_symbols(vm, *symbols)?;
            vm.set(o, "#symbols", copy)?;
            Void
        }
        ("java/text/SimpleDateFormat", "clone", _, []) => {
            let copy = vm.alloc("java/text/SimpleDateFormat")?;
            for (key, value) in vm.obj(o)?.fields.clone() {
                let value = if key == "#symbols" && value != Null {
                    clone_date_symbols(vm, value)?
                } else {
                    value
                };
                vm.set(copy, &key, value)?;
            }
            copy
        }
        ("java/text/DateFormat", "getDateInstance", _, a) => {
            let locale = locale_from_args(vm, a);
            let style = style_from_args(a, 0);
            let pattern = date_pattern_for_style(&locale, style);
            date_format_object(vm, pattern, &locale)?
        }
        ("java/text/DateFormat", "getDateTimeInstance", _, a) => {
            let locale = locale_from_args(vm, a);
            let date_style = style_from_args(a, 0);
            let time_style = style_from_args(a, 1);
            let pattern = date_time_pattern_for_style(&locale, date_style, time_style);
            date_format_object(vm, &pattern, &locale)?
        }
        ("java/text/DateFormat", "getTimeInstance", _, a) => {
            let locale = locale_from_args(vm, a);
            let style = style_from_args(a, 0);
            let pattern = time_pattern_for_style(&locale, style);
            date_format_object(vm, pattern, &locale)?
        }
        ("java/text/DateFormat", "getInstance", _, a) => {
            let locale = locale_from_args(vm, a);
            let pattern = date_time_pattern_for_style(&locale, 3, 3);
            date_format_object(vm, &pattern, &locale)?
        }
        ("java/text/DateFormatSymbols", "<init>", _, a) => {
            let locale = locale_from_args(vm, a);
            date_symbols_init(vm, o, &locale)?;
            Void
        }
        ("java/text/DateFormatSymbols", "getInstance", _, a) => {
            let locale = locale_from_args(vm, a);
            let symbols = vm.alloc("java/text/DateFormatSymbols")?;
            date_symbols_init(vm, symbols, &locale)?;
            symbols
        }
        ("java/text/DateFormatSymbols", "getAvailableLocales", _, []) => {
            let mut locales = Vec::new();
            for locale in crate::locale_names::date_format_locales() {
                locales.push(vm.intern("java/util/Locale", locale)?);
            }
            vm.sequence("[Ljava/util/Locale;", &locales)?
        }
        ("java/text/DateFormatSymbols", "getMonths", _, []) => {
            let value = vm.obj(o)?.get("#months").unwrap_or(Null);
            if value == Null { Null } else { clone_string_array(vm, value)? }
        }
        ("java/text/DateFormatSymbols", "setMonths", _, [value]) => {
            let copy = clone_string_array(vm, *value)?;
            vm.set(o, "#months", copy)?;
            Void
        }
        ("java/text/DateFormatSymbols", "getShortMonths", _, []) => {
            let value = vm.obj(o)?.get("#shortMonths").unwrap_or(Null);
            if value == Null { Null } else { clone_string_array(vm, value)? }
        }
        ("java/text/DateFormatSymbols", "setShortMonths", _, [value]) => {
            let copy = clone_string_array(vm, *value)?;
            vm.set(o, "#shortMonths", copy)?;
            Void
        }
        ("java/text/DateFormatSymbols", "getWeekdays", _, []) => {
            let value = vm.obj(o)?.get("#weekdays").unwrap_or(Null);
            if value == Null { Null } else { clone_string_array(vm, value)? }
        }
        ("java/text/DateFormatSymbols", "setWeekdays", _, [value]) => {
            let copy = clone_string_array(vm, *value)?;
            vm.set(o, "#weekdays", copy)?;
            Void
        }
        ("java/text/DateFormatSymbols", "getShortWeekdays", _, []) => {
            let value = vm.obj(o)?.get("#shortWeekdays").unwrap_or(Null);
            if value == Null { Null } else { clone_string_array(vm, value)? }
        }
        ("java/text/DateFormatSymbols", "setShortWeekdays", _, [value]) => {
            let copy = clone_string_array(vm, *value)?;
            vm.set(o, "#shortWeekdays", copy)?;
            Void
        }
        ("java/text/DateFormatSymbols", "getAmPmStrings", _, []) => {
            let value = vm.obj(o)?.get("#amPm").unwrap_or(Null);
            if value == Null { Null } else { clone_string_array(vm, value)? }
        }
        ("java/text/DateFormatSymbols", "setAmPmStrings", _, [value]) => {
            let copy = clone_string_array(vm, *value)?;
            vm.set(o, "#amPm", copy)?;
            Void
        }
        ("java/text/DateFormatSymbols", "getEras", _, []) => {
            let value = vm.obj(o)?.get("#eras").unwrap_or(Null);
            if value == Null { Null } else { clone_string_array(vm, value)? }
        }
        ("java/text/DateFormatSymbols", "setEras", _, [value]) => {
            let copy = clone_string_array(vm, *value)?;
            vm.set(o, "#eras", copy)?;
            Void
        }
        ("java/text/DateFormatSymbols", "getLocalPatternChars", _, []) => vm.obj(o)?.get("#localPatternChars").unwrap_or(Null),
        ("java/text/DateFormatSymbols", "setLocalPatternChars", _, [value]) => { vm.set(o, "#localPatternChars", *value)?; Void }
        ("java/text/DateFormatSymbols", "getZoneStrings", _, []) => {
            let value = vm.obj(o)?.get("#zoneStrings").unwrap_or(Null);
            let value = if value == Null {
                let locale = vm
                    .obj(o)?
                    .get("#locale")
                    .and_then(|v| vm.text(v).ok())
                    .map(str::to_owned)
                    .unwrap_or_else(crate::timezone::default_locale);
                let built = date_symbols_zone_strings(vm, &locale)?;
                vm.set(o, "#zoneStrings", built)?;
                built
            } else {
                value
            };
            clone_string_array(vm, value)?
        }
        ("java/text/DateFormatSymbols", "setZoneStrings", _, [value]) => {
            let copy = clone_string_array(vm, *value)?;
            vm.set(o, "#zoneStrings", copy)?;
            Void
        }
        ("java/text/DateFormatSymbols", "getLocale", _, []) => {
            let locale = vm.obj(o)?.get("#locale").and_then(|v| vm.text(v).ok()).map(str::to_owned).unwrap_or_else(crate::timezone::default_locale);
            vm.intern("java/util/Locale", &locale)?
        }
        ("java/text/DateFormatSymbols", "clone", _, []) => clone_date_symbols(vm, o)?,
        ("java/text/ParsePosition", "<init>", _, [I(index)]) => {
            vm.set(o, "#index", I(*index))?;
            vm.set(o, "#errorIndex", I(-1))?;
            Void
        }
        ("java/text/ParsePosition", "getIndex", _, []) => vm.obj(o)?.get("#index").unwrap_or(I(0)),
        ("java/text/ParsePosition", "setIndex", _, [I(index)]) => { vm.set(o, "#index", I(*index))?; Void }
        ("java/text/ParsePosition", "getErrorIndex", _, []) => vm.obj(o)?.get("#errorIndex").unwrap_or(I(-1)),
        ("java/text/ParsePosition", "setErrorIndex", _, [I(index)]) => { vm.set(o, "#errorIndex", I(*index))?; Void }
        ("java/text/ParsePosition", "toString", _, []) => {
            let index = vm.obj(o)?.get("#index").and_then(|v| v.int().ok()).unwrap_or(0);
            let error = vm.obj(o)?.get("#errorIndex").and_then(|v| v.int().ok()).unwrap_or(-1);
            vm.string(&format!("java.text.ParsePosition[index={index},errorIndex={error}]"))?
        }
        ("java/text/FieldPosition", "<init>", _, a) => {
            let (field, attribute) = match a.first().copied() {
                Some(value) if vm.kind(value).ok() == Some("java/text/DateFormat$Field") => (-1, value),
                Some(value) => (value.int().unwrap_or(0), Null),
                None => (0, Null),
            };
            vm.set(o, "#field", I(field))?;
            vm.set(o, "#attribute", attribute)?;
            vm.set(o, "#begin", I(0))?;
            vm.set(o, "#end", I(0))?;
            Void
        }
        ("java/text/FieldPosition", "getField", _, []) => vm.obj(o)?.get("#field").unwrap_or(I(0)),
        ("java/text/FieldPosition", "getFieldAttribute", _, []) => vm.obj(o)?.get("#attribute").unwrap_or(Null),
        ("java/text/FieldPosition", "getBeginIndex", _, []) => vm.obj(o)?.get("#begin").unwrap_or(I(-1)),
        ("java/text/FieldPosition", "getEndIndex", _, []) => vm.obj(o)?.get("#end").unwrap_or(I(-1)),
        ("java/text/FieldPosition", "setBeginIndex", _, [I(value)]) => { vm.set(o, "#begin", I(*value))?; Void }
        ("java/text/FieldPosition", "setEndIndex", _, [I(value)]) => { vm.set(o, "#end", I(*value))?; Void }
        ("java/text/FieldPosition", "toString", _, []) => {
            let field = vm.obj(o)?.get("#field").and_then(|v| v.int().ok()).unwrap_or(0);
            let begin = vm.obj(o)?.get("#begin").and_then(|v| v.int().ok()).unwrap_or(-1);
            let end = vm.obj(o)?.get("#end").and_then(|v| v.int().ok()).unwrap_or(-1);
            let attribute = vm.obj(o)?.get("#attribute").unwrap_or(Null);
            let attribute_text = if attribute == Null { "null".to_owned() } else { vm.display(attribute)? };
            vm.string(&format!("java.text.FieldPosition[field={field},attribute={attribute_text},beginIndex={begin},endIndex={end}]"))?
        }
        ("java/text/FieldPosition", "equals", _, [other]) => {
            let same_attribute = if *other == Null || vm.kind(*other).ok() != Some("java/text/FieldPosition") {
                false
            } else {
                let left = vm.obj(o)?.get("#attribute").unwrap_or(Null);
                let right = vm.obj(*other)?.get("#attribute").unwrap_or(Null);
                if left == Null || right == Null {
                    left == right
                } else {
                    date_field_attribute_name(vm, left) == date_field_attribute_name(vm, right)
                }
            };
            let equal = *other != Null
                && vm.kind(*other).ok() == Some("java/text/FieldPosition")
                && vm.obj(o)?.get("#field") == vm.obj(*other)?.get("#field")
                && vm.obj(o)?.get("#begin") == vm.obj(*other)?.get("#begin")
                && vm.obj(o)?.get("#end") == vm.obj(*other)?.get("#end")
                && same_attribute;
            I(equal as i32)
        }
        ("java/text/FieldPosition", "hashCode", _, []) => {
            let field = vm.obj(o)?.get("#field").and_then(|v| v.int().ok()).unwrap_or(0);
            let begin = vm.obj(o)?.get("#begin").and_then(|v| v.int().ok()).unwrap_or(-1);
            let end = vm.obj(o)?.get("#end").and_then(|v| v.int().ok()).unwrap_or(-1);
            I(field.wrapping_shl(24).wrapping_add(begin.wrapping_shl(16)).wrapping_add(end))
        }
        ("java/text/DecimalFormatSymbols", "<init>", _, a) => {
            let locale = locale_from_args(vm, a);
            decimal_symbols_init(vm, o, &locale)?;
            Void
        }
        ("java/text/DecimalFormatSymbols", "getDecimalSeparator", _, []) => vm.obj(o)?.get("#decimalSeparator").unwrap_or(I('.' as i32)),
        ("java/text/DecimalFormatSymbols", "setDecimalSeparator", _, [I(value)]) => { vm.set(o, "#decimalSeparator", I(*value))?; Void }
        ("java/text/DecimalFormatSymbols", "getGroupingSeparator", _, []) => vm.obj(o)?.get("#groupingSeparator").unwrap_or(I(',' as i32)),
        ("java/text/DecimalFormatSymbols", "setGroupingSeparator", _, [I(value)]) => { vm.set(o, "#groupingSeparator", I(*value))?; Void }
        ("java/text/DecimalFormatSymbols", "getCurrencySymbol", _, []) => vm.obj(o)?.get("#currencySymbol").unwrap_or(Null),
        ("java/text/DecimalFormatSymbols", "setCurrencySymbol", _, [value]) => { vm.set(o, "#currencySymbol", *value)?; Void }
        ("java/text/DecimalFormatSymbols", "getInternationalCurrencySymbol", _, []) => vm.obj(o)?.get("#internationalCurrencySymbol").unwrap_or(Null),
        ("java/text/DecimalFormatSymbols", "setInternationalCurrencySymbol", _, [value]) => { vm.set(o, "#internationalCurrencySymbol", *value)?; Void }
        ("java/text/DecimalFormatSymbols", "getMinusSign", _, []) => vm.obj(o)?.get("#minusSign").unwrap_or(I('-' as i32)),
        ("java/text/DecimalFormatSymbols", "setMinusSign", _, [I(value)]) => { vm.set(o, "#minusSign", I(*value))?; Void }
        ("java/text/DecimalFormatSymbols", "getPercent", _, []) => vm.obj(o)?.get("#percent").unwrap_or(I('%' as i32)),
        ("java/text/DecimalFormatSymbols", "setPercent", _, [I(value)]) => { vm.set(o, "#percent", I(*value))?; Void }
        ("java/text/DecimalFormatSymbols", "getPerMill", _, []) => vm.obj(o)?.get("#perMill").unwrap_or(I('\u{2030}' as i32)),
        ("java/text/DecimalFormatSymbols", "setPerMill", _, [I(value)]) => { vm.set(o, "#perMill", I(*value))?; Void }
        ("java/text/DecimalFormatSymbols", "getZeroDigit", _, []) => vm.obj(o)?.get("#zeroDigit").unwrap_or(I('0' as i32)),
        ("java/text/DecimalFormatSymbols", "setZeroDigit", _, [I(value)]) => { vm.set(o, "#zeroDigit", I(*value))?; Void }
        ("java/text/DecimalFormatSymbols", "getNaN", _, []) => vm.obj(o)?.get("#nan").unwrap_or(Null),
        ("java/text/DecimalFormatSymbols", "setNaN", _, [value]) => { vm.set(o, "#nan", *value)?; Void }
        ("java/text/DecimalFormatSymbols", "getInfinity", _, []) => vm.obj(o)?.get("#infinity").unwrap_or(Null),
        ("java/text/DecimalFormatSymbols", "setInfinity", _, [value]) => { vm.set(o, "#infinity", *value)?; Void }
        ("java/text/DecimalFormatSymbols", "getExponentSeparator", _, []) => vm.obj(o)?.get("#exponentSeparator").unwrap_or(Null),
        ("java/text/DecimalFormatSymbols", "clone", _, []) => {
            let copy = vm.alloc("java/text/DecimalFormatSymbols")?;
            vm.obj_mut(copy)?.fields = vm.obj(o)?.fields.clone();
            copy
        }
        ("java/text/DecimalFormat", "<init>", _, a) => {
            let pattern = if a.is_empty() {
                "#,##0.###".to_owned()
            } else {
                text(vm, a[0])?
            };
            let symbols = if a.len() >= 2 { a[1] } else { Null };
            let locale = if symbols != Null {
                vm.obj(symbols)?
                    .get("#locale")
                    .and_then(|v| vm.text(v).ok())
                    .map(str::to_owned)
                    .unwrap_or_else(|| locale_from_args(vm, a))
            } else {
                locale_from_args(vm, a)
            };
            decimal_format_init(vm, o, &pattern, symbols, &locale)?;
            Void
        }
        ("java/text/DecimalFormat", "applyPattern", _, [pattern]) => {
            let pattern = text(vm, *pattern)?;
            let symbols = vm.obj(o)?.get("#symbols").unwrap_or(Null);
            let locale = vm
                .obj(o)?
                .get("#locale")
                .and_then(|v| vm.text(v).ok())
                .map(str::to_owned)
                .unwrap_or_else(crate::timezone::default_locale);
            decimal_format_init(vm, o, &pattern, symbols, &locale)?;
            Void
        }
        ("java/text/DecimalFormat", "toPattern", _, []) => vm.obj(o)?.get("#pattern").unwrap_or(Null),
        ("java/text/DecimalFormat", "format", _, [D(value)]) => {
            let text = decimal_format_value(vm, o, *value)?;
            vm.string(&text)?
        }
        ("java/text/DecimalFormat", "format", _, [J(value)]) => {
            let text = decimal_format_value(vm, o, *value as f64)?;
            vm.string(&text)?
        }
        ("java/text/DecimalFormat", "format", _, [value]) => {
            let number = if vm.kind(*value).ok() == Some("java/lang/String") {
                text(vm, *value)?.parse::<f64>().map_err(|_| vm.exception("java/lang/NumberFormatException"))?
            } else if let Some(inner) = vm.obj(*value)?.get("#value") {
                match inner {
                    I(v) => f64::from(v),
                    J(v) => v as f64,
                    F(v) => f64::from(v),
                    D(v) => v,
                    _ => vm.display(*value)?.parse::<f64>().map_err(|_| vm.exception("java/lang/NumberFormatException"))?,
                }
            } else {
                vm.display(*value)?.parse::<f64>().map_err(|_| vm.exception("java/lang/NumberFormatException"))?
            };
            let text = decimal_format_value(vm, o, number)?;
            vm.string(&text)?
        }
        ("java/text/DecimalFormat", "parse", _, [input]) => {
            let input = text(vm, *input)?;
            decimal_parse_value(vm, o, &input)?
        }
        ("java/text/DecimalFormat", "setMaximumFractionDigits", _, [I(value)]) => { vm.set(o, "#maxFraction", I(*value))?; Void }
        ("java/text/DecimalFormat", "getMaximumFractionDigits", _, []) => vm.obj(o)?.get("#maxFraction").unwrap_or(I(3)),
        ("java/text/DecimalFormat", "setMinimumFractionDigits", _, [I(value)]) => { vm.set(o, "#minFraction", I(*value))?; Void }
        ("java/text/DecimalFormat", "getMinimumFractionDigits", _, []) => vm.obj(o)?.get("#minFraction").unwrap_or(I(0)),
        ("java/text/DecimalFormat", "setMaximumIntegerDigits", _, [I(value)]) => { vm.set(o, "#maxInteger", I(*value))?; Void }
        ("java/text/DecimalFormat", "getMaximumIntegerDigits", _, []) => vm.obj(o)?.get("#maxInteger").unwrap_or(I(309)),
        ("java/text/DecimalFormat", "setMinimumIntegerDigits", _, [I(value)]) => { vm.set(o, "#minInteger", I(*value))?; Void }
        ("java/text/DecimalFormat", "getMinimumIntegerDigits", _, []) => vm.obj(o)?.get("#minInteger").unwrap_or(I(1)),
        ("java/text/DecimalFormat", "setGroupingUsed", _, [I(value)]) => { vm.set(o, "#grouping", I(*value))?; Void }
        ("java/text/DecimalFormat", "isGroupingUsed", _, []) => vm.obj(o)?.get("#grouping").unwrap_or(I(1)),
        ("java/text/DecimalFormat", "setDecimalSeparatorAlwaysShown", _, [I(value)]) => { vm.set(o, "#alwaysDecimal", I(*value))?; Void }
        ("java/text/DecimalFormat", "isDecimalSeparatorAlwaysShown", _, []) => vm.obj(o)?.get("#alwaysDecimal").unwrap_or(I(0)),
        ("java/text/DecimalFormat", "setMultiplier", _, [I(value)]) => { vm.set(o, "#multiplier", I(*value))?; Void }
        ("java/text/DecimalFormat", "getMultiplier", _, []) => vm.obj(o)?.get("#multiplier").unwrap_or(I(1)),
        ("java/text/DecimalFormat", "setRoundingMode", _, [mode]) => {
            let name = vm.text(*mode).unwrap_or("HALF_EVEN").to_owned();
            let value = vm.string(&name)?;
            vm.set(o, "#roundingMode", value)?;
            Void
        }
        ("java/text/DecimalFormat", "getRoundingMode", _, []) => {
            let name = vm.obj(o)?.get("#roundingMode").map(|v| vm.text(v).unwrap_or("HALF_EVEN").to_owned()).unwrap_or_else(|| "HALF_EVEN".into());
            vm.intern("java/math/RoundingMode", &name)?
        }
        ("java/text/DecimalFormat", "setParseBigDecimal", _, [I(value)]) => { vm.set(o, "#parseBigDecimal", I(*value))?; Void }
        ("java/text/DecimalFormat", "isParseBigDecimal", _, []) => vm.obj(o)?.get("#parseBigDecimal").unwrap_or(I(0)),
        ("java/text/DecimalFormat", "setPositivePrefix", _, [value]) => { vm.set(o, "#positivePrefix", *value)?; Void }
        ("java/text/DecimalFormat", "getPositivePrefix", _, []) => vm.obj(o)?.get("#positivePrefix").unwrap_or(Null),
        ("java/text/DecimalFormat", "setNegativePrefix", _, [value]) => { vm.set(o, "#negativePrefix", *value)?; Void }
        ("java/text/DecimalFormat", "getNegativePrefix", _, []) => vm.obj(o)?.get("#negativePrefix").unwrap_or(Null),
        ("java/text/DecimalFormat", "setPositiveSuffix", _, [value]) => { vm.set(o, "#positiveSuffix", *value)?; Void }
        ("java/text/DecimalFormat", "getPositiveSuffix", _, []) => vm.obj(o)?.get("#positiveSuffix").unwrap_or(Null),
        ("java/text/DecimalFormat", "setNegativeSuffix", _, [value]) => { vm.set(o, "#negativeSuffix", *value)?; Void }
        ("java/text/DecimalFormat", "getNegativeSuffix", _, []) => vm.obj(o)?.get("#negativeSuffix").unwrap_or(Null),
        ("java/text/DecimalFormat", "setCurrency", _, [currency]) => { vm.set(o, "#currency", *currency)?; Void }
        ("java/text/DecimalFormat", "getCurrency", _, []) => vm.obj(o)?.get("#currency").unwrap_or(Null),
        ("java/text/DecimalFormat", "getDecimalFormatSymbols", _, []) => vm.obj(o)?.get("#symbols").unwrap_or(Null),
        ("java/text/DecimalFormat", "setDecimalFormatSymbols", _, [symbols]) => { vm.set(o, "#symbols", *symbols)?; Void }
        ("java/text/DecimalFormat", "clone", _, []) => {
            let copy = vm.alloc("java/text/DecimalFormat")?;
            vm.obj_mut(copy)?.fields = vm.obj(o)?.fields.clone();
            copy
        }
        ("java/text/NumberFormat", "getInstance" | "getNumberInstance", _, a) => {
            let locale = locale_from_args(vm, a);
            let value = vm.alloc("java/text/DecimalFormat")?;
            decimal_format_init(vm, value, "#,##0.###", Null, &locale)?;
            value
        }
        ("java/text/NumberFormat", "getIntegerInstance", _, a) => {
            let locale = locale_from_args(vm, a);
            let value = vm.alloc("java/text/DecimalFormat")?;
            decimal_format_init(vm, value, "#,##0", Null, &locale)?;
            value
        }
        ("java/text/NumberFormat", "getPercentInstance", _, a) => {
            let locale = locale_from_args(vm, a);
            let value = vm.alloc("java/text/DecimalFormat")?;
            decimal_format_init(vm, value, "#,##0%", Null, &locale)?;
            value
        }
        ("java/text/NumberFormat", "getCurrencyInstance", _, a) => {
            let locale = locale_from_args(vm, a);
            let value = vm.alloc("java/text/DecimalFormat")?;
            decimal_format_init(vm, value, "\u{00a4}#,##0.00", Null, &locale)?;
            let code = currency_for_locale(&locale);
            let (_, fraction, _) = currency_info(code);
            vm.set(value, "#minFraction", I(fraction))?;
            vm.set(value, "#maxFraction", I(fraction))?;
            let currency = currency_object(vm, code)?;
            vm.set(value, "#currency", currency)?;
            value
        }
        ("java/util/Currency", "getInstance", d, [code]) if d.starts_with("(Ljava/lang/String;") => {
            let code = text(vm, *code)?;
            currency_object(vm, &code)?
        }
        ("java/util/Currency", "getInstance", _, [locale]) => {
            let locale = if *locale == Null {
                crate::timezone::default_locale()
            } else {
                vm.text(*locale).unwrap_or("").to_owned()
            };
            let code = currency_for_locale(&locale);
            currency_object(vm, code)?
        }
        ("java/util/Currency", "getCurrencyCode", _, []) => vm.obj(o)?.get("#code").unwrap_or(Null),
        ("java/util/Currency", "getSymbol", _, []) => {
            let code = vm.obj(o)?.get("#code").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let locale = crate::timezone::default_locale();
            let symbol = currency_symbol_for_locale(&code, &locale);
            vm.string(&symbol)?
        }
        ("java/util/Currency", "getSymbol", _, [locale]) => {
            let code = vm.obj(o)?.get("#code").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let locale = if *locale == Null {
                crate::timezone::default_locale()
            } else {
                vm.text(*locale).unwrap_or("").to_owned()
            };
            let symbol = currency_symbol_for_locale(&code, &locale);
            vm.string(&symbol)?
        }
        ("java/util/Currency", "getDisplayName", _, []) => {
            let code = vm.obj(o)?.get("#code").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let locale = crate::timezone::default_locale();
            let name = currency_display_name(&code, &locale);
            vm.string(&name)?
        }
        ("java/util/Currency", "getDisplayName", _, [locale]) => {
            let code = vm.obj(o)?.get("#code").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let locale = if *locale == Null {
                crate::timezone::default_locale()
            } else {
                vm.text(*locale).unwrap_or("").to_owned()
            };
            let name = currency_display_name(&code, &locale);
            vm.string(&name)?
        }
        ("java/util/Currency", "getDefaultFractionDigits", _, []) => vm.obj(o)?.get("#fraction").unwrap_or(I(2)),
        ("java/util/Currency", "getNumericCode", _, []) => vm.obj(o)?.get("#numeric").unwrap_or(I(0)),
        ("java/util/Currency", "toString", _, []) => vm.obj(o)?.get("#code").unwrap_or(Null),
        ("java/util/Currency", "equals", _, [other]) => {
            let equal = *other != Null
                && vm.kind(*other).ok() == Some("java/util/Currency")
                && vm.obj(o)?.get("#code").and_then(|v| vm.text(v).ok()) == vm.obj(*other)?.get("#code").and_then(|v| vm.text(v).ok());
            I(equal as i32)
        }
        ("java/util/Currency", "hashCode", _, []) => {
            let code = vm.obj(o)?.get("#code").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            I(standard::java_string_hash(&code))
        }
        ("java/lang/invoke/MethodType", "methodType", _, [ret]) => {
            let ret_desc = class_descriptor(vm, *ret)?;
            method_type_object(vm, &format!("(){ret_desc}"))?
        }
        ("java/lang/invoke/MethodType", "methodType", _, [ret, params]) => {
            let ret_desc = class_descriptor(vm, *ret)?;
            let mut desc = String::from("(");
            let kind = vm.kind(*params)?.to_owned();
            if kind.starts_with('[') {
                for param in vm.obj(*params)?.elements.clone() {
                    desc.push_str(&class_descriptor(vm, param)?);
                }
            } else if standard::is_a(&kind, "java/util/List") {
                for param in vm.obj(*params)?.elements.clone() {
                    desc.push_str(&class_descriptor(vm, param)?);
                }
            } else {
                desc.push_str(&class_descriptor(vm, *params)?);
            }
            desc.push(')');
            desc.push_str(&ret_desc);
            method_type_object(vm, &desc)?
        }
        ("java/lang/invoke/MethodType", "methodType", _, [ret, first, rest]) => {
            let ret_desc = class_descriptor(vm, *ret)?;
            let mut desc = String::from("(");
            desc.push_str(&class_descriptor(vm, *first)?);
            let kind = vm.kind(*rest)?.to_owned();
            if kind.starts_with('[') {
                for param in vm.obj(*rest)?.elements.clone() {
                    desc.push_str(&class_descriptor(vm, param)?);
                }
            } else {
                desc.push_str(&class_descriptor(vm, *rest)?);
            }
            desc.push(')');
            desc.push_str(&ret_desc);
            method_type_object(vm, &desc)?
        }
        ("java/lang/invoke/MethodType", "fromMethodDescriptorString", _, [desc, _]) => {
            let desc = text(vm, *desc)?;
            method_type_object(vm, &desc)?
        }
        ("java/lang/invoke/MethodType", "toMethodDescriptorString", _, []) => {
            let desc = vm.obj(o)?.get("#desc").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            vm.string(&desc)?
        }
        ("java/lang/invoke/MethodType", "returnType", _, []) => {
            let desc = vm.obj(o)?.get("#desc").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let method = Method::new("", "", &desc);
            let sig = method.signature()?;
            vm.intern("java/lang/Class", &standard::descriptor_class_name(sig.ret))?
        }
        ("java/lang/invoke/MethodType", "parameterCount", _, []) => {
            let desc = vm.obj(o)?.get("#desc").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let method = Method::new("", "", &desc);
            let sig = method.signature()?;
            I(sig.args.len() as i32)
        }
        ("java/lang/invoke/MethodType", "parameterType", _, [I(index)]) => {
            let desc = vm.obj(o)?.get("#desc").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let method = Method::new("", "", &desc);
            let sig = method.signature()?;
            let arg = sig.args.get(*index as usize).ok_or_else(|| vm.exception("java/lang/ArrayIndexOutOfBoundsException"))?;
            vm.intern("java/lang/Class", &standard::descriptor_class_name(arg))?
        }
        ("java/lang/invoke/MethodType", "parameterArray", _, []) => {
            let desc = vm.obj(o)?.get("#desc").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let method = Method::new("", "", &desc);
            let sig = method.signature()?;
            let mut values = Vec::new();
            for arg in sig.args {
                values.push(vm.intern("java/lang/Class", &standard::descriptor_class_name(arg))?);
            }
            vm.sequence("[Ljava/lang/Class;", &values)?
        }
        ("java/lang/invoke/MethodType", "toString", _, []) => {
            let desc = vm.obj(o)?.get("#desc").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            vm.string(&desc)?
        }
        ("java/lang/invoke/MethodType", "wrap" | "unwrap", _, []) => o,
        ("java/lang/invoke/MethodHandles", "lookup" | "publicLookup", _, []) => {
            method_lookup(vm, "java/lang/Object")?
        }
        ("java/lang/invoke/MethodHandles", "privateLookupIn", _, [target, _]) => {
            let class = vm.text(*target)?.to_owned();
            method_lookup(vm, &class)?
        }
        ("java/lang/invoke/MethodHandles", "constant", _, [class, value]) => {
            let desc = class_descriptor(vm, *class)?;
            let handle = method_handle(vm, "constant", "", "", "", "", Null)?;
            vm.set(handle, "#value", *value)?;
            let type_value = method_type_object(vm, &format!("(){}", desc))?;
            vm.set(handle, "#type", type_value)?;
            handle
        }
        ("java/lang/invoke/MethodHandles", "identity", _, [class]) => {
            let desc = class_descriptor(vm, *class)?;
            let handle = method_handle(vm, "identity", "", "", "", "", Null)?;
            let type_value = method_type_object(vm, &format!("({desc}){desc}"))?;
            vm.set(handle, "#type", type_value)?;
            handle
        }
        ("java/lang/invoke/MethodHandles", "zero", _, [class]) => {
            let desc = class_descriptor(vm, *class)?;
            let handle = method_handle(vm, "zero", "", "", "", "", Null)?;
            let type_value = method_type_object(vm, &format!("(){}", desc))?;
            vm.set(handle, "#type", type_value)?;
            handle
        }
        ("java/lang/invoke/MethodHandles", "arrayConstructor", _, [class]) => {
            let desc = class_descriptor(vm, *class)?;
            let handle = method_handle(vm, "arrayConstructor", "", "", "", "", Null)?;
            let array_class = vm.string(&desc)?;
            vm.set(handle, "#arrayClass", array_class)?;
            let type_value = method_type_object(vm, &format!("(I){}", desc))?;
            vm.set(handle, "#type", type_value)?;
            handle
        }
        ("java/lang/invoke/MethodHandles", "arrayLength", _, [class]) => {
            let desc = class_descriptor(vm, *class)?;
            let handle = method_handle(vm, "arrayLength", "", "", "", "", Null)?;
            let array_class = vm.string(&desc)?;
            vm.set(handle, "#arrayClass", array_class)?;
            let type_value = method_type_object(vm, &format!("({desc})I"))?;
            vm.set(handle, "#type", type_value)?;
            handle
        }
        ("java/lang/invoke/MethodHandles", "arrayElementVarHandle", _, [class]) => {
            let desc = class_descriptor(vm, *class)?;
            var_handle_object(vm, "", "", "", false, true, &desc)?
        }
        ("java/lang/invoke/MethodHandles", "insertArguments", _, [target, I(position), values]) => {
            let handle = method_handle(vm, "insert", "", "", "", "", Null)?;
            vm.set(handle, "#target", *target)?;
            vm.set(handle, "#position", I(*position))?;
            let kind = vm.kind(*values)?.to_owned();
            let items = if kind.starts_with('[') { vm.obj(*values)?.elements.clone() } else { vec![*values] };
            let array = object_array(vm, &items)?;
            vm.set(handle, "#insert", array)?;
            handle
        }
        ("java/lang/invoke/MethodHandles", "dropArguments", _, [target, I(position), values]) => {
            let handle = method_handle(vm, "drop", "", "", "", "", Null)?;
            vm.set(handle, "#target", *target)?;
            vm.set(handle, "#position", I(*position))?;
            let kind = vm.kind(*values)?.to_owned();
            let items = if kind.starts_with('[') { vm.obj(*values)?.elements.clone() } else { vec![*values] };
            vm.set(handle, "#dropCount", I(items.len() as i32))?;
            handle
        }
        ("java/lang/invoke/MethodHandles$Lookup", "lookupClass", _, []) => {
            vm.obj(o)?.get("#lookupClass").unwrap_or(Null)
        }
        ("java/lang/invoke/MethodHandles$Lookup", "in", _, [class]) => {
            let class = vm.text(*class)?.to_owned();
            method_lookup(vm, &class)?
        }
        ("java/lang/invoke/MethodHandles$Lookup", "findStatic", _, [class, name, method_type]) => {
            let owner = vm.text(*class)?.to_owned();
            let name = text(vm, *name)?;
            let desc = method_type_desc(vm, *method_type)?;
            method_handle(vm, "static", &owner, &name, &desc, "", Null)?
        }
        ("java/lang/invoke/MethodHandles$Lookup", "findVirtual" | "findSpecial", _, [class, name, method_type]) => {
            let owner = vm.text(*class)?.to_owned();
            let name = text(vm, *name)?;
            let desc = method_type_desc(vm, *method_type)?;
            method_handle(vm, "virtual", &owner, &name, &desc, "", Null)?
        }
        ("java/lang/invoke/MethodHandles$Lookup", "findConstructor", _, [class, method_type]) => {
            let owner = vm.text(*class)?.to_owned();
            let desc = method_type_desc(vm, *method_type)?;
            method_handle(vm, "constructor", &owner, "<init>", &desc, "", Null)?
        }
        ("java/lang/invoke/MethodHandles$Lookup", "findGetter" | "findStaticGetter", _, [class, name, field_type]) => {
            let owner = vm.text(*class)?.to_owned();
            let name = text(vm, *name)?;
            let desc = class_descriptor(vm, *field_type)?;
            let kind = if n == "findStaticGetter" { "staticGetter" } else { "getter" };
            method_handle(vm, kind, &owner, &name, &format!("(){}", desc), &desc, Null)?
        }
        ("java/lang/invoke/MethodHandles$Lookup", "findSetter" | "findStaticSetter", _, [class, name, field_type]) => {
            let owner = vm.text(*class)?.to_owned();
            let name = text(vm, *name)?;
            let desc = class_descriptor(vm, *field_type)?;
            let kind = if n == "findStaticSetter" { "staticSetter" } else { "setter" };
            method_handle(vm, kind, &owner, &name, &format!("({})V", desc), &desc, Null)?
        }
        ("java/lang/invoke/MethodHandles$Lookup", "findVarHandle", _, [class, name, field_type]) => {
            let owner = vm.text(*class)?.to_owned();
            let name = text(vm, *name)?;
            let desc = class_descriptor(vm, *field_type)?;
            var_handle_object(vm, &owner, &name, &desc, false, false, "")?
        }
        ("java/lang/invoke/MethodHandles$Lookup", "findStaticVarHandle", _, [class, name, field_type]) => {
            let owner = vm.text(*class)?.to_owned();
            let name = text(vm, *name)?;
            let desc = class_descriptor(vm, *field_type)?;
            var_handle_object(vm, &owner, &name, &desc, true, false, "")?
        }
        ("java/lang/invoke/MethodHandles$Lookup", "unreflect", _, [method]) => {
            let owner = vm.obj(*method)?.get("#declaringClass").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let name = vm.obj(*method)?.get("#name").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let desc = vm.obj(*method)?.get("#descriptor").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let modifiers = vm.obj(*method)?.get("#modifiers").map_or(0, |v| v.int().unwrap_or(0));
            let kind = if modifiers & 0x8 != 0 { "static" } else { "virtual" };
            method_handle(vm, kind, &owner, &name, &desc, "", Null)?
        }
        ("java/lang/invoke/MethodHandles$Lookup", "unreflectConstructor", _, [constructor]) => {
            let owner = vm.obj(*constructor)?.get("#declaringClass").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let desc = vm.obj(*constructor)?.get("#descriptor").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            method_handle(vm, "constructor", &owner, "<init>", &desc, "", Null)?
        }
        ("java/lang/invoke/MethodHandles$Lookup", "unreflectGetter" | "unreflectSetter", _, [field]) => {
            let owner = vm.obj(*field)?.get("#declaringClass").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let name = vm.obj(*field)?.get("#name").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let desc = vm.obj(*field)?.get("#descriptor").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let modifiers = vm.obj(*field)?.get("#modifiers").map_or(0, |v| v.int().unwrap_or(0));
            let static_field = modifiers & 0x8 != 0;
            let kind = match (n, static_field) {
                ("unreflectGetter", true) => "staticGetter",
                ("unreflectGetter", false) => "getter",
                ("unreflectSetter", true) => "staticSetter",
                _ => "setter",
            };
            let handle_desc = if n == "unreflectGetter" { format!("(){}", desc) } else { format!("({})V", desc) };
            method_handle(vm, kind, &owner, &name, &handle_desc, &desc, Null)?
        }
        ("java/lang/invoke/MethodHandles$Lookup", "bind", _, [receiver, name, method_type]) => {
            let owner = vm.kind(*receiver)?.to_owned();
            let name = text(vm, *name)?;
            let desc = method_type_desc(vm, *method_type)?;
            method_handle(vm, "virtual", &owner, &name, &desc, "", *receiver)?
        }
        ("java/lang/invoke/MethodHandles$Lookup", "findClass", _, [name]) => {
            let name = text(vm, *name)?.replace('.', "/");
            vm.intern("java/lang/Class", &name)?
        }
        ("java/lang/invoke/MethodHandles$Lookup", "accessClass", _, [class]) => *class,
        ("java/lang/invoke/MethodHandles$Lookup", "ensureInitialized", _, [_]) => Void,
        ("java/lang/invoke/MethodHandles$Lookup", "hasPrivateAccess", _, []) => I(1),
        ("java/lang/invoke/MethodHandle", "type", _, []) => {
            vm.obj(o)?.get("#type").unwrap_or(Null)
        }
        ("java/lang/invoke/MethodHandle", "invoke" | "invokeExact", _, args) => {
            handle_invoke(vm, h, o, args, false)?
        }
        ("java/lang/invoke/MethodHandle", "invokeWithArguments", _, [args]) => {
            let kind = vm.kind(*args)?.to_owned();
            let values = if kind.starts_with('[') {
                vm.obj(*args)?.elements.clone()
            } else if standard::is_a(&kind, "java/util/List") {
                vm.obj(*args)?.elements.clone()
            } else {
                vec![*args]
            };
            handle_invoke(vm, h, o, &values, true)?
        }
        ("java/lang/invoke/MethodHandle", "bindTo", _, [receiver]) => {
            let kind = vm.obj(o)?.get("#kind").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            if matches!(kind.as_str(), "static" | "constructor" | "staticGetter" | "staticSetter") {
                return Err(vm.exception("java/lang/UnsupportedOperationException"));
            }
            let copy = vm.alloc("java/lang/invoke/MethodHandle")?;
            vm.obj_mut(copy)?.fields = vm.obj(o)?.fields.clone();
            vm.set(copy, "#bound", *receiver)?;
            copy
        }
        ("java/lang/invoke/MethodHandle", "asType", _, [_]) => o,
        ("java/lang/invoke/MethodHandle", "toString", _, []) => {
            let owner = vm.obj(o)?.get("#owner").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let name = vm.obj(o)?.get("#name").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            vm.string(&format!("MethodHandle({owner}.{name})"))?
        }
        ("java/lang/invoke/VarHandle", "get" | "getVolatile" | "getOpaque" | "getAcquire", d, args) => {
            let value = var_handle_get(vm, h, o, args)?;
            var_handle_result(vm, o, d, value)?
        }
        ("java/lang/invoke/VarHandle", "set" | "setVolatile" | "setOpaque" | "setRelease", _, args) => {
            var_handle_set(vm, h, o, args)?;
            Void
        }
        ("java/lang/invoke/VarHandle", "compareAndSet", _, args) => {
            let (current, slot) = var_handle_slot(vm, h, o, args)?;
            let expected = args.get(args.len().saturating_sub(2)).copied().unwrap_or(Null);
            let new_value = args.last().copied().unwrap_or(Null);
            let equal = standard::equals_value(vm, h, current, expected)?;
            if equal {
                var_handle_store(vm, h, o, slot, new_value)?;
                I(1)
            } else {
                I(0)
            }
        }
        ("java/lang/invoke/VarHandle", "compareAndExchange", d, args) => {
            let (current, slot) = var_handle_slot(vm, h, o, args)?;
            let expected = args.get(args.len().saturating_sub(2)).copied().unwrap_or(Null);
            let new_value = args.last().copied().unwrap_or(Null);
            let equal = standard::equals_value(vm, h, current, expected)?;
            if equal {
                var_handle_store(vm, h, o, slot, new_value)?;
            }
            var_handle_result(vm, o, d, current)?
        }
        ("java/lang/invoke/VarHandle", "getAndSet", d, args) => {
            let (current, slot) = var_handle_slot(vm, h, o, args)?;
            let new_value = args.last().copied().unwrap_or(Null);
            var_handle_store(vm, h, o, slot, new_value)?;
            var_handle_result(vm, o, d, current)?
        }
        ("java/lang/invoke/VarHandle", "getAndAdd", d, args) => {
            let (current, slot) = var_handle_slot(vm, h, o, args)?;
            let delta = args.last().copied().unwrap_or(I(0));
            let next = match (current, delta) {
                (I(a), I(b)) => I(a.wrapping_add(b)),
                (J(a), J(b)) => J(a.wrapping_add(b)),
                (J(a), I(b)) => J(a.wrapping_add(i64::from(b))),
                (D(a), D(b)) => D(a + b),
                (F(a), F(b)) => F(a + b),
                _ => return Err(vm.exception("java/lang/UnsupportedOperationException")),
            };
            var_handle_store(vm, h, o, slot, next)?;
            var_handle_result(vm, o, d, current)?
        }
        ("java/lang/invoke/VarHandle", "getAndBitwiseOr" | "getAndBitwiseAnd" | "getAndBitwiseXor", d, args) => {
            let (current, slot) = var_handle_slot(vm, h, o, args)?;
            let delta = args.last().copied().unwrap_or(I(0));
            let next = match (current, delta) {
                (I(a), I(b)) => I(match n {
                    "getAndBitwiseOr" => a | b,
                    "getAndBitwiseAnd" => a & b,
                    _ => a ^ b,
                }),
                (J(a), J(b)) => J(match n {
                    "getAndBitwiseOr" => a | b,
                    "getAndBitwiseAnd" => a & b,
                    _ => a ^ b,
                }),
                _ => return Err(vm.exception("java/lang/UnsupportedOperationException")),
            };
            var_handle_store(vm, h, o, slot, next)?;
            var_handle_result(vm, o, d, current)?
        }
        ("java/lang/invoke/VarHandle", "isAccessModeSupported", _, [_]) => I(1),
        ("java/lang/reflect/Proxy", "newProxyInstance", _, [_, interfaces, handler]) => {
            let proxy = vm.alloc("java/lang/reflect/Proxy")?;
            vm.set(proxy, "#handler", *handler)?;
            vm.set(proxy, "#interfaces", *interfaces)?;
            proxy
        }
        ("java/lang/reflect/Proxy", "getInvocationHandler", _, [proxy]) => {
            vm.obj(*proxy)?.get("#handler").unwrap_or(Null)
        }
        ("java/lang/reflect/Proxy", "isProxyClass", _, [class]) => {
            let name = vm.text(*class).unwrap_or("");
            I((name == "java/lang/reflect/Proxy" || name.starts_with("com/sun/proxy/")) as i32)
        }
        ("java/lang/reflect/Proxy", "getProxyClass", _, [_, _]) => {
            vm.intern("java/lang/Class", "java/lang/reflect/Proxy")?
        }
        _ => return Ok(None),
    };
    Ok(Some(v))
}

fn base64_encoder(
    vm: &mut Vm,
    url: bool,
    mime: bool,
    padding: bool,
    line: i32,
    separator: &str,
) -> Result<Value> {
    let value = vm.alloc(ENCODER)?;
    vm.set(value, "#url", I(url as i32))?;
    vm.set(value, "#mime", I(mime as i32))?;
    vm.set(value, "#padding", I(padding as i32))?;
    vm.set(value, "#lineLength", I(line))?;
    let separator = vm.string(separator)?;
    vm.set(value, "#lineSeparator", separator)?;
    Ok(value)
}

fn base64_decoder(vm: &mut Vm, url: bool, mime: bool) -> Result<Value> {
    let value = vm.alloc(DECODER)?;
    vm.set(value, "#url", I(url as i32))?;
    vm.set(value, "#mime", I(mime as i32))?;
    Ok(value)
}

fn base64_encode_value(vm: &mut Vm, o: Value, data: &[u8]) -> Result<String> {
    let url = vm.obj(o)?.get("#url").map_or(0, |v| v.int().unwrap_or(0)) != 0;
    let padding = vm.obj(o)?.get("#padding").map_or(1, |v| v.int().unwrap_or(1)) != 0;
    let line = vm.obj(o)?.get("#lineLength").map_or(0, |v| v.int().unwrap_or(0));
    let separator = vm
        .obj(o)?
        .get("#lineSeparator")
        .map(|v| vm.text(v).unwrap_or("\n").to_owned())
        .unwrap_or_else(|| "\n".into());
    let encoded = base64_encode(data, url, padding);
    if line <= 0 || separator.is_empty() {
        return Ok(encoded);
    }
    let mut out = String::new();
    let mut count = 0usize;
    for c in encoded.chars() {
        if count == line as usize {
            out.push_str(&separator);
            count = 0;
        }
        out.push(c);
        count += 1;
    }
    Ok(out)
}

fn base64_encode(data: &[u8], url: bool, padding: bool) -> String {
    const STANDARD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    const URL_SAFE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let alphabet = if url { URL_SAFE } else { STANDARD };
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        out.push(alphabet[(b0 >> 2) as usize] as char);
        out.push(alphabet[(((b0 & 3) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(alphabet[(((b1 & 15) << 2) | (b2 >> 6)) as usize] as char);
        } else if padding {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(alphabet[(b2 & 63) as usize] as char);
        } else if padding {
            out.push('=');
        }
    }
    out
}

fn base64_decode(vm: &mut Vm, raw: &[u8], url: bool, mime: bool) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut buffer: u32 = 0;
    let mut bits = 0u32;
    let mut padding = 0usize;
    for &byte in raw {
        if byte.is_ascii_whitespace() {
            if mime {
                continue;
            }
            return Err(vm.exception("java/lang/IllegalArgumentException"));
        }
        if byte == b'=' {
            padding += 1;
            continue;
        }
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' if !url => 62,
            b'/' if !url => 63,
            b'-' if url => 62,
            b'_' if url => 63,
            _ => return Err(vm.exception("java/lang/IllegalArgumentException")),
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    if padding > 2 || bits >= 6 {
        return Err(vm.exception("java/lang/IllegalArgumentException"));
    }
    Ok(out)
}

fn normalize_digest(name: &str) -> String {
    name.chars()
        .filter(|c| *c != '-' && *c != '_' && !c.is_whitespace())
        .flat_map(char::to_uppercase)
        .collect()
}

fn digest_length(name: &str) -> Option<usize> {
    match name {
        "MD5" => Some(16),
        "SHA1" => Some(20),
        "SHA224" => Some(28),
        "SHA256" => Some(32),
        "SHA384" => Some(48),
        "SHA512" => Some(64),
        _ => None,
    }
}

fn digest_data(vm: &Vm, o: Value) -> Result<Vec<u8>> {
    match vm.obj(o)?.get("#data") {
        Some(value) if value != Null => standard::bytes_of(vm, value),
        _ => Ok(Vec::new()),
    }
}

fn digest_bytes(name: &str, data: &[u8]) -> Option<Vec<u8>> {
    match name {
        "MD5" => Some(md5(data)),
        "SHA1" => Some(sha1(data)),
        "SHA224" => Some(sha224(data)),
        "SHA256" => Some(sha256(data)),
        "SHA384" => Some(sha512(data, true)),
        "SHA512" => Some(sha512(data, false)),
        _ => None,
    }
}

fn md5(data: &[u8]) -> Vec<u8> {
    const SHIFT: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20,
        5, 9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
        6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    let mut message = data.to_vec();
    let bit_len = (data.len() as u64).wrapping_mul(8);
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_le_bytes());
    let mut a0 = 0x6745_2301u32;
    let mut b0 = 0xefcd_ab89u32;
    let mut c0 = 0x98ba_dcfeu32;
    let mut d0 = 0x1032_5476u32;
    let k: Vec<u32> = (0..64)
        .map(|i| (((i as f64) + 1.0).sin().abs() * 4_294_967_296.0) as u32)
        .collect();
    for chunk in message.chunks_exact(64) {
        let mut m = [0u32; 16];
        for (i, slot) in m.iter_mut().enumerate() {
            *slot = u32::from_le_bytes(chunk[4 * i..4 * i + 4].try_into().unwrap());
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | (!b & d), i),
                16..=31 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let temp = d;
            d = c;
            c = b;
            let sum = a.wrapping_add(f).wrapping_add(k[i]).wrapping_add(m[g]);
            b = b.wrapping_add(sum.rotate_left(SHIFT[i]));
            a = temp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut out = Vec::with_capacity(16);
    out.extend_from_slice(&a0.to_le_bytes());
    out.extend_from_slice(&b0.to_le_bytes());
    out.extend_from_slice(&c0.to_le_bytes());
    out.extend_from_slice(&d0.to_le_bytes());
    out
}

fn sha1(data: &[u8]) -> Vec<u8> {
    let mut message = data.to_vec();
    let bit_len = (data.len() as u64).wrapping_mul(8);
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());
    let mut h = [0x6745_2301u32, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476, 0xc3d2_e1f0];
    for chunk in message.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(chunk[4 * i..4 * i + 4].try_into().unwrap());
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (i, word) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5a82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ed9_eba1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8f1b_bcdc),
                _ => (b ^ c ^ d, 0xca62_c1d6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = Vec::with_capacity(20);
    for word in h {
        out.extend_from_slice(&word.to_be_bytes());
    }
    out
}

fn sha224(data: &[u8]) -> Vec<u8> {
    sha256_with_iv(
        data,
        [
            0xc105_9ed8u32,
            0x367c_d507,
            0x3070_dd17,
            0xf70e_5939,
            0xffc0_0b31,
            0x6858_1511,
            0x64f9_8fa7,
            0xbefa_4fa4,
        ],
        28,
    )
}

fn sha256(data: &[u8]) -> Vec<u8> {
    sha256_with_iv(
        data,
        [
            0x6a09_e667u32,
            0xbb67_ae85,
            0x3c6e_f372,
            0xa54f_f53a,
            0x510e_527f,
            0x9b05_688c,
            0x1f83_d9ab,
            0x5be0_cd19,
        ],
        32,
    )
}

fn sha256_with_iv(data: &[u8], mut h: [u32; 8], out_len: usize) -> Vec<u8> {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut message = data.to_vec();
    let bit_len = (data.len() as u64).wrapping_mul(8);
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in message.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(chunk[4 * i..4 * i + 4].try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = Vec::with_capacity(32);
    for word in h {
        out.extend_from_slice(&word.to_be_bytes());
    }
    out.truncate(out_len);
    out
}

fn sha512(data: &[u8], sha384: bool) -> Vec<u8> {
    const K: [u64; 80] = [
        0x428a2f98d728ae22, 0x7137449123ef65cd, 0xb5c0fbcfec4d3b2f, 0xe9b5dba58189dbbc,
        0x3956c25bf348b538, 0x59f111f1b605d019, 0x923f82a4af194f9b, 0xab1c5ed5da6d8118,
        0xd807aa98a3030242, 0x12835b0145706fbe, 0x243185be4ee4b28c, 0x550c7dc3d5ffb4e2,
        0x72be5d74f27b896f, 0x80deb1fe3b1696b1, 0x9bdc06a725c71235, 0xc19bf174cf692694,
        0xe49b69c19ef14ad2, 0xefbe4786384f25e3, 0x0fc19dc68b8cd5b5, 0x240ca1cc77ac9c65,
        0x2de92c6f592b0275, 0x4a7484aa6ea6e483, 0x5cb0a9dcbd41fbd4, 0x76f988da831153b5,
        0x983e5152ee66dfab, 0xa831c66d2db43210, 0xb00327c898fb213f, 0xbf597fc7beef0ee4,
        0xc6e00bf33da88fc2, 0xd5a79147930aa725, 0x06ca6351e003826f, 0x142929670a0e6e70,
        0x27b70a8546d22ffc, 0x2e1b21385c26c926, 0x4d2c6dfc5ac42aed, 0x53380d139d95b3df,
        0x650a73548baf63de, 0x766a0abb3c77b2a8, 0x81c2c92e47edaee6, 0x92722c851482353b,
        0xa2bfe8a14cf10364, 0xa81a664bbc423001, 0xc24b8b70d0f89791, 0xc76c51a30654be30,
        0xd192e819d6ef5218, 0xd69906245565a910, 0xf40e35855771202a, 0x106aa07032bbd1b8,
        0x19a4c116b8d2d0c8, 0x1e376c085141ab53, 0x2748774cdf8eeb99, 0x34b0bcb5e19b48a8,
        0x391c0cb3c5c95a63, 0x4ed8aa4ae3418acb, 0x5b9cca4f7763e373, 0x682e6ff3d6b2b8a3,
        0x748f82ee5defb2fc, 0x78a5636f43172f60, 0x84c87814a1f0ab72, 0x8cc702081a6439ec,
        0x90befffa23631e28, 0xa4506cebde82bde9, 0xbef9a3f7b2c67915, 0xc67178f2e372532b,
        0xca273eceea26619c, 0xd186b8c721c0c207, 0xeada7dd6cde0eb1e, 0xf57d4f7fee6ed178,
        0x06f067aa72176fba, 0x0a637dc5a2c898a6, 0x113f9804bef90dae, 0x1b710b35131c471b,
        0x28db77f523047d84, 0x32caab7b40c72493, 0x3c9ebe0a15c9bebc, 0x431d67c49c100d4c,
        0x4cc5d4becb3e42b6, 0x597f299cfc657e2a, 0x5fcb6fab3ad6faec, 0x6c44198c4a475817,
    ];
    let mut message = data.to_vec();
    let bit_len = (data.len() as u128).wrapping_mul(8);
    message.push(0x80);
    while message.len() % 128 != 112 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());
    let mut h: [u64; 8] = if sha384 {
        [
            0xcbbb9d5dc1059ed8, 0x629a292a367cd507, 0x9159015a3070dd17, 0x152fecd8f70e5939,
            0x67332667ffc00b31, 0x8eb44a8768581511, 0xdb0c2e0d64f98fa7, 0x47b5481dbefa4fa4,
        ]
    } else {
        [
            0x6a09e667f3bcc908, 0xbb67ae8584caa73b, 0x3c6ef372fe94f82b, 0xa54ff53a5f1d36f1,
            0x510e527fade682d1, 0x9b05688c2b3e6c1f, 0x1f83d9abfb41bd6b, 0x5be0cd19137e2179,
        ]
    };
    for chunk in message.chunks_exact(128) {
        let mut w = [0u64; 80];
        for i in 0..16 {
            w[i] = u64::from_be_bytes(chunk[8 * i..8 * i + 8].try_into().unwrap());
        }
        for i in 16..80 {
            let s0 = w[i - 15].rotate_right(1) ^ w[i - 15].rotate_right(8) ^ (w[i - 15] >> 7);
            let s1 = w[i - 2].rotate_right(19) ^ w[i - 2].rotate_right(61) ^ (w[i - 2] >> 6);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..80 {
            let s1 = e.rotate_right(14) ^ e.rotate_right(18) ^ e.rotate_right(41);
            let ch = (e & f) ^ (!e & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(28) ^ a.rotate_right(34) ^ a.rotate_right(39);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let count = if sha384 { 6 } else { 8 };
    let mut out = Vec::with_capacity(count * 8);
    for word in h.iter().take(count) {
        out.extend_from_slice(&word.to_be_bytes());
    }
    out
}

fn secure_seed(vm: &mut Vm, o: Value) -> Result<i64> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0x9e37_79b9_7f4a_7c15);
    let counter = COUNTER.fetch_add(0x9e37_79b9_7f4a_7c15, Ordering::Relaxed);
    let id = vm.identity_hash(o).unwrap_or(0) as i64;
    Ok((counter as i64).wrapping_mul(0x2545_f491_4f6c_dd1d) ^ id)
}

fn secure_next(vm: &mut Vm, o: Value) -> Result<u64> {
    let state = vm
        .obj(o)?
        .get("#state")
        .map_or(0, |v| v.long().unwrap_or(0)) as u64;
    let state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    vm.set(o, "#state", J(state as i64))?;
    let mut z = state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    Ok(z ^ (z >> 31))
}

fn crc32_update(current: u32, data: &[u8]) -> u32 {
    let mut crc = !current;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn adler32_update(current: u32, data: &[u8]) -> u32 {
    let mut a = current & 0xffff;
    let mut b = (current >> 16) & 0xffff;
    for &byte in data {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn date_millis(vm: &mut Vm, value: Value) -> Result<i64> {
    if value == Null {
        return Err(vm.exception("java/lang/NullPointerException"));
    }
    let kind = vm.kind(value)?.to_owned();
    if kind == "java/util/Date" {
        return Ok(vm.obj(value)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0)));
    }
    if kind == "java/util/Calendar" || kind == "java/util/GregorianCalendar" {
        return Ok(vm.obj(value)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0)));
    }
    if let Some(inner) = vm.obj(value)?.get("#value") {
        match inner {
            J(v) => return Ok(v),
            I(v) => return Ok(i64::from(v)),
            _ => {}
        }
    }
    Err(vm.exception("java/lang/IllegalArgumentException"))
}

fn decimal_symbols_init(vm: &mut Vm, o: Value, locale: &str) -> Result<()> {
    vm.set(o, "#decimalSeparator", I('.' as i32))?;
    vm.set(o, "#groupingSeparator", I(',' as i32))?;
    let code_text = currency_for_locale(locale);
    let symbol = currency_symbol_for_locale(code_text, locale);
    let currency = vm.string(&symbol)?;
    vm.set(o, "#currencySymbol", currency)?;
    let code = vm.string(code_text)?;
    vm.set(o, "#internationalCurrencySymbol", code)?;
    let locale_value = vm.string(locale)?;
    vm.set(o, "#locale", locale_value)?;
    vm.set(o, "#minusSign", I('-' as i32))?;
    vm.set(o, "#percent", I('%' as i32))?;
    vm.set(o, "#perMill", I('\u{2030}' as i32))?;
    vm.set(o, "#zeroDigit", I('0' as i32))?;
    let nan = vm.string("NaN")?;
    vm.set(o, "#nan", nan)?;
    let infinity = vm.string("\u{221e}")?;
    vm.set(o, "#infinity", infinity)?;
    let exponent = vm.string("E")?;
    vm.set(o, "#exponentSeparator", exponent)?;
    Ok(())
}

fn decimal_format_init(vm: &mut Vm, o: Value, pattern: &str, symbols: Value, locale: &str) -> Result<()> {
    let symbols = if symbols == Null {
        let value = vm.alloc("java/text/DecimalFormatSymbols")?;
        decimal_symbols_init(vm, value, locale)?;
        value
    } else {
        symbols
    };
    vm.set(o, "#symbols", symbols)?;
    let locale_value = vm.string(locale)?;
    vm.set(o, "#locale", locale_value)?;
    let pattern_value = vm.string(pattern)?;
    vm.set(o, "#pattern", pattern_value)?;
    let parsed = parse_decimal_pattern(pattern);
    let positive_prefix = vm.string(&parsed.positive_prefix)?;
    vm.set(o, "#positivePrefix", positive_prefix)?;
    let positive_suffix = vm.string(&parsed.positive_suffix)?;
    vm.set(o, "#positiveSuffix", positive_suffix)?;
    let negative_prefix = vm.string(&parsed.negative_prefix)?;
    vm.set(o, "#negativePrefix", negative_prefix)?;
    let negative_suffix = vm.string(&parsed.negative_suffix)?;
    vm.set(o, "#negativeSuffix", negative_suffix)?;
    vm.set(o, "#minInteger", I(parsed.min_integer))?;
    vm.set(o, "#maxInteger", I(parsed.max_integer))?;
    vm.set(o, "#minFraction", I(parsed.min_fraction))?;
    vm.set(o, "#maxFraction", I(parsed.max_fraction))?;
    vm.set(o, "#grouping", I(parsed.grouping as i32))?;
    vm.set(o, "#multiplier", I(parsed.multiplier))?;
    vm.set(o, "#alwaysDecimal", I(parsed.always_decimal as i32))?;
    let rounding = vm.string("HALF_EVEN")?;
    vm.set(o, "#roundingMode", rounding)?;
    vm.set(o, "#parseBigDecimal", I(0))?;
    vm.set(o, "#negativeExplicit", I(parsed.negative_explicit as i32))?;
    if vm.obj(o)?.get("#currency").is_none() {
        vm.set(o, "#currency", Null)?;
    }
    Ok(())
}

struct DecimalPattern {
    positive_prefix: String,
    positive_suffix: String,
    negative_prefix: String,
    negative_suffix: String,
    min_integer: i32,
    max_integer: i32,
    min_fraction: i32,
    max_fraction: i32,
    grouping: bool,
    multiplier: i32,
    always_decimal: bool,
    negative_explicit: bool,
}

fn split_decimal_pattern(pattern: &str) -> (String, Option<String>) {
    let mut quoted = false;
    for (index, c) in pattern.char_indices() {
        if c == '\'' {
            quoted = !quoted;
        } else if c == ';' && !quoted {
            return (pattern[..index].to_owned(), Some(pattern[index + 1..].to_owned()));
        }
    }
    (pattern.to_owned(), None)
}

fn parse_decimal_subpattern(pattern: &str) -> (String, String, i32, i32, i32, i32, bool, i32, bool) {
    let chars: Vec<char> = pattern.chars().collect();
    let mut prefix = String::new();
    let mut suffix = String::new();
    let mut min_integer = 0;
    let mut max_integer = 0;
    let mut min_fraction = 0;
    let mut max_fraction = 0;
    let mut grouping = false;
    let mut multiplier = 1;
    let mut always_decimal = false;
    let mut in_number = false;
    let mut after_decimal = false;
    let mut seen_digit = false;
    let mut quoted = false;
    let mut index = 0;
    while index < chars.len() {
        let c = chars[index];
        if c == '\'' {
            quoted = !quoted;
            if in_number {
                suffix.push(c);
            } else {
                prefix.push(c);
            }
            index += 1;
            continue;
        }
        if quoted {
            if in_number {
                suffix.push(c);
            } else {
                prefix.push(c);
            }
            index += 1;
            continue;
        }
        match c {
            '0' | '#' => {
                in_number = true;
                seen_digit = true;
                if after_decimal {
                    max_fraction += 1;
                    if c == '0' {
                        min_fraction += 1;
                    }
                } else {
                    max_integer += 1;
                    if c == '0' {
                        min_integer += 1;
                    }
                }
            }
            '.' => {
                in_number = true;
                after_decimal = true;
                always_decimal = true;
            }
            ',' => {
                in_number = true;
                grouping = true;
            }
            '%' => {
                multiplier = 100;
                if in_number {
                    suffix.push(c);
                } else {
                    prefix.push(c);
                }
            }
            '\u{2030}' => {
                multiplier = 1000;
                if in_number {
                    suffix.push(c);
                } else {
                    prefix.push(c);
                }
            }
            _ => {
                if in_number && seen_digit {
                    suffix.push(c);
                } else if !in_number {
                    prefix.push(c);
                } else {
                    suffix.push(c);
                }
            }
        }
        index += 1;
    }
    if min_integer == 0 && max_integer == 0 {
        min_integer = 1;
    }
    if max_integer == 0 {
        max_integer = 309;
    }
    (prefix, suffix, min_integer, max_integer, min_fraction, max_fraction, grouping, multiplier, always_decimal)
}

fn parse_decimal_pattern(pattern: &str) -> DecimalPattern {
    let (positive, negative) = split_decimal_pattern(pattern);
    let (pp, ps, min_i, max_i, min_f, max_f, grouping, multiplier, always) = parse_decimal_subpattern(&positive);
    let (np, ns, negative_explicit) = if let Some(negative) = negative {
        let (np, ns, ..) = parse_decimal_subpattern(&negative);
        (np, ns, true)
    } else {
        (format!("-{pp}"), ps.clone(), false)
    };
    DecimalPattern {
        positive_prefix: pp,
        positive_suffix: ps,
        negative_prefix: np,
        negative_suffix: ns,
        min_integer: min_i,
        max_integer: max_i,
        min_fraction: min_f,
        max_fraction: max_f,
        grouping,
        multiplier,
        always_decimal: always,
        negative_explicit,
    }
}

fn decimal_round(value: f64, max_fraction: i32, mode: &str) -> Result<f64> {
    if !value.is_finite() || max_fraction < 0 {
        return Ok(value);
    }
    let factor = 10f64.powi(max_fraction);
    let scaled = value * factor;
    let floor = scaled.floor();
    let diff = scaled - floor;
    let rounded = match mode {
        "UP" => {
            if diff > 0.0 { floor + 1.0 } else { floor }
        }
        "DOWN" => floor,
        "CEILING" => scaled.ceil(),
        "FLOOR" => floor,
        "HALF_UP" => {
            if diff >= 0.5 { floor + 1.0 } else { floor }
        }
        "HALF_DOWN" => {
            if diff > 0.5 { floor + 1.0 } else { floor }
        }
        "UNNECESSARY" => {
            if diff != 0.0 {
                return Err("rounding necessary".into());
            }
            floor
        }
        _ => {
            if diff > 0.5 {
                floor + 1.0
            } else if diff < 0.5 {
                floor
            } else if (floor as i64) % 2 == 0 {
                floor
            } else {
                floor + 1.0
            }
        }
    };
    Ok(rounded / factor)
}

fn decimal_format_value(vm: &mut Vm, o: Value, value: f64) -> Result<String> {
    let symbols = vm.obj(o)?.get("#symbols").unwrap_or(Null);
    let decimal_sep = if symbols != Null {
        vm.obj(symbols)?.get("#decimalSeparator").map_or('.' as i32, |v| v.int().unwrap_or('.' as i32))
    } else {
        '.' as i32
    };
    let grouping_sep = if symbols != Null {
        vm.obj(symbols)?.get("#groupingSeparator").map_or(',' as i32, |v| v.int().unwrap_or(',' as i32))
    } else {
        ',' as i32
    };
    let decimal_sep = char::from_u32(decimal_sep as u32).unwrap_or('.');
    let grouping_sep = char::from_u32(grouping_sep as u32).unwrap_or(',');
    let nan = if symbols != Null {
        vm.obj(symbols)?.get("#nan").map(|v| vm.text(v).unwrap_or("NaN").to_owned()).unwrap_or_else(|| "NaN".into())
    } else {
        "NaN".into()
    };
    let infinity = if symbols != Null {
        vm.obj(symbols)?.get("#infinity").map(|v| vm.text(v).unwrap_or("\u{221e}").to_owned()).unwrap_or_else(|| "\u{221e}".into())
    } else {
        "\u{221e}".into()
    };
    let negative = value.is_sign_negative() && !value.is_nan();
    let prefix_key = if negative { "#negativePrefix" } else { "#positivePrefix" };
    let suffix_key = if negative { "#negativeSuffix" } else { "#positiveSuffix" };
    let mut prefix = vm.obj(o)?.get(prefix_key).map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
    let mut suffix = vm.obj(o)?.get(suffix_key).map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
    let locale = vm
        .obj(o)?
        .get("#locale")
        .and_then(|v| vm.text(v).ok())
        .map(str::to_owned)
        .unwrap_or_else(crate::timezone::default_locale);
    let currency = vm.obj(o)?.get("#currency").unwrap_or(Null);
    let currency_symbol = if currency != Null {
        let code = vm
            .obj(currency)?
            .get("#code")
            .and_then(|v| vm.text(v).ok())
            .map(str::to_owned)
            .unwrap_or_default();
        currency_symbol_for_locale(&code, &locale)
    } else if symbols != Null {
        vm.obj(symbols)?.get("#currencySymbol").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default()
    } else {
        "$".into()
    };
    prefix = prefix.replace('\u{00a4}', &currency_symbol);
    suffix = suffix.replace('\u{00a4}', &currency_symbol);
    if value.is_nan() {
        return Ok(format!("{prefix}{nan}{suffix}"));
    }
    if value.is_infinite() {
        return Ok(format!("{prefix}{infinity}{suffix}"));
    }
    let multiplier = vm.obj(o)?.get("#multiplier").map_or(1, |v| v.int().unwrap_or(1));
    let max_fraction = vm.obj(o)?.get("#maxFraction").map_or(3, |v| v.int().unwrap_or(3)).max(0);
    let min_fraction = vm.obj(o)?.get("#minFraction").map_or(0, |v| v.int().unwrap_or(0)).clamp(0, max_fraction);
    let min_integer = vm.obj(o)?.get("#minInteger").map_or(1, |v| v.int().unwrap_or(1)).max(0);
    let grouping = vm.obj(o)?.get("#grouping").map_or(1, |v| v.int().unwrap_or(1)) != 0;
    let always_decimal = vm.obj(o)?.get("#alwaysDecimal").map_or(0, |v| v.int().unwrap_or(0)) != 0;
    let mode = vm.obj(o)?.get("#roundingMode").map(|v| vm.text(v).unwrap_or("HALF_EVEN").to_owned()).unwrap_or_else(|| "HALF_EVEN".into());
    let scaled = value.abs() * f64::from(multiplier);
    let rounded = decimal_round(scaled, max_fraction, &mode).map_err(|_| vm.exception("java/lang/ArithmeticException"))?;
    let factor = 10f64.powi(max_fraction);
    let total = (rounded * factor).round() as i128;
    let factor_int = 10i128.pow(max_fraction as u32);
    let integer = total / factor_int;
    let fraction = total % factor_int;
    let mut integer_text = integer.to_string();
    while integer_text.len() < min_integer as usize {
        integer_text.insert(0, '0');
    }
    if grouping {
        let mut grouped = String::new();
        let len = integer_text.len();
        for (index, c) in integer_text.chars().enumerate() {
            if index > 0 && (len - index) % 3 == 0 {
                grouped.push(grouping_sep);
            }
            grouped.push(c);
        }
        integer_text = grouped;
    }
    let mut fraction_text = if max_fraction > 0 {
        format!("{:0width$}", fraction, width = max_fraction as usize)
    } else {
        String::new()
    };
    while fraction_text.len() > min_fraction as usize && fraction_text.ends_with('0') {
        fraction_text.pop();
    }
    let mut out = String::new();
    out.push_str(&prefix);
    out.push_str(&integer_text);
    if !fraction_text.is_empty() || always_decimal || min_fraction > 0 {
        out.push(decimal_sep);
        out.push_str(&fraction_text);
    }
    out.push_str(&suffix);
    Ok(out)
}

fn decimal_parse_value(vm: &mut Vm, o: Value, input: &str) -> Result<Value> {
    let symbols = vm.obj(o)?.get("#symbols").unwrap_or(Null);
    let decimal_sep = if symbols != Null {
        vm.obj(symbols)?.get("#decimalSeparator").map_or('.' as i32, |v| v.int().unwrap_or('.' as i32))
    } else {
        '.' as i32
    };
    let grouping_sep = if symbols != Null {
        vm.obj(symbols)?.get("#groupingSeparator").map_or(',' as i32, |v| v.int().unwrap_or(',' as i32))
    } else {
        ',' as i32
    };
    let decimal_sep = char::from_u32(decimal_sep as u32).unwrap_or('.');
    let grouping_sep = char::from_u32(grouping_sep as u32).unwrap_or(',');
    let mut text = input.trim().to_owned();
    let mut negative = false;
    let positive_prefix = vm.obj(o)?.get("#positivePrefix").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
    let positive_suffix = vm.obj(o)?.get("#positiveSuffix").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
    let negative_prefix = vm.obj(o)?.get("#negativePrefix").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
    let negative_suffix = vm.obj(o)?.get("#negativeSuffix").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
    let locale = vm
        .obj(o)?
        .get("#locale")
        .and_then(|v| vm.text(v).ok())
        .map(str::to_owned)
        .unwrap_or_else(crate::timezone::default_locale);
    let currency = vm.obj(o)?.get("#currency").unwrap_or(Null);
    let currency_symbol = if currency != Null {
        let code = vm
            .obj(currency)?
            .get("#code")
            .and_then(|v| vm.text(v).ok())
            .map(str::to_owned)
            .unwrap_or_default();
        currency_symbol_for_locale(&code, &locale)
    } else if symbols != Null {
        vm.obj(symbols)?.get("#currencySymbol").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default()
    } else {
        "$".into()
    };
    let positive_prefix = positive_prefix.replace('\u{00a4}', &currency_symbol);
    let positive_suffix = positive_suffix.replace('\u{00a4}', &currency_symbol);
    let negative_prefix = negative_prefix.replace('\u{00a4}', &currency_symbol);
    let negative_suffix = negative_suffix.replace('\u{00a4}', &currency_symbol);
    if !negative_prefix.is_empty() && text.starts_with(&negative_prefix) {
        negative = true;
        text = text[negative_prefix.len()..].to_owned();
    } else if !negative_suffix.is_empty() && text.ends_with(&negative_suffix) {
        negative = true;
        text.truncate(text.len() - negative_suffix.len());
    } else if !positive_prefix.is_empty() && text.starts_with(&positive_prefix) {
        text = text[positive_prefix.len()..].to_owned();
    } else if !positive_suffix.is_empty() && text.ends_with(&positive_suffix) {
        text.truncate(text.len() - positive_suffix.len());
    }
    if text.starts_with('-') {
        negative = true;
        text.remove(0);
    } else if text.starts_with('+') {
        text.remove(0);
    }
    let mut multiplier = vm.obj(o)?.get("#multiplier").map_or(1, |v| v.int().unwrap_or(1));
    if text.ends_with('%') {
        text.pop();
        multiplier = 100;
    } else if text.ends_with('\u{2030}') {
        text.pop();
        multiplier = 1000;
    }
    let mut clean = String::new();
    for c in text.chars() {
        if c == grouping_sep {
            continue;
        }
        if c == decimal_sep {
            clean.push('.');
        } else {
            clean.push(c);
        }
    }
    let value: f64 = clean.parse().map_err(|_| vm.exception("java/text/ParseException"))?;
    let value = if negative { -value } else { value } / f64::from(multiplier.max(1));
    let max_fraction = vm.obj(o)?.get("#maxFraction").map_or(3, |v| v.int().unwrap_or(3));
    if max_fraction == 0 && value.fract() == 0.0 && value >= i64::MIN as f64 && value <= i64::MAX as f64 {
        standard::box_primitive(vm, "java/lang/Long", J(value as i64))
    } else {
        standard::box_primitive(vm, "java/lang/Double", D(value))
    }
}

fn currency_info(code: &str) -> (&'static str, i32, i32) {
    match code {
        "USD" => ("$", 2, 840),
        "EUR" => ("\u{20ac}", 2, 978),
        "GBP" => ("\u{00a3}", 2, 826),
        "JPY" => ("\u{00a5}", 0, 392),
        "CNY" => ("\u{00a5}", 2, 156),
        "CAD" => ("C$", 2, 124),
        "AUD" => ("A$", 2, 36),
        "CHF" => ("CHF", 2, 756),
        "KRW" => ("\u{20a9}", 0, 410),
        "INR" => ("\u{20b9}", 2, 356),
        "RUB" => ("\u{20bd}", 2, 643),
        "BRL" => ("R$", 2, 986),
        "SEK" => ("kr", 2, 752),
        "NOK" => ("kr", 2, 578),
        "DKK" => ("kr", 2, 208),
        "PLN" => ("z\u{0142}", 2, 985),
        "TRY" => ("\u{20ba}", 2, 949),
        "MXN" => ("$", 2, 484),
        "SGD" => ("$", 2, 702),
        "HKD" => ("HK$", 2, 344),
        "NZD" => ("NZ$", 2, 554),
        "ZAR" => ("R", 2, 710),
        _ => ("", 2, 0),
    }
}

fn currency_symbol_for_locale(code: &str, locale: &str) -> String {
    let code = code.trim().to_ascii_uppercase();
    if locale_is_chinese(locale) {
        match code.as_str() {
            "CNY" => return "¥".into(),
            "USD" => return "US$".into(),
            "JPY" => return "JP¥".into(),
            "EUR" => return "€".into(),
            "GBP" => return "£".into(),
            "CAD" => return "CA$".into(),
            "AUD" => return "AU$".into(),
            "HKD" => return "HK$".into(),
            "NZD" => return "NZ$".into(),
            "SGD" => return "S$".into(),
            "KRW" => return "₩".into(),
            "INR" => return "₹".into(),
            "RUB" => return "₽".into(),
            "BRL" => return "R$".into(),
            _ => {}
        }
    } else {
        match code.as_str() {
            "CNY" => return "CN¥".into(),
            "USD" => return "$".into(),
            "JPY" => return "¥".into(),
            "EUR" => return "€".into(),
            "GBP" => return "£".into(),
            _ => {}
        }
    }
    let (symbol, _, _) = currency_info(&code);
    if symbol.is_empty() { code } else { symbol.to_owned() }
}

fn currency_display_name(code: &str, locale: &str) -> String {
    let code = code.trim().to_ascii_uppercase();
    if locale_is_chinese(locale) {
        match code.as_str() {
            "CNY" => return "人民币".into(),
            "USD" => return "美元".into(),
            "JPY" => return "日元".into(),
            "EUR" => return "欧元".into(),
            "GBP" => return "英镑".into(),
            "KRW" => return "韩元".into(),
            "HKD" => return "港元".into(),
            "TWD" => return "新台币".into(),
            _ => {}
        }
    }
    code
}

fn currency_object(vm: &mut Vm, code: &str) -> Result<Value> {
    let code = code.trim().to_ascii_uppercase();
    if code.len() != 3 || !code.chars().all(|c| c.is_ascii_alphabetic()) {
        return Err(vm.exception("java/lang/IllegalArgumentException"));
    }
    let (_, fraction, numeric) = currency_info(&code);
    let value = vm.alloc("java/util/Currency")?;
    let code_value = vm.string(&code)?;
    vm.set(value, "#code", code_value)?;
    let symbol = currency_symbol_for_locale(&code, &crate::timezone::default_locale());
    let symbol_value = vm.string(&symbol)?;
    vm.set(value, "#symbol", symbol_value)?;
    vm.set(value, "#fraction", I(fraction))?;
    vm.set(value, "#numeric", I(numeric))?;
    Ok(value)
}

fn currency_for_locale(locale: &str) -> &'static str {
    let country = locale.rsplit(['_', '-']).next().unwrap_or("");
    match country {
        "US" => "USD",
        "CA" => "CAD",
        "AU" => "AUD",
        "GB" | "UK" => "GBP",
        "JP" => "JPY",
        "CN" => "CNY",
        "DE" | "FR" | "IT" | "ES" | "NL" | "AT" | "BE" | "FI" | "IE" | "PT" | "GR" => "EUR",
        "CH" => "CHF",
        "KR" => "KRW",
        "IN" => "INR",
        "BR" => "BRL",
        "RU" => "RUB",
        "SE" => "SEK",
        "NO" => "NOK",
        "DK" => "DKK",
        "PL" => "PLN",
        "TR" => "TRY",
        "MX" => "MXN",
        "SG" => "SGD",
        "HK" => "HKD",
        "NZ" => "NZD",
        "ZA" => "ZAR",
        _ => "USD",
    }
}

fn locale_is_chinese(locale: &str) -> bool {
    locale
        .split(['_', '-'])
        .next()
        .unwrap_or("")
        .eq_ignore_ascii_case("zh")
}

fn month_names_for(locale: &str) -> [&'static str; 12] {
    if locale_is_chinese(locale) {
        [
            "一月", "二月", "三月", "四月", "五月", "六月",
            "七月", "八月", "九月", "十月", "十一月", "十二月",
        ]
    } else {
        [
            "January", "February", "March", "April", "May", "June",
            "July", "August", "September", "October", "November", "December",
        ]
    }
}

fn month_short_names_for(locale: &str) -> [&'static str; 12] {
    if locale_is_chinese(locale) {
        [
            "1月", "2月", "3月", "4月", "5月", "6月",
            "7月", "8月", "9月", "10月", "11月", "12月",
        ]
    } else {
        [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun",
            "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ]
    }
}

fn weekday_names_for(locale: &str) -> [&'static str; 7] {
    if locale_is_chinese(locale) {
        ["星期日", "星期一", "星期二", "星期三", "星期四", "星期五", "星期六"]
    } else {
        ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"]
    }
}

fn weekday_short_names_for(locale: &str) -> [&'static str; 7] {
    if locale_is_chinese(locale) {
        ["周日", "周一", "周二", "周三", "周四", "周五", "周六"]
    } else {
        ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
    }
}

fn am_pm_name(locale: &str, pm: bool) -> &'static str {
    if locale_is_chinese(locale) {
        if pm { "下午" } else { "上午" }
    } else if pm {
        "PM"
    } else {
        "AM"
    }
}

fn era_name(locale: &str, ad: bool) -> &'static str {
    if locale_is_chinese(locale) {
        if ad { "公元" } else { "公元前" }
    } else if ad {
        "AD"
    } else {
        "BC"
    }
}

fn locale_from_args(vm: &Vm, args: &[Value]) -> String {
    for value in args.iter().rev() {
        if vm.kind(*value).ok() == Some("java/util/Locale") {
            if let Ok(text) = vm.text(*value) {
                return text.to_owned();
            }
        }
    }
    crate::timezone::default_locale()
}

fn format_offset(offset_seconds: i32, style: char, width: usize) -> String {
    let total = offset_seconds;
    let sign = if total < 0 { '-' } else { '+' };
    let abs = total.abs();
    let hours = abs / 3600;
    let minutes = (abs % 3600) / 60;
    if style == 'X' && width == 1 {
        if total == 0 {
            return "Z".into();
        }
        return format!("{sign}{hours:02}");
    }
    if style == 'X' && width >= 3 {
        return format!("{sign}{hours:02}:{minutes:02}");
    }
    format!("{sign}{hours:02}{minutes:02}")
}

fn date_symbols_init(vm: &mut Vm, o: Value, locale: &str) -> Result<()> {
    let locale_value = vm.string(locale)?;
    vm.set(o, "#locale", locale_value)?;
    let mut months = Vec::new();
    for name in month_names_for(locale) {
        months.push(vm.string(name)?);
    }
    let months = vm.sequence("[Ljava/lang/String;", &months)?;
    vm.set(o, "#months", months)?;
    let mut short_months = Vec::new();
    for name in month_short_names_for(locale) {
        short_months.push(vm.string(name)?);
    }
    let short_months = vm.sequence("[Ljava/lang/String;", &short_months)?;
    vm.set(o, "#shortMonths", short_months)?;
    let mut weekdays = vec![vm.string("")?];
    for name in weekday_names_for(locale) {
        weekdays.push(vm.string(name)?);
    }
    let weekdays = vm.sequence("[Ljava/lang/String;", &weekdays)?;
    vm.set(o, "#weekdays", weekdays)?;
    let mut short_weekdays = vec![vm.string("")?];
    for name in weekday_short_names_for(locale) {
        short_weekdays.push(vm.string(name)?);
    }
    let short_weekdays = vm.sequence("[Ljava/lang/String;", &short_weekdays)?;
    vm.set(o, "#shortWeekdays", short_weekdays)?;
    let am = vm.string(am_pm_name(locale, false))?;
    let pm = vm.string(am_pm_name(locale, true))?;
    let am_pm = vm.sequence("[Ljava/lang/String;", &[am, pm])?;
    vm.set(o, "#amPm", am_pm)?;
    let bc = vm.string(era_name(locale, false))?;
    let ad = vm.string(era_name(locale, true))?;
    let eras = vm.sequence("[Ljava/lang/String;", &[bc, ad])?;
    vm.set(o, "#eras", eras)?;
    let pattern_chars = vm.string("GyMdkHmsSEDFwWahKzZ")?;
    vm.set(o, "#localPatternChars", pattern_chars)?;
    Ok(())
}

fn date_symbols_zone_strings(vm: &mut Vm, locale: &str) -> Result<Value> {
    let mut zone_rows = Vec::new();
    for zone in crate::timezone_names::zones() {
        let long_std = crate::timezone_names::lookup(locale, zone, false, 1).unwrap_or(zone);
        let short_std = crate::timezone_names::lookup(locale, zone, false, 0).unwrap_or(zone);
        let long_dst = crate::timezone_names::lookup(locale, zone, true, 1).unwrap_or(long_std);
        let short_dst = crate::timezone_names::lookup(locale, zone, true, 0).unwrap_or(short_std);
        let long_generic = crate::timezone_names::lookup_generic(locale, zone, 1).unwrap_or(long_std);
        let short_generic = crate::timezone_names::lookup_generic(locale, zone, 0).unwrap_or(short_std);
        let row = [
            vm.string(zone)?,
            vm.string(long_std)?,
            vm.string(short_std)?,
            vm.string(long_dst)?,
            vm.string(short_dst)?,
            vm.string(long_generic)?,
            vm.string(short_generic)?,
        ];
        zone_rows.push(vm.sequence("[Ljava/lang/String;", &row)?);
    }
    vm.sequence("[[Ljava/lang/String;", &zone_rows)
}

fn date_symbols_array(vm: &Vm, symbols: Option<Value>, key: &str) -> Option<Vec<String>> {
    let symbols = symbols?;
    let array = vm.obj(symbols).ok()?.get(key)?;
    let elements = vm.obj(array).ok()?.elements.clone();
    let mut out = Vec::with_capacity(elements.len());
    for element in elements {
        out.push(vm.text(element).ok()?.to_owned());
    }
    Some(out)
}

fn date_symbols_name(
    vm: &Vm,
    symbols: Option<Value>,
    key: &str,
    index: usize,
    fallback: &str,
) -> String {
    date_symbols_array(vm, symbols, key)
        .and_then(|values| values.get(index).cloned())
        .unwrap_or_else(|| fallback.to_owned())
}
fn clone_string_array(vm: &mut Vm, value: Value) -> Result<Value> {
    let kind = vm.kind(value).unwrap_or("").to_owned();
    if kind.starts_with('[') {
        let elements = vm.obj(value)?.elements.clone();
        let mut copied = Vec::with_capacity(elements.len());
        for element in elements {
            let element_kind = vm.kind(element).unwrap_or("").to_owned();
            if element_kind.starts_with('[') {
                copied.push(clone_string_array(vm, element)?);
            } else {
                copied.push(element);
            }
        }
        vm.sequence(&kind, &copied)
    } else {
        Ok(value)
    }
}

fn clone_date_symbols(vm: &mut Vm, symbols: Value) -> Result<Value> {
    let copy = vm.alloc("java/text/DateFormatSymbols")?;
    for (key, value) in vm.obj(symbols)?.fields.clone() {
        let value = match key.as_str() {
            "#months" | "#shortMonths" | "#weekdays" | "#shortWeekdays" | "#amPm" | "#eras" | "#zoneStrings" => {
                clone_string_array(vm, value)?
            }
            _ => value,
        };
        vm.set(copy, &key, value)?;
    }
    Ok(copy)
}

fn date_field_attribute_name(vm: &Vm, value: Value) -> Option<String> {
    if value == Null {
        return None;
    }
    if let Ok(obj) = vm.obj(value) {
        if let Some(name) = obj.get("#name") {
            if let Ok(text) = vm.text(name) {
                return Some(text.to_owned());
            }
        }
    }
    let text = vm.text(value).ok()?;
    text.strip_prefix("java.text.DateFormat$Field(")
        .and_then(|rest| rest.strip_suffix(')'))
        .map(str::to_owned)
}

fn date_field_for_token(c: char) -> Option<(i32, &'static str)> {
    Some(match c {
        'G' => (0, "era"),
        'y' | 'Y' => (1, "year"),
        'M' => (2, "month"),
        'w' => (3, "week of year"),
        'W' => (4, "week of month"),
        'd' => (5, "day of month"),
        'D' => (6, "day of year"),
        'E' | 'u' | 'e' => (7, "day of week"),
        'F' => (8, "day of week in month"),
        'a' => (9, "am pm"),
        'K' => (10, "hour"),
        'H' => (11, "hour of day"),
        'k' => (-1, "hour of day 1"),
        'h' => (-1, "hour 1"),
        'm' => (12, "minute"),
        's' => (13, "second"),
        'S' => (14, "millisecond"),
        'z' | 'Z' | 'X' => (-1, "time zone"),
        _ => return None,
    })
}

#[derive(Clone, Copy)]
struct DateFieldRange {
    field: i32,
    attribute: &'static str,
    start: i32,
    end: i32,
}

fn date_format_object(vm: &mut Vm, pattern: &str, locale: &str) -> Result<Value> {
    let value = vm.alloc("java/text/SimpleDateFormat")?;
    let pattern = vm.string(pattern)?;
    vm.set(value, "#pattern", pattern)?;
    let tz = standard::default_timezone_object(vm)?;
    vm.set(value, "#timezone", tz)?;
    vm.set(value, "#lenient", I(1))?;
    let locale_value = vm.string(locale)?;
    vm.set(value, "#locale", locale_value)?;
    let symbols = vm.alloc("java/text/DateFormatSymbols")?;
    date_symbols_init(vm, symbols, locale)?;
    vm.set(value, "#symbols", symbols)?;
    Ok(value)
}

fn simple_date_format_parts(vm: &mut Vm, o: Value, date: Value) -> Result<(String, Vec<DateFieldRange>)> {
    let millis = date_millis(vm, date)?;
    let pattern = vm.obj(o)?.get("#pattern").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
    let tz_value = vm.obj(o)?.get("#timezone").unwrap_or(Null);
    let tz = if tz_value == Null { vm.timezone() } else { standard::timezone_for_object(vm, tz_value) };
    let locale = vm.obj(o)?.get("#locale").and_then(|v| vm.text(v).ok()).map(str::to_owned).unwrap_or_else(crate::timezone::default_locale);
    let symbols = vm.obj(o)?.get("#symbols").filter(|v| *v != Null);
    format_simple_date(vm, &pattern, millis, &tz, &locale, symbols)
}

fn simple_date_format_text(vm: &mut Vm, o: Value, date: Value) -> Result<String> {
    Ok(simple_date_format_parts(vm, o, date)?.0)
}

fn simple_date_parse_parts(vm: &mut Vm, o: Value, input: &str) -> Result<(i64, usize)> {
    let pattern = vm.obj(o)?.get("#pattern").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
    let tz_value = vm.obj(o)?.get("#timezone").unwrap_or(Null);
    let tz = if tz_value == Null { vm.timezone() } else { standard::timezone_for_object(vm, tz_value) };
    let locale = vm.obj(o)?.get("#locale").and_then(|v| vm.text(v).ok()).map(str::to_owned).unwrap_or_else(crate::timezone::default_locale);
    let symbols = vm.obj(o)?.get("#symbols").filter(|v| *v != Null);
    parse_simple_date(vm, &pattern, input, &tz, &locale, symbols)
}

fn simple_date_parse_millis(vm: &mut Vm, o: Value, input: &str) -> Result<i64> {
    Ok(simple_date_parse_parts(vm, o, input)?.0)
}

fn date_pattern_for_style(locale: &str, style: i32) -> &'static str {
    let chinese = locale_is_chinese(locale);
    match (style, chinese) {
        (0, true) => "y年M月d日EEEE",
        (0, false) => "EEEE, MMMM d, y",
        (1, true) => "y年M月d日",
        (1, false) => "MMMM d, y",
        (2, true) => "y年M月d日",
        (2, false) => "MMM d, y",
        (_, true) => "y/M/d",
        (_, false) => "M/d/yy",
    }
}

fn time_pattern_for_style(locale: &str, style: i32) -> &'static str {
    let chinese = locale_is_chinese(locale);
    match (style, chinese) {
        (0, true) => "zzzz HH:mm:ss",
        (1, true) => "z HH:mm:ss",
        (2, true) => "HH:mm:ss",
        (_, true) => "HH:mm",
        (0, false) => "h:mm:ss\u{202f}a zzzz",
        (1, false) => "h:mm:ss\u{202f}a z",
        (2, false) => "h:mm:ss\u{202f}a",
        (_, false) => "h:mm\u{202f}a",
    }
}

fn date_time_pattern_for_style(locale: &str, date_style: i32, time_style: i32) -> String {
    let separator = if locale_is_chinese(locale) { " " } else { ", " };
    format!(
        "{}{}{}",
        date_pattern_for_style(locale, date_style),
        separator,
        time_pattern_for_style(locale, time_style)
    )
}

fn style_from_args(args: &[Value], index: usize) -> i32 {
    args.iter()
        .filter_map(|value| value.int().ok())
        .nth(index)
        .unwrap_or(2)
}

fn format_simple_date(
    vm: &mut Vm,
    pattern: &str,
    millis: i64,
    tz: &crate::timezone::TimeZoneData,
    locale: &str,
    symbols: Option<Value>,
) -> Result<(String, Vec<DateFieldRange>)> {
    let fields = standard::calendar_fields(millis, tz);
    let month_names = date_symbols_array(vm, symbols, "#months")
        .unwrap_or_else(|| month_names_for(locale).iter().map(|s| (*s).to_owned()).collect());
    let short_month_names = date_symbols_array(vm, symbols, "#shortMonths")
        .unwrap_or_else(|| month_short_names_for(locale).iter().map(|s| (*s).to_owned()).collect());
    let weekday_names = date_symbols_array(vm, symbols, "#weekdays")
        .unwrap_or_else(|| weekday_names_for(locale).iter().map(|s| (*s).to_owned()).collect());
    let short_weekday_names = date_symbols_array(vm, symbols, "#shortWeekdays")
        .unwrap_or_else(|| weekday_short_names_for(locale).iter().map(|s| (*s).to_owned()).collect());
    let am_pm_names = date_symbols_array(vm, symbols, "#amPm").unwrap_or_else(|| {
        vec![
            am_pm_name(locale, false).to_owned(),
            am_pm_name(locale, true).to_owned(),
        ]
    });
    let era_names = date_symbols_array(vm, symbols, "#eras").unwrap_or_else(|| {
        vec![
            era_name(locale, false).to_owned(),
            era_name(locale, true).to_owned(),
        ]
    });
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = String::new();
    let mut ranges = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        let c = chars[index];
        if c == '\'' {
            if index + 1 < chars.len() && chars[index + 1] == '\'' {
                out.push('\'');
                index += 2;
                continue;
            }
            index += 1;
            while index < chars.len() && chars[index] != '\'' {
                out.push(chars[index]);
                index += 1;
            }
            if index < chars.len() {
                index += 1;
            }
            continue;
        }
        if !c.is_ascii_alphabetic() {
            out.push(c);
            index += 1;
            continue;
        }
        let start = index;
        while index < chars.len() && chars[index] == c {
            index += 1;
        }
        let width = index - start;
        let token = match c {
            'G' => era_names
                .get(if fields.year > 0 { 1 } else { 0 })
                .cloned()
                .unwrap_or_else(|| era_name(locale, fields.year > 0).to_owned()),
            'y' => {
                let year = fields.year;
                if width == 2 {
                    format!("{:02}", year.rem_euclid(100))
                } else {
                    format!("{:0width$}", year, width = width.max(1))
                }
            }
            'Y' => format!("{:0width$}", fields.year, width = width.max(1)),
            'M' => {
                let index = (fields.month - 1).clamp(0, 11) as usize;
                if width >= 4 {
                    month_names.get(index).cloned().unwrap_or_default()
                } else if width == 3 {
                    short_month_names.get(index).cloned().unwrap_or_default()
                } else {
                    format!("{:0width$}", fields.month, width = width)
                }
            }
            'd' => format!("{:0width$}", fields.day, width = width),
            'D' => format!("{:0width$}", fields.day_of_year, width = width),
            'E' => {
                let index = fields.weekday.clamp(0, 6) as usize;
                let names = if width >= 4 { &weekday_names } else { &short_weekday_names };
                names
                    .get(if names.len() == 8 { index + 1 } else { index })
                    .cloned()
                    .unwrap_or_default()
            }
            'u' => ((fields.weekday + 6).rem_euclid(7) + 1).to_string(),
            'a' => am_pm_names
                .get(if fields.hour >= 12 { 1 } else { 0 })
                .cloned()
                .unwrap_or_else(|| am_pm_name(locale, fields.hour >= 12).to_owned()),
            'H' => format!("{:0width$}", fields.hour, width = width),
            'k' => format!("{:0width$}", if fields.hour == 0 { 24 } else { fields.hour }, width = width),
            'K' => format!("{:0width$}", fields.hour % 12, width = width),
            'h' => format!("{:0width$}", if fields.hour % 12 == 0 { 12 } else { fields.hour % 12 }, width = width),
            'm' => format!("{:0width$}", fields.minute, width = width),
            's' => format!("{:0width$}", fields.second, width = width),
            'S' => {
                let millis = fields.millis;
                if width <= 3 {
                    format!("{:0width$}", millis, width = width)
                } else {
                    format!("{:0width$}", millis * 10i64.pow((width - 3) as u32), width = width)
                }
            }
            'z' => {
                let style = if width >= 4 { 1 } else { 0 };
                tz.display_name_for_locale(false, style, &locale)
            }
            'Z' => format_offset(fields.zone_offset as i32, 'Z', width),
            'X' => format_offset(fields.zone_offset as i32, 'X', width),
            'w' => format!("{:0width$}", (fields.day_of_year - 1) / 7 + 1, width = width),
            'W' => format!("{:0width$}", (fields.day - 1) / 7 + 1, width = width),
            'F' => format!("{:0width$}", (fields.day - 1) / 7 + 1, width = width),
            'e' => ((fields.weekday + 6).rem_euclid(7) + 1).to_string(),
            _ => c.to_string(),
        };
        let out_start = out.chars().count() as i32;
        out.push_str(&token);
        let out_end = out_start + token.chars().count() as i32;
        if let Some((field, attribute)) = date_field_for_token(c) {
            ranges.push(DateFieldRange {
                field,
                attribute,
                start: out_start,
                end: out_end,
            });
        }
    }
    Ok((out, ranges))
}

fn parse_simple_date(
    vm: &mut Vm,
    pattern: &str,
    input: &str,
    tz: &crate::timezone::TimeZoneData,
    locale: &str,
    symbols: Option<Value>,
) -> Result<(i64, usize)> {
    let month_names = date_symbols_array(vm, symbols, "#months")
        .unwrap_or_else(|| month_names_for(locale).iter().map(|s| (*s).to_owned()).collect());
    let short_month_names = date_symbols_array(vm, symbols, "#shortMonths")
        .unwrap_or_else(|| month_short_names_for(locale).iter().map(|s| (*s).to_owned()).collect());
    let weekday_names = date_symbols_array(vm, symbols, "#weekdays")
        .unwrap_or_else(|| weekday_names_for(locale).iter().map(|s| (*s).to_owned()).collect());
    let short_weekday_names = date_symbols_array(vm, symbols, "#shortWeekdays")
        .unwrap_or_else(|| weekday_short_names_for(locale).iter().map(|s| (*s).to_owned()).collect());
    let am_pm_names = date_symbols_array(vm, symbols, "#amPm").unwrap_or_else(|| {
        vec![
            am_pm_name(locale, false).to_owned(),
            am_pm_name(locale, true).to_owned(),
        ]
    });
    let era_names = date_symbols_array(vm, symbols, "#eras").unwrap_or_else(|| {
        vec![
            era_name(locale, false).to_owned(),
            era_name(locale, true).to_owned(),
        ]
    });
    let pattern_chars: Vec<char> = pattern.chars().collect();
    let input_chars: Vec<char> = input.chars().collect();
    let mut pi = 0usize;
    let mut ii = 0usize;
    let mut year = 1970i64;
    let mut month = 1i64;
    let mut day = 1i64;
    let mut hour = 0i64;
    let mut minute = 0i64;
    let mut second = 0i64;
    let mut millis = 0i64;
    let mut ampm: Option<bool> = None;
    let mut offset: Option<i64> = None;
    let read_digits = |input: &[char], at: &mut usize, max: usize| -> String {
        let mut out = String::new();
        while *at < input.len() && out.len() < max && input[*at].is_ascii_digit() {
            out.push(input[*at]);
            *at += 1;
        }
        out
    };
    while pi < pattern_chars.len() {
        let c = pattern_chars[pi];
        if c == '\'' {
            if pi + 1 < pattern_chars.len() && pattern_chars[pi + 1] == '\'' {
                if input_chars.get(ii) != Some(&'\'') {
                    return Err(vm.exception("java/text/ParseException"));
                }
                ii += 1;
                pi += 2;
                continue;
            }
            pi += 1;
            while pi < pattern_chars.len() && pattern_chars[pi] != '\'' {
                if input_chars.get(ii) != Some(&pattern_chars[pi]) {
                    return Err(vm.exception("java/text/ParseException"));
                }
                ii += 1;
                pi += 1;
            }
            if pi < pattern_chars.len() {
                pi += 1;
            }
            continue;
        }
        if !c.is_ascii_alphabetic() {
            if input_chars.get(ii) != Some(&c) {
                return Err(vm.exception("java/text/ParseException"));
            }
            ii += 1;
            pi += 1;
            continue;
        }
        let start = pi;
        while pi < pattern_chars.len() && pattern_chars[pi] == c {
            pi += 1;
        }
        let width = pi - start;
        match c {
            'y' | 'Y' => {
                let digits = read_digits(&input_chars, &mut ii, if width == 2 { 2 } else { 4 });
                if digits.is_empty() {
                    return Err(vm.exception("java/text/ParseException"));
                }
                let mut value: i64 = digits.parse().map_err(|_| vm.exception("java/text/ParseException"))?;
                if width == 2 {
                    value += if value < 70 { 2000 } else { 1900 };
                }
                year = value;
            }
            'M' => {
                if width >= 3 {
                    let rest: String = input_chars[ii..].iter().collect();
                    let lower = rest.to_lowercase();
                    let mut found = None;
                    for (index, name) in month_names.iter().enumerate() {
                        if lower.starts_with(&name.to_lowercase()) {
                            found = Some((index + 1, name.chars().count()));
                            break;
                        }
                    }
                    if found.is_none() {
                        for (index, name) in short_month_names.iter().enumerate() {
                            if lower.starts_with(&name.to_lowercase()) {
                                found = Some((index + 1, name.chars().count()));
                                break;
                            }
                        }
                    }
                    let (value, len) = found.ok_or_else(|| vm.exception("java/text/ParseException"))?;
                    month = value as i64;
                    ii += len;
                } else {
                    let digits = read_digits(&input_chars, &mut ii, 2);
                    if digits.is_empty() {
                        return Err(vm.exception("java/text/ParseException"));
                    }
                    month = digits.parse().map_err(|_| vm.exception("java/text/ParseException"))?;
                }
            }
            'd' => {
                let digits = read_digits(&input_chars, &mut ii, 2);
                if digits.is_empty() { return Err(vm.exception("java/text/ParseException")); }
                day = digits.parse().map_err(|_| vm.exception("java/text/ParseException"))?;
            }
            'H' | 'k' | 'K' | 'h' => {
                let digits = read_digits(&input_chars, &mut ii, 2);
                if digits.is_empty() { return Err(vm.exception("java/text/ParseException")); }
                hour = digits.parse().map_err(|_| vm.exception("java/text/ParseException"))?;
                if c == 'k' && hour == 24 { hour = 0; }
                if c == 'K' || c == 'h' {
                    if hour == 12 { hour = 0; }
                }
            }
            'm' => {
                let digits = read_digits(&input_chars, &mut ii, 2);
                if digits.is_empty() { return Err(vm.exception("java/text/ParseException")); }
                minute = digits.parse().map_err(|_| vm.exception("java/text/ParseException"))?;
            }
            's' => {
                let digits = read_digits(&input_chars, &mut ii, 2);
                if digits.is_empty() { return Err(vm.exception("java/text/ParseException")); }
                second = digits.parse().map_err(|_| vm.exception("java/text/ParseException"))?;
            }
            'S' => {
                let digits = read_digits(&input_chars, &mut ii, width.max(3));
                if digits.is_empty() { return Err(vm.exception("java/text/ParseException")); }
                let mut value: i64 = digits.parse().map_err(|_| vm.exception("java/text/ParseException"))?;
                for _ in digits.len()..3 {
                    value *= 10;
                }
                millis = value;
            }
            'a' => {
                let rest: String = input_chars[ii..].iter().collect();
                let lower = rest.to_lowercase();
                let candidates = [
                    (false, am_pm_names.first().cloned().unwrap_or_else(|| am_pm_name(locale, false).to_owned())),
                    (true, am_pm_names.get(1).cloned().unwrap_or_else(|| am_pm_name(locale, true).to_owned())),
                    (false, "AM".to_owned()),
                    (true, "PM".to_owned()),
                ];
                let mut matched = None;
                for (pm, name) in candidates {
                    if lower.starts_with(&name.to_lowercase()) {
                        matched = Some((pm, name.chars().count()));
                        break;
                    }
                }
                let Some((pm, len)) = matched else {
                    return Err(vm.exception("java/text/ParseException"));
                };
                ampm = Some(pm);
                ii += len;
            }
            'E' | 'u' | 'e' => {
                let rest: String = input_chars[ii..].iter().collect();
                let lower = rest.to_lowercase();
                let mut consumed = 0usize;
                for name in weekday_names
                    .iter()
                    .chain(short_weekday_names.iter())
                    .filter(|name| !name.is_empty())
                {
                    if lower.starts_with(&name.to_lowercase()) {
                        consumed = name.chars().count();
                        break;
                    }
                }
                if consumed == 0 {
                    for name in weekday_names_for("en_US")
                        .iter()
                        .chain(weekday_short_names_for("en_US").iter())
                    {
                        if lower.starts_with(&name.to_lowercase()) {
                            consumed = name.chars().count();
                            break;
                        }
                    }
                }
                if consumed == 0 && c == 'u' {
                    let digits = read_digits(&input_chars, &mut ii, 1);
                    if digits.is_empty() { return Err(vm.exception("java/text/ParseException")); }
                } else if consumed == 0 {
                    return Err(vm.exception("java/text/ParseException"));
                } else {
                    ii += consumed;
                }
            }
            'z' => {
                let rest: String = input_chars[ii..].iter().collect();
                let lower = rest.to_lowercase();
                if lower.starts_with("gmt") || lower.starts_with("utc") {
                    let prefix = if lower.starts_with("gmt") { 3 } else { 3 };
                    ii += prefix;
                    let rest2: String = input_chars[ii..].iter().collect();
                    if let Some(parsed) = parse_offset_text(&rest2) {
                        offset = Some(parsed.0);
                        ii += parsed.1;
                    } else {
                        offset = Some(0);
                    }
                } else {
                    let mut consumed = 0usize;
                    for name in ["UTC", "GMT"] {
                        if lower.starts_with(&name.to_lowercase()) {
                            consumed = name.len();
                            offset = Some(0);
                            break;
                        }
                    }
                    if consumed == 0 {
                        while ii < input_chars.len() && !input_chars[ii].is_whitespace() {
                            ii += 1;
                        }
                    } else {
                        ii += consumed;
                    }
                }
            }
            'Z' | 'X' => {
                let rest: String = input_chars[ii..].iter().collect();
                if let Some((value, len)) = parse_offset_text(&rest) {
                    offset = Some(value);
                    ii += len;
                } else {
                    return Err(vm.exception("java/text/ParseException"));
                }
            }
            'G' => {
                let rest: String = input_chars[ii..].iter().collect();
                let lower = rest.to_lowercase();
                let candidates = [
                    era_names.get(1).cloned().unwrap_or_else(|| era_name(locale, true).to_owned()),
                    era_names.first().cloned().unwrap_or_else(|| era_name(locale, false).to_owned()),
                    "AD".to_owned(),
                    "BC".to_owned(),
                ];
                let mut consumed = 0usize;
                for name in candidates {
                    if lower.starts_with(&name.to_lowercase()) {
                        consumed = name.chars().count();
                        break;
                    }
                }
                if consumed == 0 {
                    return Err(vm.exception("java/text/ParseException"));
                }
                ii += consumed;
            }
            'D' | 'w' | 'W' | 'F' => {
                let digits = read_digits(&input_chars, &mut ii, 3);
                if digits.is_empty() { return Err(vm.exception("java/text/ParseException")); }
            }
            _ => {
                let digits = read_digits(&input_chars, &mut ii, width.max(2));
                if digits.is_empty() { return Err(vm.exception("java/text/ParseException")); }
            }
        }
    }
    if let Some(pm) = ampm {
        if pm && hour < 12 {
            hour += 12;
        } else if !pm && hour == 12 {
            hour = 0;
        }
    }
    if let Some(offset) = offset {
        let days = standard::days_from_civil(year, month, day);
        return Ok((days * 86_400_000 + hour * 3_600_000 + minute * 60_000 + second * 1000 + millis - offset * 1000, ii));
    }
    let fields = standard::CalendarFields {
        year,
        month,
        day,
        hour,
        minute,
        second,
        millis,
        weekday: 0,
        day_of_year: 0,
        zone_offset: 0,
        dst_offset: 0,
    };
    Ok((standard::calendar_to_millis(&fields, tz), ii))
}

fn parse_offset_text(text: &str) -> Option<(i64, usize)> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return None;
    }
    if chars[0] == 'Z' {
        return Some((0, 1));
    }
    if chars[0] != '+' && chars[0] != '-' {
        return None;
    }
    let sign = if chars[0] == '+' { 1i64 } else { -1i64 };
    let mut index = 1usize;
    let mut digits = String::new();
    while index < chars.len() && digits.len() < 4 && chars[index].is_ascii_digit() {
        digits.push(chars[index]);
        index += 1;
    }
    if digits.len() < 2 {
        return None;
    }
    let hours: i64 = digits[..2].parse().ok()?;
    let minutes: i64 = if digits.len() >= 4 { digits[2..4].parse().ok()? } else { 0 };
    if index < chars.len() && chars[index] == ':' {
        index += 1;
        let mut mins = String::new();
        while index < chars.len() && mins.len() < 2 && chars[index].is_ascii_digit() {
            mins.push(chars[index]);
            index += 1;
        }
        if !mins.is_empty() {
            return Some((sign * (hours * 3600 + mins.parse::<i64>().ok()? * 60), index));
        }
    }
    Some((sign * (hours * 3600 + minutes * 60), index))
}

enum VarSlot {
    Array(Value, usize),
    Field(Option<Value>),
}

fn class_descriptor(vm: &mut Vm, value: Value) -> Result<String> {
    if value == Null {
        return Err(vm.exception("java/lang/NullPointerException"));
    }
    let kind = vm.kind(value)?.to_owned();
    if kind == "java/lang/Class" {
        let name = vm.text(value)?.to_owned();
        let name = if name.contains('.') && !name.starts_with('[') {
            name.replace('.', "/")
        } else {
            name
        };
        return Ok(standard::class_name_to_descriptor(&name));
    }
    if kind == "java/lang/String" {
        return Ok(standard::class_name_to_descriptor(vm.text(value)?));
    }
    Err(vm.exception("java/lang/IllegalArgumentException"))
}

fn method_type_object(vm: &mut Vm, desc: &str) -> Result<Value> {
    let value = vm.alloc("java/lang/invoke/MethodType")?;
    let desc = vm.string(desc)?;
    vm.set(value, "#desc", desc)?;
    Ok(value)
}

fn method_type_desc(vm: &mut Vm, value: Value) -> Result<String> {
    if value == Null {
        return Err(vm.exception("java/lang/NullPointerException"));
    }
    let kind = vm.kind(value)?.to_owned();
    if kind == "java/lang/invoke/MethodType" {
        return Ok(vm.obj(value)?.get("#desc").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default());
    }
    if kind == "java/lang/String" {
        return Ok(vm.text(value)?.to_owned());
    }
    Err(vm.exception("java/lang/IllegalArgumentException"))
}

fn method_lookup(vm: &mut Vm, class: &str) -> Result<Value> {
    let lookup = vm.alloc("java/lang/invoke/MethodHandles$Lookup")?;
    let class_value = vm.intern("java/lang/Class", class)?;
    vm.set(lookup, "#lookupClass", class_value)?;
    Ok(lookup)
}

fn method_handle(
    vm: &mut Vm,
    kind: &str,
    owner: &str,
    name: &str,
    desc: &str,
    field_desc: &str,
    bound: Value,
) -> Result<Value> {
    let handle = vm.alloc("java/lang/invoke/MethodHandle")?;
    let kind_value = vm.string(kind)?;
    vm.set(handle, "#kind", kind_value)?;
    let owner_value = vm.string(owner)?;
    vm.set(handle, "#owner", owner_value)?;
    let name_value = vm.string(name)?;
    vm.set(handle, "#name", name_value)?;
    let desc_value = vm.string(desc)?;
    vm.set(handle, "#desc", desc_value)?;
    let field_value = vm.string(field_desc)?;
    vm.set(handle, "#fieldDesc", field_value)?;
    vm.set(handle, "#bound", bound)?;
    let type_desc = if kind == "constructor" {
        let prefix = desc.strip_suffix('V').unwrap_or(desc);
        format!("{prefix}L{owner};")
    } else {
        desc.to_owned()
    };
    let type_value = method_type_object(vm, &type_desc)?;
    vm.set(handle, "#type", type_value)?;
    Ok(handle)
}

fn is_primitive_desc(desc: &str) -> bool {
    matches!(desc, "Z" | "B" | "S" | "C" | "I" | "J" | "F" | "D")
}

fn adapt_handle_args(vm: &mut Vm, desc: &str, values: &mut [Value]) -> Result<()> {
    let method = Method::new("", "", desc);
    let sig = method.signature()?;
    for (index, arg_desc) in sig.args.iter().enumerate() {
        let Some(slot) = values.get_mut(index) else {
            break;
        };
        if is_primitive_desc(arg_desc) {
            if *slot == Null {
                return Err(vm.exception("java/lang/NullPointerException"));
            }
            *slot = standard::unbox_field_value(vm, arg_desc, *slot)?;
        } else if !slot.matches(arg_desc) {
            if let Ref(_) = slot {
            } else {
                let class = match *slot {
                    I(_) => "java/lang/Integer",
                    J(_) => "java/lang/Long",
                    F(_) => "java/lang/Float",
                    D(_) => "java/lang/Double",
                    _ => "java/lang/Object",
                };
                *slot = standard::box_primitive(vm, class, *slot)?;
            }
        }
    }
    Ok(())
}

fn default_array_value(desc: &str) -> Value {
    match desc.as_bytes().first() {
        Some(b'J') => J(0),
        Some(b'F') => F(0.0),
        Some(b'D') => D(0.0),
        Some(b'I' | b'B' | b'S' | b'C' | b'Z') => I(0),
        _ => Null,
    }
}

fn handle_invoke(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    handle: Value,
    args: &[Value],
    box_result: bool,
) -> Result<Value> {
    let kind = vm.obj(handle)?.get("#kind").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
    let owner = vm.obj(handle)?.get("#owner").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
    let name = vm.obj(handle)?.get("#name").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
    let desc = vm.obj(handle)?.get("#desc").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
    let field_desc = vm.obj(handle)?.get("#fieldDesc").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
    let bound = vm.obj(handle)?.get("#bound").unwrap_or(Null);
    let mut values = args.to_vec();
    if bound != Null {
        values.insert(0, bound);
    }
    let type_desc = vm.obj(handle)?.get("#type").and_then(|v| vm.obj(v).ok()).and_then(|v| v.get("#desc")).map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_else(|| desc.clone());
    let method = Method::new("", "", &type_desc);
    let sig = method.signature()?;
    let ret = sig.ret.to_owned();
    let finish = |vm: &mut Vm, result: Value| -> Result<Value> {
        if ret == "V" {
            return Ok(if box_result { Null } else { Void });
        }
        if box_result {
            standard::box_field_value(vm, &ret, result)
        } else {
            Ok(result)
        }
    };
    match kind.as_str() {
        "insert" => {
            let target = vm.obj(handle)?.get("#target").unwrap_or(Null);
            let position = vm.obj(handle)?.get("#position").map_or(0, |v| v.int().unwrap_or(0)).max(0) as usize;
            let insert = vm.obj(handle)?.get("#insert").unwrap_or(Null);
            let items = if insert == Null { Vec::new() } else { vm.obj(insert)?.elements.clone() };
            let mut combined = values.clone();
            let at = position.min(combined.len());
            for (offset, item) in items.into_iter().enumerate() {
                combined.insert(at + offset, item);
            }
            return handle_invoke(vm, h, target, &combined, box_result);
        }
        "drop" => {
            let target = vm.obj(handle)?.get("#target").unwrap_or(Null);
            let position = vm.obj(handle)?.get("#position").map_or(0, |v| v.int().unwrap_or(0)).max(0) as usize;
            let count = vm.obj(handle)?.get("#dropCount").map_or(0, |v| v.int().unwrap_or(0)).max(0) as usize;
            let mut combined = values.clone();
            let at = position.min(combined.len());
            let end = (at + count).min(combined.len());
            combined.drain(at..end);
            return handle_invoke(vm, h, target, &combined, box_result);
        }
        "constant" => {
            let value = vm.obj(handle)?.get("#value").unwrap_or(Null);
            return finish(vm, value);
        }
        "identity" => {
            let value = values.first().copied().unwrap_or(Null);
            return finish(vm, value);
        }
        "zero" => {
            let value = Value::default_for(&ret)?;
            return finish(vm, value);
        }
        "arrayConstructor" => {
            let array_class = vm.obj(handle)?.get("#arrayClass").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let len = values.first().copied().unwrap_or(I(0)).int()?.max(0) as usize;
            let component = array_class.strip_prefix('[').unwrap_or(&array_class);
            let default = default_array_value(component);
            let elements = vec![default; len];
            let value = vm.sequence(&array_class, &elements)?;
            return finish(vm, value);
        }
        "arrayLength" => {
            let array = values.first().copied().unwrap_or(Null);
            if array == Null {
                return Err(vm.exception("java/lang/NullPointerException"));
            }
            let len = vm.obj(array)?.elements.len() as i32;
            return finish(vm, I(len));
        }
        "static" => {
            let method = Method::new(&owner, &name, &desc);
            adapt_handle_args(vm, &desc, &mut values)?;
            let result = vm.call_static(h, &method, &values)?;
            return finish(vm, result);
        }
        "virtual" => {
            if values.is_empty() {
                return Err(vm.exception("java/lang/NullPointerException"));
            }
            let receiver = values.remove(0);
            if receiver == Null {
                return Err(vm.exception("java/lang/NullPointerException"));
            }
            let method = Method::new(&owner, &name, &desc);
            adapt_handle_args(vm, &desc, &mut values)?;
            let result = vm.call(h, receiver, &method, &values)?;
            return finish(vm, result);
        }
        "constructor" => {
            adapt_handle_args(vm, &desc, &mut values)?;
            let result = vm.construct(h, &owner, &desc, &values)?;
            return finish(vm, result);
        }
        "getter" => {
            if values.is_empty() {
                return Err(vm.exception("java/lang/NullPointerException"));
            }
            let receiver = values[0];
            if receiver == Null {
                return Err(vm.exception("java/lang/NullPointerException"));
            }
            let value = vm.obj(receiver)?.get(&name).unwrap_or_else(|| Value::default_for(&field_desc).unwrap_or(Null));
            return finish(vm, value);
        }
        "staticGetter" => {
            let value = vm.field(h, &Method::new(&owner, &name, &field_desc))?;
            return finish(vm, value);
        }
        "setter" => {
            if values.len() < 2 {
                return Err(vm.exception("java/lang/NullPointerException"));
            }
            let receiver = values[0];
            if receiver == Null {
                return Err(vm.exception("java/lang/NullPointerException"));
            }
            let value = standard::unbox_field_value(vm, &field_desc, values[1])?;
            vm.set(receiver, &name, value)?;
            return finish(vm, Void);
        }
        "staticSetter" => {
            let value = standard::unbox_field_value(vm, &field_desc, values.first().copied().unwrap_or(Null))?;
            vm.statics.insert(Method::new(&owner, &name, &field_desc), value);
            return finish(vm, Void);
        }
        _ => return Err(vm.exception("java/lang/UnsupportedOperationException")),
    }
}

fn var_handle_object(
    vm: &mut Vm,
    owner: &str,
    name: &str,
    field_desc: &str,
    static_field: bool,
    array: bool,
    array_class: &str,
) -> Result<Value> {
    let handle = vm.alloc("java/lang/invoke/VarHandle")?;
    let owner_value = vm.string(owner)?;
    vm.set(handle, "#owner", owner_value)?;
    let name_value = vm.string(name)?;
    vm.set(handle, "#name", name_value)?;
    let desc_value = vm.string(field_desc)?;
    vm.set(handle, "#fieldDesc", desc_value)?;
    vm.set(handle, "#static", I(static_field as i32))?;
    vm.set(handle, "#array", I(array as i32))?;
    let array_value = vm.string(array_class)?;
    vm.set(handle, "#arrayClass", array_value)?;
    Ok(handle)
}

fn var_handle_slot(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    handle: Value,
    args: &[Value],
) -> Result<(Value, VarSlot)> {
    let owner = vm.obj(handle)?.get("#owner").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
    let name = vm.obj(handle)?.get("#name").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
    let field_desc = vm.obj(handle)?.get("#fieldDesc").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
    let static_field = vm.obj(handle)?.get("#static").map_or(0, |v| v.int().unwrap_or(0)) != 0;
    let array = vm.obj(handle)?.get("#array").map_or(0, |v| v.int().unwrap_or(0)) != 0;
    if array {
        let array_value = args.first().copied().unwrap_or(Null);
        if array_value == Null {
            return Err(vm.exception("java/lang/NullPointerException"));
        }
        let index = args.get(1).copied().unwrap_or(I(0)).int()?.max(0) as usize;
        let current = vm.obj(array_value)?.elements.get(index).copied().unwrap_or_else(|| default_array_value(&field_desc));
        return Ok((current, VarSlot::Array(array_value, index)));
    }
    if static_field {
        let current = vm.field(h, &Method::new(&owner, &name, &field_desc))?;
        return Ok((current, VarSlot::Field(None)));
    }
    let receiver = args.first().copied().unwrap_or(Null);
    if receiver == Null {
        return Err(vm.exception("java/lang/NullPointerException"));
    }
    let current = vm.obj(receiver)?.get(&name).unwrap_or_else(|| Value::default_for(&field_desc).unwrap_or(Null));
    Ok((current, VarSlot::Field(Some(receiver))))
}

fn var_handle_store(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    handle: Value,
    slot: VarSlot,
    value: Value,
) -> Result<()> {
    let owner = vm.obj(handle)?.get("#owner").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
    let name = vm.obj(handle)?.get("#name").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
    let field_desc = vm.obj(handle)?.get("#fieldDesc").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
    let value = standard::unbox_field_value(vm, &field_desc, value)?;
    match slot {
        VarSlot::Array(array, index) => {
            let mut elements = vm.obj(array)?.elements.clone();
            if index >= elements.len() {
                return Err(vm.exception("java/lang/ArrayIndexOutOfBoundsException"));
            }
            elements[index] = value;
            vm.obj_mut(array)?.elements = elements;
        }
        VarSlot::Field(Some(receiver)) => {
            vm.set(receiver, &name, value)?;
        }
        VarSlot::Field(None) => {
            let _ = h;
            vm.statics.insert(Method::new(&owner, &name, &field_desc), value);
        }
    }
    Ok(())
}

fn var_handle_result(vm: &mut Vm, handle: Value, desc: &str, value: Value) -> Result<Value> {
    let method = Method::new("", "", desc);
    let sig = method.signature()?;
    if sig.ret == "V" {
        return Ok(Void);
    }
    if sig.ret.starts_with('L') || sig.ret.starts_with('[') {
        if matches!(value, I(_) | J(_) | F(_) | D(_)) {
            let mut field_desc = vm.obj(handle)?.get("#fieldDesc").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            if field_desc.is_empty() {
                let array_class = vm.obj(handle)?.get("#arrayClass").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
                field_desc = array_class.strip_prefix('[').unwrap_or(&array_class).to_owned();
            }
            return standard::box_field_value(vm, &field_desc, value);
        }
    }
    Ok(value)
}

fn var_handle_get(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    handle: Value,
    args: &[Value],
) -> Result<Value> {
    let (current, _) = var_handle_slot(vm, h, handle, args)?;
    Ok(current)
}

fn var_handle_set(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    handle: Value,
    args: &[Value],
) -> Result<()> {
    let (_, slot) = var_handle_slot(vm, h, handle, args)?;
    let value = args.last().copied().unwrap_or(Null);
    var_handle_store(vm, h, handle, slot, value)
}

fn proxy_method_object(vm: &mut Vm, owner: &str, name: &str, desc: &str) -> Result<Value> {
    let method = vm.alloc("java/lang/reflect/Method")?;
    let name_value = vm.string(name)?;
    vm.set(method, "#name", name_value)?;
    let desc_value = vm.string(desc)?;
    vm.set(method, "#descriptor", desc_value)?;
    vm.set(method, "#modifiers", I(1))?;
    let declaring = vm.intern("java/lang/Class", owner)?;
    vm.set(method, "#declaringClass", declaring)?;
    let signature = Method::new(owner, name, desc);
    let sig = signature.signature()?;
    let ret = vm.intern("java/lang/Class", &standard::descriptor_class_name(sig.ret))?;
    vm.set(method, "#returnType", ret)?;
    let mut params = Vec::new();
    for arg in sig.args {
        params.push(vm.intern("java/lang/Class", &standard::descriptor_class_name(arg))?);
    }
    let params = vm.sequence("[Ljava/lang/Class;", &params)?;
    vm.set(method, "#parameterTypes", params)?;
    let annotations = vm.sequence("[Ljava/lang/annotation/Annotation;", &[])?;
    vm.set(method, "#annotations", annotations)?;
    Ok(method)
}

fn proxy_invoke(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    proxy: Value,
    handler: Value,
    m: &Method,
    args: &[Value],
) -> Result<Value> {
    let method = proxy_method_object(vm, &m.owner, &m.name, &m.desc)?;
    let signature = Method::new(&m.owner, &m.name, &m.desc);
    let sig = signature.signature()?;
    let mut boxed_args = Vec::with_capacity(args.len());
    for (index, value) in args.iter().enumerate() {
        let arg_desc = sig.args.get(index).copied().unwrap_or("Ljava/lang/Object;");
        boxed_args.push(standard::box_field_value(vm, arg_desc, *value)?);
    }
    let arguments = object_array(vm, &boxed_args)?;
    let result = vm.call(
        h,
        handler,
        &Method::new(
            "java/lang/reflect/InvocationHandler",
            "invoke",
            "(Ljava/lang/Object;Ljava/lang/reflect/Method;[Ljava/lang/Object;)Ljava/lang/Object;",
        ),
        &[proxy, method, arguments],
    )?;
    let sig = m.signature()?;
    if sig.ret == "V" {
        return Ok(Void);
    }
    if is_primitive_desc(sig.ret) {
        if result == Null {
            return Err(vm.exception("java/lang/NullPointerException"));
        }
        return standard::unbox_field_value(vm, sig.ret, result);
    }
    Ok(result)
}

fn instant_parts(vm: &Vm, value: Value) -> Result<(i64, i32)> {
    let seconds = vm
        .obj(value)?
        .get("#seconds")
        .map_or(0, |v| v.long().unwrap_or(0));
    let nanos = vm
        .obj(value)?
        .get("#nanos")
        .map_or(0, |v| v.int().unwrap_or(0));
    Ok((seconds, nanos))
}
