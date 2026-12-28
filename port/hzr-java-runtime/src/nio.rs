//! Bounded `java.nio` bindings: heap ByteBuffer, FileChannel, WatchService,
//! Path/FileSystem helpers, and file attribute views backed by `VirtualFs`.
use super::fs::{epoch_millis, FsMetadata, OpenOptions, MAX_FILE, MAX_WATCH_EVENTS, MAX_WATCHES};
use super::{
    Bindings, Error, Method, Result, Value::{self, *}, VirtualFs, Vm,
};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const PATH: &str = "java/nio/file/Path";
const FILES: &str = "java/nio/file/Files";
const BYTE_BUFFER: &str = "java/nio/ByteBuffer";
const FILE_CHANNEL: &str = "java/nio/channels/FileChannel";
const WATCH_SERVICE: &str = "java/nio/file/WatchService";
const WATCH_KEY: &str = "java/nio/file/WatchKey";
const WATCH_EVENT: &str = "java/nio/file/WatchEvent";
const FILE_TIME: &str = "java/nio/file/attribute/FileTime";
const INSTANT: &str = "java/time/Instant";
const MAPPED_BUFFER: &str = "java/nio/MappedByteBuffer";
const FILE_LOCK: &str = "java/nio/channels/FileLock";
const MAP_MODE: &str = "java/nio/channels/FileChannel$MapMode";

fn path_text(vm: &Vm, v: Value) -> Result<String> {
    Ok(vm.text(v)?.to_owned())
}

fn uri_path(text: &str) -> &str {
    text.strip_prefix("file://")
        .or_else(|| text.strip_prefix("file:"))
        .unwrap_or(text)
}

fn uri_text(vm: &Vm, value: Value) -> Result<String> {
    if let Some(uri) = vm.obj(value)?.get("#uri") {
        return vm.display(uri);
    }
    Ok(vm.text(value)?.to_owned())
}

fn path_value(vm: &mut Vm, text: &str) -> Result<Value> {
    let absolute = text.starts_with('/');
    let normalized = VirtualFs::normalize(text).unwrap_or_else(|| text.to_owned());
    let normalized = if absolute && !normalized.starts_with('/') {
        format!("/{normalized}")
    } else {
        normalized
    };
    vm.intern(PATH, &normalized)
}

fn normalize_path_text(text: &str) -> String {
    let absolute = text.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in text.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|last| *last != "..") {
                    parts.pop();
                } else if !absolute {
                    parts.push("..");
                }
            }
            other => parts.push(other),
        }
    }
    let joined = parts.join("/");
    if absolute {
        format!("/{joined}")
    } else {
        joined
    }
}

fn path_parent_text(text: &str) -> Option<String> {
    if text == "/" || text.is_empty() {
        return None;
    }
    match text.rsplit_once('/') {
        Some(("", _)) if text.starts_with('/') => Some("/".into()),
        Some((parent, _)) if !parent.is_empty() => Some(parent.into()),
        Some(_) => None,
        None => None,
    }
}

fn path_join(base: &str, tail: &str) -> String {
    if tail.is_empty() {
        return base.to_owned();
    }
    if tail.starts_with('/') {
        return tail.to_owned();
    }
    if base.is_empty() {
        tail.to_owned()
    } else if base == "/" {
        format!("/{tail}")
    } else {
        format!("{base}/{tail}")
    }
}

fn path_name(text: &str) -> &str {
    text.rsplit('/').next().unwrap_or(text)
}

fn path_components(text: &str) -> Vec<&str> {
    text.split('/').filter(|part| !part.is_empty()).collect()
}

fn join_paths(parts: &[Value], vm: &Vm) -> Result<String> {
    let mut texts = Vec::new();
    fn collect(vm: &Vm, value: Value, out: &mut Vec<String>) -> Result<()> {
        match value {
            Null => {}
            Ref(_) => {
                let class = vm.kind(value)?.to_owned();
                if class.starts_with('[')
                    || class == "java/util/List"
                    || class == "java/util/ArrayList"
                    || class == "java/util/Collection"
                {
                    for item in &vm.obj(value)?.elements {
                        collect(vm, *item, out)?;
                    }
                } else {
                    out.push(vm.text(value)?.to_owned());
                }
            }
            _ => {}
        }
        Ok(())
    }
    for part in parts {
        collect(vm, *part, &mut texts)?;
    }
    let mut out = String::new();
    for text in texts {
        if text.is_empty() {
            continue;
        }
        if out.is_empty() {
            out.push_str(&text);
        } else {
            out.push('/');
            out.push_str(text.trim_start_matches('/'));
        }
    }
    Ok(out)
}

fn option_names(vm: &Vm, values: &[Value]) -> Result<Vec<String>> {
    let mut out = Vec::new();
    fn collect(vm: &Vm, value: Value, out: &mut Vec<String>) -> Result<()> {
        match value {
            Null => {}
            Ref(_) => {
                let class = vm.kind(value)?.to_owned();
                if class == "java/lang/String" {
                    out.push(vm.text(value)?.to_owned());
                } else if class.starts_with('[')
                    || class == "java/util/Set"
                    || class == "java/util/List"
                    || class == "java/util/ArrayList"
                    || class == "java/util/HashSet"
                    || class == "java/util/LinkedHashSet"
                    || class == "java/util/Collection"
                {
                    for item in &vm.obj(value)?.elements {
                        collect(vm, *item, out)?;
                    }
                } else {
                    out.push(vm.text(value)?.to_owned());
                }
            }
            _ => {}
        }
        Ok(())
    }
    for value in values {
        collect(vm, *value, &mut out)?;
    }
    Ok(out)
}

fn has_option(names: &[String], option: &str) -> bool {
    names.iter().any(|name| name == option)
}

fn parse_open_options(names: &[String], default_read: bool) -> OpenOptions {
    let mut options = OpenOptions::default();
    options.read = has_option(names, "READ") || default_read;
    options.write = has_option(names, "WRITE");
    options.append = has_option(names, "APPEND");
    options.truncate = has_option(names, "TRUNCATE_EXISTING");
    options.create = has_option(names, "CREATE");
    options.create_new = has_option(names, "CREATE_NEW");
    options.delete_on_close = has_option(names, "DELETE_ON_CLOSE");
    options.sync = has_option(names, "SYNC");
    options.dsync = has_option(names, "DSYNC");
    options.sparse = has_option(names, "SPARSE");
    if options.append || options.write || options.create || options.create_new || options.truncate {
        options.write = true;
    }
    if options.create_new {
        options.create = true;
    }
    if options.write && !has_option(names, "READ") {
        options.read = false;
    }
    options
}

fn file_time(vm: &mut Vm, millis: i64) -> Result<Value> {
    let value = vm.alloc(FILE_TIME)?;
    vm.set(value, "#millis", J(millis))?;
    Ok(value)
}

fn instant(vm: &mut Vm, millis: i64) -> Result<Value> {
    let seconds = millis.div_euclid(1000);
    let nanos = millis.rem_euclid(1000) * 1_000_000;
    instant_parts(vm, seconds, nanos)
}

fn instant_parts(vm: &mut Vm, seconds: i64, nanos: i64) -> Result<Value> {
    let seconds = seconds.saturating_add(nanos.div_euclid(1_000_000_000));
    let nanos = nanos.rem_euclid(1_000_000_000);
    let value = vm.alloc(INSTANT)?;
    vm.set(value, "#seconds", J(seconds))?;
    vm.set(value, "#nanos", I(nanos as i32))?;
    Ok(value)
}

fn instant_seconds_nanos(vm: &Vm, value: Value) -> Result<(i64, i32)> {
    let seconds = vm.obj(value)?.get("#seconds").map_or(0, |v| v.long().unwrap_or(0));
    let nanos = vm.obj(value)?.get("#nanos").map_or(0, |v| v.int().unwrap_or(0));
    Ok((seconds, nanos))
}

fn instant_to_string(seconds: i64, nanos: i32) -> String {
    let millis = seconds.saturating_mul(1000).saturating_add(i64::from(nanos / 1_000_000));
    let fields = crate::standard::calendar_fields(millis, &crate::timezone::for_id("UTC"));
    let mut out = format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        fields.year, fields.month, fields.day, fields.hour, fields.minute, fields.second
    );
    if nanos != 0 {
        if nanos % 1_000_000 == 0 {
            out.push_str(&format!(".{:03}", nanos / 1_000_000));
        } else if nanos % 1000 == 0 {
            out.push_str(&format!(".{:06}", nanos / 1000));
        } else {
            out.push_str(&format!(".{:09}", nanos));
        }
    }
    out.push('Z');
    out
}

fn parse_instant(vm: &mut Vm, input: &str) -> Result<Value> {
    let text = input.trim();
    let (date_time, offset_seconds) = if let Some(rest) = text.strip_suffix('Z') {
        (rest, 0i64)
    } else if let Some(pos) = text.rfind(['+', '-']) {
        if pos < 10 {
            return Err(vm.exception("java/time/DateTimeException"));
        }
        let sign = if text.as_bytes()[pos] == b'+' { 1 } else { -1 };
        let offset = &text[pos + 1..];
        let (hours, minutes) = if let Some((h, m)) = offset.split_once(':') {
            (h.parse::<i64>().map_err(|_| vm.exception("java/time/DateTimeException"))?,
             m.parse::<i64>().map_err(|_| vm.exception("java/time/DateTimeException"))?)
        } else if offset.len() == 4 {
            (offset[..2].parse::<i64>().map_err(|_| vm.exception("java/time/DateTimeException"))?,
             offset[2..].parse::<i64>().map_err(|_| vm.exception("java/time/DateTimeException"))?)
        } else {
            return Err(vm.exception("java/time/DateTimeException"));
        };
        (&text[..pos], sign * (hours * 3600 + minutes * 60))
    } else {
        return Err(vm.exception("java/time/DateTimeException"));
    };
    let (date, time) = date_time.split_once('T').ok_or_else(|| vm.exception("java/time/DateTimeException"))?;
    let mut date_parts = date.split('-');
    let year: i64 = date_parts.next().and_then(|v| v.parse().ok()).ok_or_else(|| vm.exception("java/time/DateTimeException"))?;
    let month: i64 = date_parts.next().and_then(|v| v.parse().ok()).ok_or_else(|| vm.exception("java/time/DateTimeException"))?;
    let day: i64 = date_parts.next().and_then(|v| v.parse().ok()).ok_or_else(|| vm.exception("java/time/DateTimeException"))?;
    let (clock, fraction) = time.split_once('.').map_or((time, ""), |(c, f)| (c, f));
    let mut clock_parts = clock.split(':');
    let hour: i64 = clock_parts.next().and_then(|v| v.parse().ok()).ok_or_else(|| vm.exception("java/time/DateTimeException"))?;
    let minute: i64 = clock_parts.next().and_then(|v| v.parse().ok()).ok_or_else(|| vm.exception("java/time/DateTimeException"))?;
    let second: i64 = clock_parts.next().and_then(|v| v.parse().ok()).ok_or_else(|| vm.exception("java/time/DateTimeException"))?;
    let mut nanos = 0i64;
    if !fraction.is_empty() {
        let mut digits = fraction.chars().take(9).collect::<String>();
        while digits.len() < 9 {
            digits.push('0');
        }
        nanos = digits.parse().map_err(|_| vm.exception("java/time/DateTimeException"))?;
    }
    let days = crate::standard::days_from_civil(year, month, day);
    let seconds = days * 86_400 + hour * 3600 + minute * 60 + second - offset_seconds;
    instant_parts(vm, seconds, nanos)
}

fn time_millis(vm: &mut Vm, value: Value) -> Result<Option<i64>> {
    if value == Null {
        return Ok(None);
    }
    let class = vm.kind(value)?;
    if class == FILE_TIME {
        return Ok(Some(vm.obj(value)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0))));
    }
    if class == INSTANT {
        let seconds = vm.obj(value)?.get("#seconds").map_or(0, |v| v.long().unwrap_or(0));
        let nanos = vm.obj(value)?.get("#nanos").map_or(0, |v| v.int().unwrap_or(0)) as i64;
        return Ok(Some(seconds.saturating_mul(1000).saturating_add(nanos / 1_000_000)));
    }
    if class == "java/lang/Long" || class == "java/lang/Integer" {
        return Ok(Some(vm.obj(value)?.get("#value").map_or(0, |v| v.long().unwrap_or(0))));
    }
    Err(vm.exception("java/lang/IllegalArgumentException"))
}

fn system_time(millis: Option<i64>) -> Option<SystemTime> {
    let millis = millis?;
    if millis >= 0 {
        UNIX_EPOCH.checked_add(Duration::from_millis(millis as u64))
    } else {
        UNIX_EPOCH.checked_sub(Duration::from_millis(millis.unsigned_abs()))
    }
}

fn byte_buffer_new(vm: &mut Vm, bytes: Vec<u8>, position: usize, limit: usize, readonly: bool) -> Result<Value> {
    let capacity = bytes.len();
    vm.reserve(capacity)?;
    let order = vm.intern("java/nio/ByteOrder", "BIG_ENDIAN")?;
    let value = vm.alloc(BYTE_BUFFER)?;
    let obj = vm.obj_mut(value)?;
    obj.bytes = bytes;
    obj.fields.insert("#position".into(), I(position as i32));
    obj.fields.insert("#limit".into(), I(limit as i32));
    obj.fields.insert("#capacity".into(), I(capacity as i32));
    obj.fields.insert("#mark".into(), I(-1));
    obj.fields.insert("#readonly".into(), I(readonly as i32));
    obj.fields.insert("#order".into(), order);
    Ok(value)
}

fn byte_buffer_position(vm: &Vm, o: Value) -> Result<usize> {
    Ok(vm.obj(o)?.get("#position").map_or(0, |v| v.int().unwrap_or(0)).max(0) as usize)
}

fn byte_buffer_limit(vm: &Vm, o: Value) -> Result<usize> {
    Ok(vm.obj(o)?.get("#limit").map_or(0, |v| v.int().unwrap_or(0)).max(0) as usize)
}

fn byte_buffer_capacity(vm: &Vm, o: Value) -> Result<usize> {
    Ok(vm.obj(o)?.get("#capacity").map_or(0, |v| v.int().unwrap_or(0)).max(0) as usize)
}

fn byte_buffer_remaining(vm: &Vm, o: Value) -> Result<usize> {
    Ok(byte_buffer_limit(vm, o)?.saturating_sub(byte_buffer_position(vm, o)?))
}

fn byte_buffer_little(vm: &Vm, o: Value) -> Result<bool> {
    let order = vm.obj(o)?.get("#order").unwrap_or(Null);
    if order == Null {
        return Ok(false);
    }
    Ok(vm.text(order)? == "LITTLE_ENDIAN")
}

fn byte_buffer_read(vm: &mut Vm, o: Value, max: usize) -> Result<Vec<u8>> {
    let position = byte_buffer_position(vm, o)?;
    let limit = byte_buffer_limit(vm, o)?;
    let end = position.saturating_add(max).min(limit);
    let data = vm.obj(o)?.bytes.get(position..end).unwrap_or(&[]).to_vec();
    vm.obj_mut(o)?.fields.insert("#position".into(), I(end as i32));
    Ok(data)
}

fn byte_buffer_write(vm: &mut Vm, o: Value, data: &[u8]) -> Result<usize> {
    if vm.obj(o)?.get("#readonly").map_or(0, |v| v.int().unwrap_or(0)) != 0 {
        return Err(vm.exception("java/nio/ReadOnlyBufferException"));
    }
    let position = byte_buffer_position(vm, o)?;
    let limit = byte_buffer_limit(vm, o)?;
    if data.len() > limit.saturating_sub(position) {
        return Err(vm.exception("java/nio/BufferOverflowException"));
    }
    let count = data.len();
    let obj = vm.obj_mut(o)?;
    if count > 0 {
        obj.bytes[position..position + count].copy_from_slice(data);
        obj.fields.insert("#position".into(), I((position + count) as i32));
    }
    if count > 0 {
        byte_buffer_sync(vm, o)?;
    }
    Ok(count)
}

fn byte_buffer_absolute_read(vm: &mut Vm, o: Value, index: i32, width: usize) -> Result<Vec<u8>> {
    let index = usize::try_from(index).map_err(|_| vm.exception("java/lang/IndexOutOfBoundsException"))?;
    let limit = byte_buffer_limit(vm, o)?;
    if index.saturating_add(width) > limit {
        return Err(vm.exception("java/lang/IndexOutOfBoundsException"));
    }
    Ok(vm.obj(o)?.bytes.get(index..index + width).unwrap_or(&[]).to_vec())
}

fn byte_buffer_absolute_write(vm: &mut Vm, o: Value, index: i32, data: &[u8]) -> Result<()> {
    if vm.obj(o)?.get("#readonly").map_or(0, |v| v.int().unwrap_or(0)) != 0 {
        return Err(vm.exception("java/nio/ReadOnlyBufferException"));
    }
    let index = usize::try_from(index).map_err(|_| vm.exception("java/lang/IndexOutOfBoundsException"))?;
    let limit = byte_buffer_limit(vm, o)?;
    if index.saturating_add(data.len()) > limit {
        return Err(vm.exception("java/lang/IndexOutOfBoundsException"));
    }
    vm.obj_mut(o)?.bytes[index..index + data.len()].copy_from_slice(data);
    byte_buffer_sync(vm, o)?;
    Ok(())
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

fn read_primitive(vm: &mut Vm, o: Value, width: usize) -> Result<Vec<u8>> {
    if byte_buffer_remaining(vm, o)? < width {
        return Err(vm.exception("java/nio/BufferUnderflowException"));
    }
    byte_buffer_read(vm, o, width)
}

fn write_primitive(vm: &mut Vm, o: Value, data: &[u8]) -> Result<()> {
    if byte_buffer_write(vm, o, data)? != data.len() {
        return Err(vm.exception("java/nio/BufferOverflowException"));
    }
    Ok(())
}

fn channel_path(vm: &Vm, o: Value) -> Result<String> {
    let path = vm.obj(o)?.get("#path").ok_or("channel has no path")?;
    path_text(vm, path)
}

fn channel_position(vm: &Vm, o: Value) -> Result<u64> {
    Ok(vm.obj(o)?.get("#position").map_or(0, |v| v.long().unwrap_or(0)).max(0) as u64)
}

fn channel_set_position(vm: &mut Vm, o: Value, position: u64) -> Result<()> {
    vm.obj_mut(o)?.fields.insert("#position".into(), J(position as i64));
    Ok(())
}

fn channel_open(vm: &mut Vm, path: &str, options: &OpenOptions) -> Result<Value> {
    let exists = vm.fs.exists(path);
    if options.create_new && exists {
        return Err(vm.exception("java/nio/file/FileAlreadyExistsException"));
    }
    if !exists && !options.create && !options.create_new {
        return Err(vm.exception("java/nio/file/NoSuchFileException"));
    }
    if !exists {
        vm.fs.create_file(path).map_err(|e| fs_error(vm, e))?;
    }
    if options.truncate {
        vm.fs.truncate(path, 0).map_err(|e| fs_error(vm, e))?;
    }
    let channel = vm.alloc(FILE_CHANNEL)?;
    let path_value = vm.string(path)?;
    vm.set(channel, "#path", path_value)?;
    vm.set(channel, "#position", J(0))?;
    vm.set(channel, "#readable", I(options.read as i32))?;
    vm.set(channel, "#writable", I(options.write as i32))?;
    vm.set(channel, "#append", I(options.append as i32))?;
    vm.set(channel, "#deleteOnClose", I(options.delete_on_close as i32))?;
    vm.set(channel, "#sync", I(options.sync as i32))?;
    vm.set(channel, "#dsync", I(options.dsync as i32))?;
    vm.set(channel, "#sparse", I(options.sparse as i32))?;
    vm.set(channel, "#closed", I(0))?;
    Ok(channel)
}

fn channel_sync(vm: &mut Vm, o: Value) -> Result<()> {
    let path = channel_path(vm, o)?;
    if let Some(real) = vm
        .fs
        .root()
        .and_then(|root| VirtualFs::normalize(&path).map(|path| root.join(path)))
    {
        if let Ok(file) = std::fs::OpenOptions::new().write(true).open(real) {
            let _ = file.sync_all();
        }
    }
    Ok(())
}

fn channel_read(vm: &mut Vm, o: Value, buffer: Value, position: Option<u64>) -> Result<Value> {
    if vm.obj(o)?.get("#closed").map_or(0, |v| v.int().unwrap_or(0)) != 0 {
        return Err(vm.exception("java/nio/channels/ClosedChannelException"));
    }
    if vm.obj(o)?.get("#readable").map_or(0, |v| v.int().unwrap_or(0)) == 0 {
        return Err(vm.exception("java/nio/channels/NonReadableChannelException"));
    }
    let path = channel_path(vm, o)?;
    let remaining = byte_buffer_remaining(vm, buffer)?;
    if remaining == 0 {
        return Ok(I(0));
    }
    let start = position.unwrap_or(channel_position(vm, o)?);
    let data = vm.fs.read_range(&path, start, remaining).map_err(|_| vm.exception("java/io/IOException"))?;
    if data.is_empty() {
        return Ok(I(-1));
    }
    let count = byte_buffer_write(vm, buffer, &data)?;
    if position.is_none() {
        channel_set_position(vm, o, start + count as u64)?;
    }
    Ok(I(count as i32))
}

fn channel_buffer_range(
    vm: &mut Vm,
    buffers: Value,
    offset: i32,
    length: i32,
) -> Result<Vec<Value>> {
    let elements = vm.obj(buffers)?.elements.clone();
    let start = usize::try_from(offset).map_err(|_| vm.exception("java/lang/IndexOutOfBoundsException"))?;
    let len = usize::try_from(length).map_err(|_| vm.exception("java/lang/IndexOutOfBoundsException"))?;
    if start > elements.len() || len > elements.len() - start {
        return Err(vm.exception("java/lang/IndexOutOfBoundsException"));
    }
    Ok(elements[start..start + len].to_vec())
}

fn channel_read_gather(
    vm: &mut Vm,
    o: Value,
    buffers: Value,
    offset: i32,
    length: i32,
) -> Result<Value> {
    channel_check_open(vm, o)?;
    if vm.obj(o)?.get("#readable").map_or(0, |v| v.int().unwrap_or(0)) == 0 {
        return Err(vm.exception("java/nio/channels/NonReadableChannelException"));
    }
    let buffers = channel_buffer_range(vm, buffers, offset, length)?;
    let mut total = 0i64;
    let mut eof = false;
    for buffer in buffers {
        if byte_buffer_remaining(vm, buffer)? == 0 {
            continue;
        }
        let read = channel_read(vm, o, buffer, None)?;
        let read = read.int().unwrap_or(0);
        if read < 0 {
            eof = true;
            break;
        }
        total += i64::from(read);
        if read == 0 {
            break;
        }
    }
    if total == 0 && eof {
        Ok(J(-1))
    } else {
        Ok(J(total))
    }
}

fn channel_write_gather(
    vm: &mut Vm,
    o: Value,
    buffers: Value,
    offset: i32,
    length: i32,
) -> Result<Value> {
    channel_check_open(vm, o)?;
    if vm.obj(o)?.get("#writable").map_or(0, |v| v.int().unwrap_or(0)) == 0 {
        return Err(vm.exception("java/nio/channels/NonWritableChannelException"));
    }
    let buffers = channel_buffer_range(vm, buffers, offset, length)?;
    let mut total = 0i64;
    for buffer in buffers {
        if byte_buffer_remaining(vm, buffer)? == 0 {
            continue;
        }
        let written = channel_write(vm, o, buffer, None)?;
        let written = written.int().unwrap_or(0);
        total += i64::from(written);
        if written == 0 {
            break;
        }
    }
    Ok(J(total))
}

fn channel_write(vm: &mut Vm, o: Value, buffer: Value, position: Option<u64>) -> Result<Value> {
    if vm.obj(o)?.get("#closed").map_or(0, |v| v.int().unwrap_or(0)) != 0 {
        return Err(vm.exception("java/nio/channels/ClosedChannelException"));
    }
    if vm.obj(o)?.get("#writable").map_or(0, |v| v.int().unwrap_or(0)) == 0 {
        return Err(vm.exception("java/nio/channels/NonWritableChannelException"));
    }
    let path = channel_path(vm, o)?;
    let data = byte_buffer_read(vm, buffer, byte_buffer_remaining(vm, buffer)?)?;
    if data.is_empty() {
        return Ok(I(0));
    }
    let append = vm.obj(o)?.get("#append").map_or(0, |v| v.int().unwrap_or(0)) != 0;
    let start = position.unwrap_or(channel_position(vm, o)?);
    let count = vm
        .fs
        .write_range(&path, start, &data, append)
        .map_err(|_| vm.exception("java/io/IOException"))?;
    if position.is_none() {
        let next = if append {
            vm.fs.read(&path).map_err(|_| vm.exception("java/io/IOException"))?.map_or(0, |d| d.len() as u64)
        } else {
            start + count as u64
        };
        channel_set_position(vm, o, next)?;
    }
    if vm.obj(o)?.get("#sync").map_or(0, |v| v.int().unwrap_or(0)) != 0
        || vm.obj(o)?.get("#dsync").map_or(0, |v| v.int().unwrap_or(0)) != 0
    {
        channel_sync(vm, o)?;
    }
    Ok(I(count as i32))
}

fn watch_kind(vm: &mut Vm, name: &str) -> Result<Value> {
    vm.intern("java/nio/file/StandardWatchEventKinds", name)
}

fn watch_event(vm: &mut Vm, kind: &str, path: &str) -> Result<Value> {
    let event = vm.alloc(WATCH_EVENT)?;
    let kind = watch_kind(vm, kind)?;
    let context = path_value(vm, path)?;
    vm.set(event, "#kind", kind)?;
    vm.set(event, "#context", context)?;
    vm.set(event, "#count", I(1))?;
    Ok(event)
}

fn snapshot_strings(vm: &Vm, key: Value) -> Result<Vec<String>> {
    let Some(snapshot) = vm.obj(key)?.get("#snapshot") else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for item in &vm.obj(snapshot)?.elements {
        out.push(vm.text(*item)?.to_owned());
    }
    Ok(out)
}

fn snapshot_entry(name: &str, size: u64, modified: Option<SystemTime>, fingerprint: u64) -> String {
    format!("{name}\0{size}\0{}\0{fingerprint}", epoch_millis(modified))
}

fn parse_snapshot_entry(entry: &str) -> Option<(String, u64, i64, u64)> {
    let mut parts = entry.split('\0');
    let name = parts.next()?.to_owned();
    let size = parts.next()?.parse().ok()?;
    let modified = parts.next()?.parse().ok()?;
    let fingerprint = parts.next()?.parse().ok()?;
    Some((name, size, modified, fingerprint))
}

fn watch_scan(vm: &mut Vm, service: Value) -> Result<()> {
    if vm.obj(service)?.get("#closed").map_or(0, |v| v.int().unwrap_or(0)) != 0 {
        return Err(vm.exception("java/nio/file/ClosedWatchServiceException"));
    }
    let keys = vm.obj(service)?.get("#keys").map(|v| vm.obj(v).map(|o| o.elements.clone())).transpose()?.unwrap_or_default();
    for key in keys {
        if vm.obj(key)?.get("#valid").map_or(0, |v| v.int().unwrap_or(0)) == 0 {
            continue;
        }
        let path = vm.obj(key)?.get("#path").map(|v| path_text(vm, v)).transpose()?.unwrap_or_default();
        let old = snapshot_strings(vm, key)?;
        let old_map: std::collections::BTreeMap<String, (u64, i64, u64)> = old
            .iter()
            .filter_map(|entry| parse_snapshot_entry(entry))
            .map(|(name, size, modified, fingerprint)| (name, (size, modified, fingerprint)))
            .collect();
        let entries = vm.fs.watch_snapshot(&path).map_err(|_| vm.exception("java/io/IOException"))?;
        let kinds: Vec<String> = vm
            .obj(key)?
            .get("#kinds")
            .map(|v| vm.obj(v).map(|o| o.elements.clone()))
            .transpose()?
            .unwrap_or_default()
            .iter()
            .filter_map(|value| vm.text(*value).ok().map(str::to_owned))
            .collect();
        let allowed = |kind: &str| kinds.iter().any(|registered| registered == kind);
        let mut new_strings = Vec::new();
        let mut events = Vec::new();
        let mut new_map = std::collections::BTreeMap::new();
        for entry in entries {
            let modified = epoch_millis(entry.modified);
            new_map.insert(entry.name.clone(), (entry.size, modified, entry.fingerprint));
            new_strings.push(snapshot_entry(&entry.name, entry.size, entry.modified, entry.fingerprint));
            match old_map.get(&entry.name) {
                None if allowed("ENTRY_CREATE") => events.push(("ENTRY_CREATE", entry.name.clone())),
                Some((size, old_modified, old_fingerprint))
                    if (*size != entry.size
                        || *old_modified != modified
                        || *old_fingerprint != entry.fingerprint)
                        && allowed("ENTRY_MODIFY") =>
                {
                    events.push(("ENTRY_MODIFY", entry.name.clone()))
                }
                _ => {}
            }
        }
        for name in old_map.keys() {
            if !new_map.contains_key(name) && allowed("ENTRY_DELETE") {
                events.push(("ENTRY_DELETE", name.clone()));
            }
        }
        if events.len() > MAX_WATCH_EVENTS {
            events.truncate(MAX_WATCH_EVENTS);
            events.push(("OVERFLOW", String::new()));
        }
        let mut event_values = Vec::new();
        for (kind, name) in events {
            let context = if name.is_empty() {
                path.clone()
            } else {
                format!("{path}/{name}")
            };
            event_values.push(watch_event(vm, kind, &context)?);
        }
        if !event_values.is_empty() {
            let existing = vm.obj(key)?.get("#events").map(|v| vm.obj(v).map(|o| o.elements.clone())).transpose()?.unwrap_or_default();
            let mut all = existing;
            all.extend(event_values);
            if all.len() > MAX_WATCH_EVENTS {
                all.truncate(MAX_WATCH_EVENTS);
            }
            let list = vm.sequence("java/util/ArrayList", &all)?;
            vm.set(key, "#events", list)?;
        }
        let snapshot_values: Vec<Value> = new_strings
            .iter()
            .map(|entry| vm.string(entry))
            .collect::<Result<Vec<_>>>()?;
        let snapshot = vm.sequence("java/util/ArrayList", &snapshot_values)?;
        vm.set(key, "#snapshot", snapshot)?;
    }
    Ok(())
}

fn watch_ready_key(vm: &mut Vm, service: Value) -> Result<Value> {
    let keys = vm.obj(service)?.get("#keys").map(|v| vm.obj(v).map(|o| o.elements.clone())).transpose()?.unwrap_or_default();
    for key in keys {
        let events = vm.obj(key)?.get("#events").map(|v| vm.obj(v).map(|o| o.elements.len())).transpose()?.unwrap_or(0);
        if events > 0 {
            return Ok(key);
        }
    }
    Ok(Null)
}

fn watch_poll(vm: &mut Vm, service: Value, wait_ms: u64) -> Result<Value> {
    watch_scan(vm, service)?;
    let ready = watch_ready_key(vm, service)?;
    if ready != Null || wait_ms == 0 {
        return Ok(ready);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::time::Instant;
        let deadline = Instant::now() + Duration::from_millis(wait_ms.min(1000));
        loop {
            if Instant::now() >= deadline {
                return Ok(Null);
            }
            std::thread::sleep(Duration::from_millis(5));
            watch_scan(vm, service)?;
            let ready = watch_ready_key(vm, service)?;
            if ready != Null {
                return Ok(ready);
            }
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        Ok(Null)
    }
}

fn time_unit_millis(vm: &mut Vm, unit: Value, timeout: i64) -> Result<u64> {
    if timeout < 0 {
        return Err(vm.exception("java/lang/IllegalArgumentException"));
    }
    let name = vm.text(unit)?.to_owned();
    let millis = match name.as_str() {
        "NANOSECONDS" | "MICROSECONDS" => 0,
        "MILLISECONDS" => timeout as u64,
        "SECONDS" => (timeout as u64).saturating_mul(1000),
        "MINUTES" => (timeout as u64).saturating_mul(60_000),
        "HOURS" => (timeout as u64).saturating_mul(3_600_000),
        "DAYS" => (timeout as u64).saturating_mul(86_400_000),
        _ => timeout as u64,
    };
    Ok(millis)
}

fn watch_key_events(vm: &mut Vm, key: Value) -> Result<Vec<Value>> {
    let events = vm.obj(key)?.get("#events").map(|v| vm.obj(v).map(|o| o.elements.clone())).transpose()?.unwrap_or_default();
    let empty = vm.sequence("java/util/ArrayList", &[])?;
    vm.set(key, "#events", empty)?;
    Ok(events)
}


fn follow_from_options(vm: &Vm, values: &[Value]) -> Result<bool> {
    let names = option_names(vm, values)?;
    Ok(!has_option(&names, "NOFOLLOW_LINKS"))
}

fn metadata_or_error(vm: &mut Vm, path: &str, follow: bool) -> Result<FsMetadata> {
    vm.fs
        .metadata(path, follow)
        .map_err(|_| vm.exception("java/io/IOException"))?
        .ok_or_else(|| vm.exception("java/nio/file/NoSuchFileException"))
}

fn fs_error(vm: &mut Vm, error: String) -> Error {
    let class = match error.as_str() {
        "file exists" => "java/nio/file/FileAlreadyExistsException",
        "no such file" => "java/nio/file/NoSuchFileException",
        "not a directory" => "java/nio/file/NotDirectoryException",
        "directory not empty" => "java/nio/file/DirectoryNotEmptyException",
        "not a symbolic link" => "java/nio/file/NotLinkException",
        "is a directory" | "file too large" | "file limit" | "no such attribute" | "attribute too large" | "attribute limit" | "invalid attribute name" => "java/nio/file/FileSystemException",
        _ => "java/io/IOException",
    };
    vm.exception(class)
}

fn channel_check_open(vm: &mut Vm, o: Value) -> Result<()> {
    if vm.obj(o)?.get("#closed").map_or(0, |v| v.int().unwrap_or(0)) != 0 {
        return Err(vm.exception("java/nio/channels/ClosedChannelException"));
    }
    Ok(())
}

fn channel_transfer_to(
    h: &mut dyn Bindings,
    vm: &mut Vm,
    o: Value,
    position: u64,
    count: u64,
    target: Value,
) -> Result<Value> {
    channel_check_open(vm, o)?;
    if vm.obj(o)?.get("#readable").map_or(0, |v| v.int().unwrap_or(0)) == 0 {
        return Err(vm.exception("java/nio/channels/NonReadableChannelException"));
    }
    if target == o {
        return Err(vm.exception("java/lang/IllegalArgumentException"));
    }
    let target_kind = vm.kind(target)?.to_owned();
    let guest_target = target_kind != FILE_CHANNEL;
    if guest_target {
        if !vm.is_assignable(h, &target_kind, "java/nio/channels/WritableByteChannel")
            || !vm.classes.contains(&target_kind)
        {
            return Err(vm.exception("java/lang/UnsupportedOperationException"));
        }
    } else {
        channel_check_open(vm, target)?;
    }
    let path = channel_path(vm, o)?;
    let limit = usize::try_from(count.min(MAX_FILE as u64)).map_err(|_| vm.exception("java/lang/IllegalArgumentException"))?;
    let data = vm.fs.read_range(&path, position, limit).map_err(|_| vm.exception("java/io/IOException"))?;
    if data.is_empty() {
        return Ok(J(0));
    }
    let len = data.len();
    let buffer = byte_buffer_new(vm, data, 0, len, false)?;
    if guest_target {
        let written = vm.call(
            h,
            target,
            &Method::new(&target_kind, "write", "(Ljava/nio/ByteBuffer;)I"),
            &[buffer],
        )?;
        return Ok(J(written.int().unwrap_or(0) as i64));
    }
    let written = channel_write(vm, target, buffer, None)?;
    Ok(J(written.int().unwrap_or(0) as i64))
}

fn channel_transfer_from(
    h: &mut dyn Bindings,
    vm: &mut Vm,
    o: Value,
    source: Value,
    position: u64,
    count: u64,
) -> Result<Value> {
    channel_check_open(vm, o)?;
    if vm.obj(o)?.get("#writable").map_or(0, |v| v.int().unwrap_or(0)) == 0 {
        return Err(vm.exception("java/nio/channels/NonWritableChannelException"));
    }
    if source == o {
        return Err(vm.exception("java/lang/IllegalArgumentException"));
    }
    let source_kind = vm.kind(source)?.to_owned();
    let guest_source = source_kind != FILE_CHANNEL;
    if guest_source {
        if !vm.is_assignable(h, &source_kind, "java/nio/channels/ReadableByteChannel")
            || !vm.classes.contains(&source_kind)
        {
            return Err(vm.exception("java/lang/UnsupportedOperationException"));
        }
    } else {
        channel_check_open(vm, source)?;
        if vm.obj(source)?.get("#readable").map_or(0, |v| v.int().unwrap_or(0)) == 0 {
            return Err(vm.exception("java/nio/channels/NonReadableChannelException"));
        }
    }
    let limit = usize::try_from(count.min(MAX_FILE as u64)).map_err(|_| vm.exception("java/lang/IllegalArgumentException"))?;
    if limit == 0 {
        return Ok(J(0));
    }
    let buffer = byte_buffer_new(vm, vec![0; limit], 0, limit, false)?;
    let read = if guest_source {
        vm.call(
            h,
            source,
            &Method::new(&source_kind, "read", "(Ljava/nio/ByteBuffer;)I"),
            &[buffer],
        )?
    } else {
        channel_read(vm, source, buffer, None)?
    };
    let read = read.int().unwrap_or(0);
    if read <= 0 {
        return Ok(J(0));
    }
    call_byte_buffer_flip(vm, buffer)?;
    let written = channel_write(vm, o, buffer, Some(position))?;
    Ok(J(written.int().unwrap_or(0) as i64))
}

fn call_byte_buffer_flip(vm: &mut Vm, buffer: Value) -> Result<()> {
    let position = byte_buffer_position(vm, buffer)?;
    let obj = vm.obj_mut(buffer)?;
    obj.fields.insert("#limit".into(), I(position as i32));
    obj.fields.insert("#position".into(), I(0));
    obj.fields.insert("#mark".into(), I(-1));
    Ok(())
}

fn channel_map(vm: &mut Vm, o: Value, mode: Value, position: u64, size: u64) -> Result<Value> {
    channel_check_open(vm, o)?;
    let mode_name = vm.text(mode)?.to_owned();
    if !matches!(mode_name.as_str(), "READ_ONLY" | "READ_WRITE" | "PRIVATE") {
        return Err(vm.exception("java/lang/IllegalArgumentException"));
    }
    if vm.obj(o)?.get("#readable").map_or(0, |v| v.int().unwrap_or(0)) == 0 {
        return Err(vm.exception("java/nio/channels/NonReadableChannelException"));
    }
    if mode_name == "READ_WRITE" && vm.obj(o)?.get("#writable").map_or(0, |v| v.int().unwrap_or(0)) == 0 {
        return Err(vm.exception("java/nio/channels/NonWritableChannelException"));
    }
    let end = position
        .checked_add(size)
        .ok_or_else(|| vm.exception("java/lang/IllegalArgumentException"))?;
    if end > MAX_FILE as u64 {
        return Err(vm.exception("java/io/IOException"));
    }
    let path = channel_path(vm, o)?;
    let mut data = vm.fs.read(&path).map_err(|_| vm.exception("java/io/IOException"))?.unwrap_or_default();
    let start = position as usize;
    let length = size as usize;
    if data.len() < end as usize {
        if mode_name == "READ_WRITE" {
            data.resize(end as usize, 0);
            vm.fs.write(&path, &data).map_err(|_| vm.exception("java/io/IOException"))?;
        } else {
            data.resize(end as usize, 0);
        }
    }
    let mapped = data.get(start..start + length).unwrap_or(&[]).to_vec();
    let readonly = mode_name == "READ_ONLY";
    let buffer = byte_buffer_new(vm, mapped, 0, length, readonly)?;
    vm.obj_mut(buffer)?.class = MAPPED_BUFFER.to_owned();
    let path_value = vm.string(&path)?;
    vm.set(buffer, "#mapped_path", path_value)?;
    vm.set(buffer, "#mapped_offset", J(position as i64))?;
    vm.set(buffer, "#mapped_write", I((mode_name == "READ_WRITE") as i32))?;
    Ok(buffer)
}

fn byte_buffer_sync(vm: &mut Vm, o: Value) -> Result<()> {
    let Some(path) = vm.obj(o)?.get("#mapped_path") else {
        return Ok(());
    };
    if vm.obj(o)?.get("#mapped_write").map_or(0, |v| v.int().unwrap_or(0)) == 0 {
        return Ok(());
    }
    let path = path_text(vm, path)?;
    let offset = vm.obj(o)?.get("#mapped_offset").map_or(0, |v| v.long().unwrap_or(0)).max(0) as u64;
    let data = vm.obj(o)?.bytes.clone();
    vm.fs.write_range(&path, offset, &data, false).map_err(|_| vm.exception("java/io/IOException"))?;
    Ok(())
}

fn channel_lock(vm: &mut Vm, o: Value, position: i64, size: i64, shared: bool, try_lock: bool) -> Result<Value> {
    channel_check_open(vm, o)?;
    if position < 0 || size < 0 {
        return Err(vm.exception("java/lang/IllegalArgumentException"));
    }
    if !shared && vm.obj(o)?.get("#writable").map_or(0, |v| v.int().unwrap_or(0)) == 0 {
        return Err(vm.exception("java/nio/channels/NonWritableChannelException"));
    }
    if shared && vm.obj(o)?.get("#readable").map_or(0, |v| v.int().unwrap_or(0)) == 0 {
        return Err(vm.exception("java/nio/channels/NonReadableChannelException"));
    }
    if let Some(existing) = vm.obj(o)?.get("#lock")
        && existing != Null
        && vm.obj(existing)?.get("#valid").map_or(0, |v| v.int().unwrap_or(0)) != 0
    {
        if try_lock {
            return Ok(Null);
        }
        return Err(vm.exception("java/nio/channels/OverlappingFileLockException"));
    }
    let lock = vm.alloc(FILE_LOCK)?;
    vm.set(lock, "#channel", o)?;
    vm.set(lock, "#position", J(position))?;
    vm.set(lock, "#size", J(size))?;
    vm.set(lock, "#shared", I(shared as i32))?;
    vm.set(lock, "#valid", I(1))?;
    vm.set(o, "#lock", lock)?;
    Ok(lock)
}

fn release_lock(vm: &mut Vm, o: Value) -> Result<()> {
    vm.set(o, "#valid", I(0))?;
    if let Some(channel) = vm.obj(o)?.get("#channel")
        && channel != Null
        && vm.obj(channel)?.get("#lock") == Some(o)
    {
        vm.set(channel, "#lock", Null)?;
    }
    Ok(())
}

fn output_stream_write(vm: &mut Vm, o: Value, data: &[u8]) -> Result<()> {
    if vm.obj(o)?.get("#closed").map_or(0, |v| v.int().unwrap_or(0)) != 0 {
        return Err(vm.exception("java/io/IOException"));
    }
    let path = vm.obj(o)?.get("#path").ok_or("stream has no path")?;
    let path = path_text(vm, path)?;
    let append = vm.obj(o)?.get("#append").map_or(0, |v| v.int().unwrap_or(0)) != 0;
    let position = vm.obj(o)?.get("#position").map_or(0, |v| v.long().unwrap_or(0)).max(0) as u64;
    vm.fs.write_range(&path, position, data, append).map_err(|_| vm.exception("java/io/IOException"))?;
    let next = if append {
        vm.fs.read(&path).map_err(|_| vm.exception("java/io/IOException"))?.map_or(0, |d| d.len() as u64)
    } else {
        position + data.len() as u64
    };
    vm.set(o, "#position", J(next as i64))?;
    Ok(())
}

fn input_stream_read(vm: &mut Vm, o: Value, max: usize) -> Result<Vec<u8>> {
    if vm.obj(o)?.get("#closed").map_or(0, |v| v.int().unwrap_or(0)) != 0 {
        return Err(vm.exception("java/io/IOException"));
    }
    if let Some(inner) = vm.obj(o)?.get("#in") {
        return input_stream_read(vm, inner, max);
    }
    let kind = vm.kind(o)?.to_owned();
    if kind == "java/io/ByteArrayInputStream" || vm.obj(o)?.get("#content").is_some() {
        let data = if let Some(content) = vm.obj(o)?.get("#content") {
            vm.text(content)?.as_bytes().to_vec()
        } else {
            vm.obj(o)?.bytes.clone()
        };
        let pos = vm.obj(o)?.get("#pos").map_or(0, |v| v.int().unwrap_or(0)).max(0) as usize;
        let end = pos.saturating_add(max).min(data.len());
        let slice = data.get(pos..end).unwrap_or(&[]).to_vec();
        vm.set(o, "#pos", I(end as i32))?;
        return Ok(slice);
    }
    let path = vm.obj(o)?.get("#path").ok_or("stream has no path")?;
    let path = path_text(vm, path)?;
    let position = vm.obj(o)?.get("#position").map_or(0, |v| v.long().unwrap_or(0)).max(0) as u64;
    let data = vm.fs.read_range(&path, position, max).map_err(|_| vm.exception("java/io/IOException"))?;
    if !data.is_empty() {
        vm.set(o, "#position", J((position + data.len() as u64) as i64))?;
    }
    Ok(data)
}

fn permissions_set(vm: &mut Vm, mode: u16) -> Result<Value> {
    let mut values = Vec::new();
    for (bit, name) in [
        (0o400, "OWNER_READ"),
        (0o200, "OWNER_WRITE"),
        (0o100, "OWNER_EXECUTE"),
        (0o040, "GROUP_READ"),
        (0o020, "GROUP_WRITE"),
        (0o010, "GROUP_EXECUTE"),
        (0o004, "OTHERS_READ"),
        (0o002, "OTHERS_WRITE"),
        (0o001, "OTHERS_EXECUTE"),
    ] {
        if mode & bit != 0 {
            values.push(vm.intern("java/nio/file/attribute/PosixFilePermission", name)?);
        }
    }
    vm.sequence("java/util/HashSet", &values)
}

fn permissions_mode(vm: &mut Vm, value: Value) -> Result<u16> {
    let mut mode = 0u16;
    let items = vm.obj(value)?.elements.clone();
    for item in items {
        let name = vm.text(item)?.to_owned();
        mode |= match name.as_str() {
            "OWNER_READ" => 0o400,
            "OWNER_WRITE" => 0o200,
            "OWNER_EXECUTE" => 0o100,
            "GROUP_READ" => 0o040,
            "GROUP_WRITE" => 0o020,
            "GROUP_EXECUTE" => 0o010,
            "OTHERS_READ" => 0o004,
            "OTHERS_WRITE" => 0o002,
            "OTHERS_EXECUTE" => 0o001,
            _ => return Err(vm.exception("java/lang/IllegalArgumentException")),
        };
    }
    Ok(mode)
}

fn permissions_string(mode: u16) -> String {
    let mut out = String::new();
    for (read, write, execute) in [
        (0o400, 0o200, 0o100),
        (0o040, 0o020, 0o010),
        (0o004, 0o002, 0o001),
    ] {
        out.push(if mode & read != 0 { 'r' } else { '-' });
        out.push(if mode & write != 0 { 'w' } else { '-' });
        out.push(if mode & execute != 0 { 'x' } else { '-' });
    }
    out
}

fn permissions_from_string(text: &str) -> Result<u16> {
    let bytes = text.as_bytes();
    if bytes.len() != 9 {
        return Err("invalid POSIX permissions".into());
    }
    let mut mode = 0u16;
    for (index, byte) in bytes.iter().enumerate() {
        let bit = match index {
            0 => 0o400,
            1 => 0o200,
            2 => 0o100,
            3 => 0o040,
            4 => 0o020,
            5 => 0o010,
            6 => 0o004,
            7 => 0o002,
            8 => 0o001,
            _ => 0,
        };
        match (*byte, index % 3) {
            (b'r', 0) | (b'w', 1) | (b'x', 2) => mode |= bit,
            (b'-', _) => {}
            _ => return Err("invalid POSIX permissions".into()),
        }
    }
    Ok(mode)
}

fn value_bool(vm: &Vm, value: Value) -> Result<bool> {
    match value {
        I(v) => Ok(v != 0),
        Ref(_) => {
            let obj = vm.obj(value)?;
            if let Some(inner) = obj.get("#value") {
                return Ok(inner.int()? != 0);
            }
            Ok(obj.text == "true")
        }
        _ => Err("expected boolean".into()),
    }
}

fn principal_name(vm: &Vm, value: Value) -> Result<String> {
    if matches!(
        vm.kind(value).ok(),
        Some("java/nio/file/attribute/UserPrincipal" | "java/nio/file/attribute/GroupPrincipal")
    ) {
        if let Some(name) = vm.obj(value)?.get("#name") {
            return Ok(vm.text(name)?.to_owned());
        }
    }
    Ok(vm.text(value)?.to_owned())
}

fn principal(vm: &mut Vm, class: &str, name: &str) -> Result<Value> {
    let value = vm.alloc(class)?;
    let text = vm.string(name)?;
    vm.set(value, "#name", text)?;
    Ok(value)
}

fn attribute_value(vm: &mut Vm, meta: &FsMetadata, name: &str) -> Result<Value> {
    let (view, attr) = name.split_once(':').unwrap_or(("basic", name));
    match (view, attr) {
        ("basic" | "posix" | "dos", "size") => {
            super::standard::box_primitive(vm, "java/lang/Long", J(meta.size as i64))
        }
        ("basic" | "posix" | "dos", "isRegularFile") => super::standard::box_primitive(vm, "java/lang/Boolean", I(meta.is_file as i32)),
        ("basic" | "posix" | "dos", "isDirectory") => super::standard::box_primitive(vm, "java/lang/Boolean", I(meta.is_dir as i32)),
        ("basic" | "posix" | "dos", "isSymbolicLink") => super::standard::box_primitive(vm, "java/lang/Boolean", I(meta.is_symlink as i32)),
        ("basic" | "posix" | "dos", "isOther") => super::standard::box_primitive(vm, "java/lang/Boolean", I((!meta.is_file && !meta.is_dir && !meta.is_symlink) as i32)),
        ("basic" | "posix" | "dos", "fileKey") => vm.string(&meta.file_key),
        ("basic" | "posix" | "dos", "lastModifiedTime") => file_time(vm, epoch_millis(meta.modified)),
        ("basic" | "posix" | "dos", "lastAccessTime") => file_time(vm, epoch_millis(meta.accessed)),
        ("basic" | "posix" | "dos", "creationTime") => file_time(vm, epoch_millis(meta.created)),
        ("posix", "permissions") => permissions_set(vm, meta.permissions),
        ("posix" | "owner", "owner") => principal(vm, "java/nio/file/attribute/UserPrincipal", &meta.owner),
        ("posix", "group") => principal(vm, "java/nio/file/attribute/GroupPrincipal", &meta.group),
        ("dos", "readonly") => super::standard::box_primitive(vm, "java/lang/Boolean", I(meta.readonly as i32)),
        ("dos", "hidden") => super::standard::box_primitive(vm, "java/lang/Boolean", I(meta.hidden as i32)),
        ("dos", "archive") => super::standard::box_primitive(vm, "java/lang/Boolean", I(meta.archive as i32)),
        ("dos", "system") => super::standard::box_primitive(vm, "java/lang/Boolean", I(meta.system as i32)),
        _ => Err(vm.exception("java/lang/IllegalArgumentException")),
    }
}

fn attribute_names(view: &str) -> Vec<&'static str> {
    if view == "owner" {
        return vec!["owner"];
    }
    let mut names = vec![
        "size",
        "isRegularFile",
        "isDirectory",
        "isSymbolicLink",
        "isOther",
        "fileKey",
        "lastModifiedTime",
        "lastAccessTime",
        "creationTime",
    ];
    match view {
        "posix" => names.extend(["permissions", "owner", "group"]),
        "dos" => names.extend(["readonly", "hidden", "archive", "system"]),
        _ => {}
    }
    names
}

fn attributes_map(vm: &mut Vm, meta: &FsMetadata, spec: &str) -> Result<Value> {
    let (view, names) = spec.split_once(':').unwrap_or(("basic", spec));
    let views: Vec<&str> = if view == "*" {
        vec!["basic"]
    } else {
        vec![view]
    };
    let mut pairs = Vec::new();
    for view in views {
        let selected: Vec<&str> = if names.is_empty() || names == "*" {
            attribute_names(view)
        } else {
            names
                .split(',')
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .collect()
        };
        for attr in selected {
            let value = attribute_value(vm, meta, &format!("{view}:{attr}"))?;
            pairs.push(vm.string(attr)?);
            pairs.push(value);
        }
    }
    vm.sequence("java/util/HashMap", &pairs)
}

fn basic_attributes(vm: &mut Vm, meta: &FsMetadata, class: &str) -> Result<Value> {
    let value = vm.alloc(class)?;
    vm.set(value, "#isRegularFile", I(meta.is_file as i32))?;
    vm.set(value, "#isDirectory", I(meta.is_dir as i32))?;
    vm.set(value, "#isSymbolicLink", I(meta.is_symlink as i32))?;
    vm.set(value, "#isOther", I((!meta.is_file && !meta.is_dir && !meta.is_symlink) as i32))?;
    vm.set(value, "#size", J(meta.size as i64))?;
    let key = vm.string(&meta.file_key)?;
    vm.set(value, "#fileKey", key)?;
    let modified = file_time(vm, epoch_millis(meta.modified))?;
    vm.set(value, "#lastModifiedTime", modified)?;
    let accessed = file_time(vm, epoch_millis(meta.accessed))?;
    vm.set(value, "#lastAccessTime", accessed)?;
    let created = file_time(vm, epoch_millis(meta.created))?;
    vm.set(value, "#creationTime", created)?;
    let permissions = permissions_set(vm, meta.permissions)?;
    vm.set(value, "#permissions", permissions)?;
    let owner = principal(vm, "java/nio/file/attribute/UserPrincipal", &meta.owner)?;
    vm.set(value, "#owner", owner)?;
    let group = principal(vm, "java/nio/file/attribute/GroupPrincipal", &meta.group)?;
    vm.set(value, "#group", group)?;
    vm.set(value, "#readonly", I(meta.readonly as i32))?;
    vm.set(value, "#hidden", I(meta.hidden as i32))?;
    vm.set(value, "#archive", I(meta.archive as i32))?;
    vm.set(value, "#system", I(meta.system as i32))?;
    Ok(value)
}

fn file_store_value(vm: &mut Vm, path: &str) -> Result<Value> {
    let (name, kind, readonly, total, usable, unallocated) = vm
        .fs
        .file_store(path)
        .map_err(|_| vm.exception("java/io/IOException"))?;
    let store = vm.alloc("java/nio/file/FileStore")?;
    let name_value = vm.string(&name)?;
    let kind_value = vm.string(&kind)?;
    let path_value = vm.string(path)?;
    vm.set(store, "#name", name_value)?;
    vm.set(store, "#type", kind_value)?;
    vm.set(store, "#path", path_value)?;
    vm.set(store, "#readonly", I(readonly as i32))?;
    vm.set(store, "#total", J(total as i64))?;
    vm.set(store, "#usable", J(usable as i64))?;
    vm.set(store, "#unallocated", J(unallocated as i64))?;
    Ok(store)
}

fn attribute_view(vm: &mut Vm, path: &str, class: &str, follow: bool) -> Result<Value> {
    let view_class = if class.contains("Posix") {
        "java/nio/file/attribute/PosixFileAttributeView"
    } else if class.contains("Dos") {
        "java/nio/file/attribute/DosFileAttributeView"
    } else if class.contains("Owner") {
        "java/nio/file/attribute/FileOwnerAttributeView"
    } else if class.contains("UserDefined") {
        "java/nio/file/attribute/UserDefinedFileAttributeView"
    } else if class.contains("Basic") {
        "java/nio/file/attribute/BasicFileAttributeView"
    } else {
        return Ok(Null);
    };
    let view = vm.alloc(view_class)?;
    let path_value = vm.string(path)?;
    vm.set(view, "#path", path_value)?;
    vm.set(view, "#follow", I(follow as i32))?;
    Ok(view)
}

fn set_attribute_value(
    vm: &mut Vm,
    path: &str,
    name: &str,
    value: Value,
    follow: bool,
) -> Result<()> {
    let (view, attr) = name.split_once(':').unwrap_or(("basic", name));
    match (view, attr) {
        ("posix", "permissions") => {
            let mode = permissions_mode(vm, value)?;
            vm.fs.set_permissions(path, mode).map_err(|e| fs_error(vm, e))
        }
        ("posix" | "owner", "owner") => {
            let owner = principal_name(vm, value)?;
            vm.fs
                .set_owner(path, &owner, None)
                .map_err(|e| fs_error(vm, e))
        }
        ("posix", "group") => {
            let group = principal_name(vm, value)?;
            let meta = metadata_or_error(vm, path, follow)?;
            vm.fs
                .set_owner(path, &meta.owner, Some(&group))
                .map_err(|e| fs_error(vm, e))
        }
        ("basic" | "posix" | "dos", "lastModifiedTime") => {
            let millis = time_millis(vm, value)?;
            vm.fs
                .set_times(path, system_time(millis), None, None)
                .map_err(|e| fs_error(vm, e))
        }
        ("basic" | "posix" | "dos", "lastAccessTime") => {
            let millis = time_millis(vm, value)?;
            vm.fs
                .set_times(path, None, system_time(millis), None)
                .map_err(|e| fs_error(vm, e))
        }
        ("basic" | "posix" | "dos", "creationTime") => {
            let millis = time_millis(vm, value)?;
            vm.fs
                .set_times(path, None, None, system_time(millis))
                .map_err(|e| fs_error(vm, e))
        }
        ("dos", "readonly" | "hidden" | "archive" | "system") => {
            let mut meta = metadata_or_error(vm, path, follow)?;
            let flag = value_bool(vm, value)?;
            match attr {
                "readonly" => {
                    meta.readonly = flag;
                    if flag {
                        meta.permissions &= !0o222;
                    } else {
                        meta.permissions |= 0o200;
                    }
                }
                "hidden" => meta.hidden = flag,
                "archive" => meta.archive = flag,
                "system" => meta.system = flag,
                _ => {}
            }
            vm.fs.set_metadata(path, &meta).map_err(|e| fs_error(vm, e))
        }
        _ => Err(vm.exception("java/lang/UnsupportedOperationException")),
    }
}

fn apply_file_attributes(vm: &mut Vm, path: &str, attrs: &[Value]) -> Result<()> {
    fn apply(vm: &mut Vm, path: &str, value: Value) -> Result<()> {
        let Ok(class) = vm.kind(value) else {
            return Ok(());
        };
        if class.starts_with('[') {
            let items = vm.obj(value)?.elements.clone();
            for item in items {
                apply(vm, path, item)?;
            }
            return Ok(());
        }
        if class == "java/nio/file/attribute/FileAttribute" {
            let name = vm.obj(value)?.get("#name").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let attr_value = vm.obj(value)?.get("#value").unwrap_or(Null);
            if !name.is_empty() && attr_value != Null {
                set_attribute_value(vm, path, &name, attr_value, true)?;
            }
        }
        Ok(())
    }
    for attr in attrs {
        apply(vm, path, *attr)?;
    }
    Ok(())
}

fn walk_paths(vm: &Vm, root: &str, max_depth: usize) -> Result<Vec<String>> {
    let mut out = Vec::new();
    fn visit(vm: &Vm, path: &str, depth: usize, max_depth: usize, out: &mut Vec<String>) -> Result<()> {
        if out.len() >= 4096 {
            return Ok(());
        }
        out.push(path.to_owned());
        if depth >= max_depth || !vm.fs.is_dir(path) {
            return Ok(());
        }
        for entry in vm.fs.list(path).map_err(|_| "directory list failed")? {
            visit(vm, &entry, depth + 1, max_depth, out)?;
        }
        Ok(())
    }
    visit(vm, root, 0, max_depth, &mut out)?;
    Ok(out)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WalkResult {
    Continue,
    Terminate,
    SkipSubtree,
    SkipSiblings,
}

fn walk_result(vm: &Vm, value: Value) -> WalkResult {
    match vm.text(value).ok() {
        Some("TERMINATE") => WalkResult::Terminate,
        Some("SKIP_SUBTREE") => WalkResult::SkipSubtree,
        Some("SKIP_SIBLINGS") => WalkResult::SkipSiblings,
        _ => WalkResult::Continue,
    }
}

fn walk_visit_failed(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    visitor: Value,
    path: &str,
    message: &str,
) -> Result<WalkResult> {
    let path_value = path_value(vm, path)?;
    let exc = vm.alloc("java/io/IOException")?;
    let message = vm.string(message)?;
    vm.set(exc, "#message", message)?;
    let result = vm.call(
        h,
        visitor,
        &Method::new(
            "java/nio/file/FileVisitor",
            "visitFileFailed",
            "(Ljava/nio/file/Path;Ljava/io/IOException;)Ljava/nio/file/FileVisitResult;",
        ),
        &[path_value, exc],
    )?;
    Ok(walk_result(vm, result))
}

fn walk_file_tree(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    visitor: Value,
    root: &str,
    max_depth: usize,
    follow: bool,
) -> Result<()> {
    fn visit(
        vm: &mut Vm,
        h: &mut dyn Bindings,
        visitor: Value,
        path: &str,
        depth: usize,
        max_depth: usize,
        follow: bool,
    ) -> Result<WalkResult> {
        let meta = match vm.fs.metadata(path, follow) {
            Ok(Some(meta)) => meta,
            Ok(None) => return walk_visit_failed(vm, h, visitor, path, "no such file"),
            Err(error) => return walk_visit_failed(vm, h, visitor, path, &error),
        };
        let attrs = basic_attributes(vm, &meta, "java/nio/file/attribute/BasicFileAttributes")?;
        let path_value = path_value(vm, path)?;
        if meta.is_dir {
            let result = vm.call(
                h,
                visitor,
                &Method::new(
                    "java/nio/file/FileVisitor",
                    "preVisitDirectory",
                    "(Ljava/nio/file/Path;Ljava/nio/file/attribute/BasicFileAttributes;)Ljava/nio/file/FileVisitResult;",
                ),
                &[path_value, attrs],
            )?;
            match walk_result(vm, result) {
                WalkResult::Terminate => return Ok(WalkResult::Terminate),
                WalkResult::SkipSubtree => return Ok(WalkResult::Continue),
                WalkResult::SkipSiblings => return Ok(WalkResult::SkipSiblings),
                WalkResult::Continue => {}
            }
            if depth < max_depth {
                let entries = vm.fs.list(path).map_err(|e| fs_error(vm, e))?;
                for entry in entries {
                    match visit(vm, h, visitor, &entry, depth + 1, max_depth, follow)? {
                        WalkResult::Terminate => return Ok(WalkResult::Terminate),
                        WalkResult::SkipSiblings => break,
                        _ => {}
                    }
                }
            }
            let result = vm.call(
                h,
                visitor,
                &Method::new(
                    "java/nio/file/FileVisitor",
                    "postVisitDirectory",
                    "(Ljava/nio/file/Path;Ljava/io/IOException;)Ljava/nio/file/FileVisitResult;",
                ),
                &[path_value, Null],
            )?;
            match walk_result(vm, result) {
                WalkResult::Terminate => Ok(WalkResult::Terminate),
                WalkResult::SkipSiblings => Ok(WalkResult::SkipSiblings),
                _ => Ok(WalkResult::Continue),
            }
        } else {
            let result = vm.call(
                h,
                visitor,
                &Method::new(
                    "java/nio/file/FileVisitor",
                    "visitFile",
                    "(Ljava/nio/file/Path;Ljava/nio/file/attribute/BasicFileAttributes;)Ljava/nio/file/FileVisitResult;",
                ),
                &[path_value, attrs],
            )?;
            Ok(walk_result(vm, result))
        }
    }
    visit(vm, h, visitor, root, 0, max_depth, follow)?;
    Ok(())
}

fn file_value(vm: &mut Vm, path: &str) -> Result<Value> {
    let value = vm.alloc("java/io/File")?;
    let path_value = vm.string(path)?;
    vm.set(value, "#path", path_value)?;
    Ok(value)
}

fn input_stream_value(vm: &mut Vm, path: &str) -> Result<Value> {
    let value = vm.alloc("java/io/InputStream")?;
    let path_value = vm.string(path)?;
    vm.set(value, "#path", path_value)?;
    vm.set(value, "#position", J(0))?;
    vm.set(value, "#closed", I(0))?;
    Ok(value)
}

fn output_stream_value(vm: &mut Vm, path: &str, append: bool) -> Result<Value> {
    let value = vm.alloc("java/io/OutputStream")?;
    let path_value = vm.string(path)?;
    vm.set(value, "#path", path_value)?;
    vm.set(value, "#append", I(append as i32))?;
    vm.set(value, "#position", J(0))?;
    vm.set(value, "#closed", I(0))?;
    Ok(value)
}

fn file_path(vm: &Vm, value: Value) -> Result<String> {
    if vm.kind(value)? == "java/io/File" {
        let path = vm.obj(value)?.get("#path").ok_or("file has no path")?;
        return path_text(vm, path);
    }
    path_text(vm, value)
}

pub fn call(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    m: &Method,
    receiver: Option<Value>,
    a: &[Value],
) -> Result<Option<Value>> {
    let n = m.name.as_str();
    let o = receiver.unwrap_or(Null);
    let owner = m.owner.as_str();
    let c = match vm.kind(o).ok() {
        Some(FILE_CHANNEL)
            if matches!(
                owner,
                "java/nio/channels/SeekableByteChannel"
                    | "java/nio/channels/ByteChannel"
                    | "java/nio/channels/ReadableByteChannel"
                    | "java/nio/channels/WritableByteChannel"
                    | "java/nio/channels/GatheringByteChannel"
                    | "java/nio/channels/ScatteringByteChannel"
                    | "java/nio/channels/Channel"
                    | "java/nio/channels/InterruptibleChannel"
                    | "java/io/Closeable"
                    | "java/lang/AutoCloseable"
            ) =>
        {
            FILE_CHANNEL
        }
        Some(MAPPED_BUFFER)
            if matches!(owner, BYTE_BUFFER | MAPPED_BUFFER | "java/nio/Buffer" | "java/lang/Comparable") =>
        {
            BYTE_BUFFER
        }
        Some(BYTE_BUFFER) if matches!(owner, "java/nio/Buffer" | "java/lang/Comparable") => BYTE_BUFFER,
        Some(PATH) if matches!(owner, "java/lang/Comparable" | "java/lang/Iterable" | "java/nio/file/Watchable") => PATH,
        Some("java/io/File") if owner == "java/lang/Comparable" => "java/io/File",
        Some(FILE_TIME) if owner == "java/lang/Comparable" => FILE_TIME,
        Some(INSTANT) if owner == "java/lang/Comparable" => INSTANT,
        Some(FILE_LOCK) if matches!(owner, "java/io/Closeable" | "java/lang/AutoCloseable") => FILE_LOCK,
        Some(WATCH_SERVICE) if matches!(owner, "java/io/Closeable" | "java/lang/AutoCloseable") => WATCH_SERVICE,
        Some("java/nio/file/FileSystem") if matches!(owner, "java/io/Closeable" | "java/lang/AutoCloseable") => {
            "java/nio/file/FileSystem"
        }
        Some("java/io/InputStream") if matches!(owner, "java/io/Closeable" | "java/lang/AutoCloseable") => {
            "java/io/InputStream"
        }
        Some("java/io/OutputStream") if matches!(owner, "java/io/Closeable" | "java/lang/AutoCloseable") => {
            "java/io/OutputStream"
        }
        _ => owner,
    };
    let v = match (c, n, a) {
        ("java/nio/ByteOrder", "nativeOrder", []) => {
            vm.intern("java/nio/ByteOrder", "LITTLE_ENDIAN")?
        }
        ("java/nio/ByteOrder", "toString" | "name", []) => {
            let text = vm.text(o)?.to_owned();
            vm.string(&text)?
        }
        (
            "java/nio/file/StandardOpenOption"
            | "java/nio/file/StandardCopyOption"
            | "java/nio/file/LinkOption"
            | "java/nio/file/attribute/PosixFilePermission"
            | "java/nio/file/FileVisitResult"
            | "java/nio/file/FileVisitOption"
            | "java/nio/file/AccessMode",
            "name" | "toString",
            [],
        ) => {
            let text = vm.text(o)?.to_owned();
            vm.string(&text)?
        }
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
            "hashCode",
            [],
        ) => {
            let text = vm.text(o)?.to_owned();
            I(text.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b))) as i32)
        }
        (BYTE_BUFFER, "allocate" | "allocateDirect", [I(capacity)]) => {
            let capacity = usize::try_from(*capacity).map_err(|_| vm.exception("java/lang/IllegalArgumentException"))?;
            if capacity > MAX_FILE {
                return Err(vm.exception("java/lang/OutOfMemoryError"));
            }
            byte_buffer_new(vm, vec![0; capacity], 0, capacity, false)?
        }
        (BYTE_BUFFER, "wrap", [array]) => {
            let data = bytes_of(vm, *array)?;
            let len = data.len();
            byte_buffer_new(vm, data, 0, len, false)?
        }
        (BYTE_BUFFER, "wrap", [array, I(offset), I(length)]) => {
            let data = bytes_of(vm, *array)?;
            let offset = usize::try_from(*offset).map_err(|_| vm.exception("java/lang/IndexOutOfBoundsException"))?;
            let length = usize::try_from(*length).map_err(|_| vm.exception("java/lang/IndexOutOfBoundsException"))?;
            if offset.saturating_add(length) > data.len() {
                return Err(vm.exception("java/lang/IndexOutOfBoundsException"));
            }
            let slice = data[offset..offset + length].to_vec();
            byte_buffer_new(vm, slice, 0, length, false)?
        }
        (BYTE_BUFFER, "capacity", []) => I(byte_buffer_capacity(vm, o)? as i32),
        (BYTE_BUFFER, "limit", []) => I(byte_buffer_limit(vm, o)? as i32),
        (BYTE_BUFFER, "limit", [I(limit)]) => {
            let limit = usize::try_from(*limit).map_err(|_| vm.exception("java/lang/IllegalArgumentException"))?;
            let capacity = byte_buffer_capacity(vm, o)?;
            if limit > capacity {
                return Err(vm.exception("java/lang/IllegalArgumentException"));
            }
            let position = byte_buffer_position(vm, o)?;
            vm.obj_mut(o)?.fields.insert("#limit".into(), I(limit as i32));
            if position > limit {
                vm.obj_mut(o)?.fields.insert("#position".into(), I(limit as i32));
            }
            o
        }
        (BYTE_BUFFER, "position", []) => I(byte_buffer_position(vm, o)? as i32),
        (BYTE_BUFFER, "position", [I(position)]) => {
            let position = usize::try_from(*position).map_err(|_| vm.exception("java/lang/IllegalArgumentException"))?;
            let limit = byte_buffer_limit(vm, o)?;
            if position > limit {
                return Err(vm.exception("java/lang/IllegalArgumentException"));
            }
            vm.obj_mut(o)?.fields.insert("#position".into(), I(position as i32));
            o
        }
        (BYTE_BUFFER, "remaining", []) => I(byte_buffer_remaining(vm, o)? as i32),
        (BYTE_BUFFER, "hasRemaining", []) => I((byte_buffer_remaining(vm, o)? > 0) as i32),
        (BYTE_BUFFER, "mark", []) => {
            let position = byte_buffer_position(vm, o)?;
            vm.obj_mut(o)?.fields.insert("#mark".into(), I(position as i32));
            o
        }
        (BYTE_BUFFER, "reset", []) => {
            let mark = vm.obj(o)?.get("#mark").map_or(-1, |v| v.int().unwrap_or(-1));
            if mark < 0 {
                return Err(vm.exception("java/nio/InvalidMarkException"));
            }
            vm.obj_mut(o)?.fields.insert("#position".into(), I(mark));
            o
        }
        (BYTE_BUFFER, "clear", []) => {
            let capacity = byte_buffer_capacity(vm, o)?;
            let obj = vm.obj_mut(o)?;
            obj.fields.insert("#position".into(), I(0));
            obj.fields.insert("#limit".into(), I(capacity as i32));
            obj.fields.insert("#mark".into(), I(-1));
            o
        }
        (BYTE_BUFFER, "flip", []) => {
            let position = byte_buffer_position(vm, o)?;
            let obj = vm.obj_mut(o)?;
            obj.fields.insert("#limit".into(), I(position as i32));
            obj.fields.insert("#position".into(), I(0));
            obj.fields.insert("#mark".into(), I(-1));
            o
        }
        (BYTE_BUFFER, "rewind", []) => {
            let obj = vm.obj_mut(o)?;
            obj.fields.insert("#position".into(), I(0));
            obj.fields.insert("#mark".into(), I(-1));
            o
        }
        (BYTE_BUFFER, "compact", []) => {
            if vm.obj(o)?.get("#readonly").map_or(0, |v| v.int().unwrap_or(0)) != 0 {
                return Err(vm.exception("java/nio/ReadOnlyBufferException"));
            }
            let position = byte_buffer_position(vm, o)?;
            let limit = byte_buffer_limit(vm, o)?;
            let capacity = byte_buffer_capacity(vm, o)?;
            let remaining = limit.saturating_sub(position);
            let obj = vm.obj_mut(o)?;
            if position > 0 && remaining > 0 {
                obj.bytes.copy_within(position..limit, 0);
            }
            obj.fields.insert("#position".into(), I(remaining as i32));
            obj.fields.insert("#limit".into(), I(capacity as i32));
            obj.fields.insert("#mark".into(), I(-1));
            o
        }
        (BYTE_BUFFER, "array", []) => {
            if vm.obj(o)?.get("#readonly").map_or(0, |v| v.int().unwrap_or(0)) != 0 {
                return Err(vm.exception("java/nio/ReadOnlyBufferException"));
            }
            let data = vm.obj(o)?.bytes.clone();
            byte_array(vm, &data)?
        }
        (BYTE_BUFFER, "hasArray", []) => I((vm.obj(o)?.get("#readonly").map_or(0, |v| v.int().unwrap_or(0)) == 0) as i32),
        (BYTE_BUFFER, "arrayOffset", []) => {
            if vm.obj(o)?.get("#readonly").map_or(0, |v| v.int().unwrap_or(0)) != 0 {
                return Err(vm.exception("java/nio/ReadOnlyBufferException"));
            }
            I(0)
        }
        (BYTE_BUFFER, "isReadOnly", []) => I((vm.obj(o)?.get("#readonly").map_or(0, |v| v.int().unwrap_or(0)) != 0) as i32),
        (BYTE_BUFFER, "isDirect", []) => I(0),
        (BYTE_BUFFER, "compareTo", [other]) => {
            let left = vm.obj(o)?.bytes.clone();
            let right = vm.obj(*other)?.bytes.clone();
            let lp = byte_buffer_position(vm, o)?;
            let ll = byte_buffer_limit(vm, o)?;
            let rp = byte_buffer_position(vm, *other)?;
            let rl = byte_buffer_limit(vm, *other)?;
            let a = left.get(lp..ll).unwrap_or(&[]);
            let b = right.get(rp..rl).unwrap_or(&[]);
            I(match a.cmp(b) {
                std::cmp::Ordering::Less => -1,
                std::cmp::Ordering::Equal => 0,
                std::cmp::Ordering::Greater => 1,
            })
        }
        (BYTE_BUFFER, "asReadOnlyBuffer", []) => {
            let data = vm.obj(o)?.bytes.clone();
            let position = byte_buffer_position(vm, o)?;
            let limit = byte_buffer_limit(vm, o)?;
            let value = byte_buffer_new(vm, data, position, limit, true)?;
            let order = vm.obj(o)?.get("#order").unwrap_or(Null);
            if order != Null {
                vm.set(value, "#order", order)?;
            }
            value
        }
        (BYTE_BUFFER, "slice", [I(index), I(length)]) => {
            let index = usize::try_from(*index).map_err(|_| vm.exception("java/lang/IndexOutOfBoundsException"))?;
            let length = usize::try_from(*length).map_err(|_| vm.exception("java/lang/IndexOutOfBoundsException"))?;
            let capacity = byte_buffer_capacity(vm, o)?;
            if index.saturating_add(length) > capacity {
                return Err(vm.exception("java/lang/IndexOutOfBoundsException"));
            }
            let data = vm.obj(o)?.bytes.get(index..index + length).unwrap_or(&[]).to_vec();
            let readonly = vm.obj(o)?.get("#readonly").map_or(0, |v| v.int().unwrap_or(0)) != 0;
            let value = byte_buffer_new(vm, data, 0, length, readonly)?;
            let order = vm.obj(o)?.get("#order").unwrap_or(Null);
            if order != Null {
                vm.set(value, "#order", order)?;
            }
            value
        }
        (BYTE_BUFFER, "duplicate" | "slice", []) => {
            let data = vm.obj(o)?.bytes.clone();
            let position = byte_buffer_position(vm, o)?;
            let limit = byte_buffer_limit(vm, o)?;
            let (bytes, pos, lim) = if n == "slice" {
                (data.get(position..limit).unwrap_or(&[]).to_vec(), 0, limit.saturating_sub(position))
            } else {
                (data, position, limit)
            };
            let readonly = vm.obj(o)?.get("#readonly").map_or(0, |v| v.int().unwrap_or(0)) != 0;
            let value = byte_buffer_new(vm, bytes, pos, lim, readonly)?;
            let order = vm.obj(o)?.get("#order").unwrap_or(Null);
            if order != Null {
                vm.set(value, "#order", order)?;
            }
            value
        }
        (BYTE_BUFFER, "order", []) => vm.obj(o)?.get("#order").unwrap_or(Null),
        (BYTE_BUFFER, "order", [order]) => {
            vm.set(o, "#order", *order)?;
            o
        }
        (BYTE_BUFFER, "put", [I(value)]) => {
            write_primitive(vm, o, &[*value as u8])?;
            o
        }
        (BYTE_BUFFER, "put", [I(index), I(value)]) => {
            byte_buffer_absolute_write(vm, o, *index, &[*value as u8])?;
            o
        }
        (BYTE_BUFFER, "put", [array]) if vm.kind(*array).ok() == Some("[B") => {
            let data = bytes_of(vm, *array)?;
            if byte_buffer_write(vm, o, &data)? != data.len() {
                return Err(vm.exception("java/nio/BufferOverflowException"));
            }
            o
        }
        (BYTE_BUFFER, "put", [array, I(offset), I(length)]) if vm.kind(*array).ok() == Some("[B") => {
            let data = bytes_of(vm, *array)?;
            let offset = usize::try_from(*offset).map_err(|_| vm.exception("java/lang/IndexOutOfBoundsException"))?;
            let length = usize::try_from(*length).map_err(|_| vm.exception("java/lang/IndexOutOfBoundsException"))?;
            if offset.saturating_add(length) > data.len() {
                return Err(vm.exception("java/lang/IndexOutOfBoundsException"));
            }
            if byte_buffer_write(vm, o, &data[offset..offset + length])? != length {
                return Err(vm.exception("java/nio/BufferOverflowException"));
            }
            o
        }
        (BYTE_BUFFER, "put", [other]) => {
            if *other == o {
                return Err(vm.exception("java/lang/IllegalArgumentException"));
            }
            if vm.obj(o)?.get("#readonly").map_or(0, |v| v.int().unwrap_or(0)) != 0 {
                return Err(vm.exception("java/nio/ReadOnlyBufferException"));
            }
            let source_remaining = byte_buffer_remaining(vm, *other)?;
            if byte_buffer_remaining(vm, o)? < source_remaining {
                return Err(vm.exception("java/nio/BufferOverflowException"));
            }
            let data = byte_buffer_read(vm, *other, source_remaining)?;
            byte_buffer_write(vm, o, &data)?;
            o
        }
        (BYTE_BUFFER, "get", []) => {
            let data = read_primitive(vm, o, 1)?;
            I(i32::from(data[0]) & 0xff)
        }
        (BYTE_BUFFER, "get", [I(index)]) => {
            let data = byte_buffer_absolute_read(vm, o, *index, 1)?;
            I(i32::from(data[0]) & 0xff)
        }
        (BYTE_BUFFER, "get", [array]) if vm.kind(*array).ok() == Some("[B") => {
            let len = vm.obj(*array)?.elements.len();
            if byte_buffer_remaining(vm, o)? < len {
                return Err(vm.exception("java/nio/BufferUnderflowException"));
            }
            let data = byte_buffer_read(vm, o, len)?;
            let values: Vec<Value> = data.iter().map(|b| I(i32::from(*b))).collect();
            vm.obj_mut(*array)?.elements = values;
            o
        }
        (BYTE_BUFFER, "get", [array, I(offset), I(length)]) if vm.kind(*array).ok() == Some("[B") => {
            let offset = usize::try_from(*offset).map_err(|_| vm.exception("java/lang/IndexOutOfBoundsException"))?;
            let length = usize::try_from(*length).map_err(|_| vm.exception("java/lang/IndexOutOfBoundsException"))?;
            let elements_len = vm.obj(*array)?.elements.len();
            if offset.saturating_add(length) > elements_len {
                return Err(vm.exception("java/lang/IndexOutOfBoundsException"));
            }
            if byte_buffer_remaining(vm, o)? < length {
                return Err(vm.exception("java/nio/BufferUnderflowException"));
            }
            let data = byte_buffer_read(vm, o, length)?;
            let elements = &mut vm.obj_mut(*array)?.elements;
            for (i, byte) in data.iter().enumerate() {
                elements[offset + i] = I(i32::from(*byte));
            }
            o
        }
        (BYTE_BUFFER, "getInt" | "getLong" | "getShort" | "getFloat" | "getDouble" | "getChar", [I(index)]) => {
            let width = match n {
                "getInt" | "getFloat" => 4,
                "getLong" | "getDouble" => 8,
                "getShort" | "getChar" => 2,
                _ => 1,
            };
            let mut data = byte_buffer_absolute_read(vm, o, *index, width)?;
            if byte_buffer_little(vm, o)? {
                data.reverse();
            }
            match n {
                "getInt" => I(i32::from_be_bytes(data.try_into().unwrap())),
                "getLong" => J(i64::from_be_bytes(data.try_into().unwrap())),
                "getShort" => I(i16::from_be_bytes(data.try_into().unwrap()) as i32),
                "getChar" => I(u16::from_be_bytes(data.try_into().unwrap()) as i32),
                "getFloat" => F(f32::from_be_bytes(data.try_into().unwrap())),
                "getDouble" => D(f64::from_be_bytes(data.try_into().unwrap())),
                _ => unreachable!(),
            }
        }
        (BYTE_BUFFER, "getInt" | "getLong" | "getShort" | "getFloat" | "getDouble" | "getChar", []) => {
            let width = match n {
                "getInt" | "getFloat" => 4,
                "getLong" | "getDouble" => 8,
                "getShort" | "getChar" => 2,
                _ => 1,
            };
            let mut data = read_primitive(vm, o, width)?;
            if byte_buffer_little(vm, o)? {
                data.reverse();
            }
            match n {
                "getInt" => I(i32::from_be_bytes(data.try_into().unwrap())),
                "getLong" => J(i64::from_be_bytes(data.try_into().unwrap())),
                "getShort" => I(i16::from_be_bytes(data.try_into().unwrap()) as i32),
                "getChar" => I(u16::from_be_bytes(data.try_into().unwrap()) as i32),
                "getFloat" => F(f32::from_be_bytes(data.try_into().unwrap())),
                "getDouble" => D(f64::from_be_bytes(data.try_into().unwrap())),
                _ => unreachable!(),
            }
        }
        (BYTE_BUFFER, "putInt" | "putLong" | "putShort" | "putFloat" | "putDouble" | "putChar", [I(index), value]) => {
            let mut data = match n {
                "putInt" => value.int()?.to_be_bytes().to_vec(),
                "putLong" => value.long()?.to_be_bytes().to_vec(),
                "putShort" => (value.int()? as i16).to_be_bytes().to_vec(),
                "putChar" => (value.int()? as u16).to_be_bytes().to_vec(),
                "putFloat" => value.float()?.to_be_bytes().to_vec(),
                "putDouble" => value.double()?.to_be_bytes().to_vec(),
                _ => unreachable!(),
            };
            if byte_buffer_little(vm, o)? {
                data.reverse();
            }
            byte_buffer_absolute_write(vm, o, *index, &data)?;
            o
        }
        (BYTE_BUFFER, "putInt" | "putLong" | "putShort" | "putFloat" | "putDouble" | "putChar", [value]) => {
            let mut data = match n {
                "putInt" => value.int()?.to_be_bytes().to_vec(),
                "putLong" => value.long()?.to_be_bytes().to_vec(),
                "putShort" => (value.int()? as i16).to_be_bytes().to_vec(),
                "putChar" => (value.int()? as u16).to_be_bytes().to_vec(),
                "putFloat" => value.float()?.to_be_bytes().to_vec(),
                "putDouble" => value.double()?.to_be_bytes().to_vec(),
                _ => unreachable!(),
            };
            if byte_buffer_little(vm, o)? {
                data.reverse();
            }
            write_primitive(vm, o, &data)?;
            o
        }
        (BYTE_BUFFER, "equals", [other]) => {
            let left = vm.obj(o)?.bytes.clone();
            let right = vm.obj(*other)?.bytes.clone();
            let lp = byte_buffer_position(vm, o)?;
            let ll = byte_buffer_limit(vm, o)?;
            let rp = byte_buffer_position(vm, *other)?;
            let rl = byte_buffer_limit(vm, *other)?;
            I((left.get(lp..ll) == right.get(rp..rl)) as i32)
        }
        (BYTE_BUFFER, "hashCode", []) => {
            let data = vm.obj(o)?.bytes.clone();
            let position = byte_buffer_position(vm, o)?;
            let limit = byte_buffer_limit(vm, o)?;
            let mut hash = 1i32;
            for byte in data.get(position..limit).unwrap_or(&[]) {
                hash = hash.wrapping_mul(31).wrapping_add(i32::from(*byte));
            }
            I(hash)
        }
        (BYTE_BUFFER, "toString", []) => {
            let data = vm.obj(o)?.bytes.clone();
            let position = byte_buffer_position(vm, o)?;
            let limit = byte_buffer_limit(vm, o)?;
            let text = String::from_utf8_lossy(data.get(position..limit).unwrap_or(&[])).into_owned();
            vm.string(&text)?
        }
        (FILE_CHANNEL, "open", [path, rest @ ..]) => {
            let path = path_text(vm, *path)?;
            let mut option_values = Vec::new();
            let mut attrs = Vec::new();
            for value in rest {
                if vm.kind(*value).ok() == Some("[Ljava/nio/file/attribute/FileAttribute;") {
                    attrs.push(*value);
                } else {
                    option_values.push(*value);
                }
            }
            let names = option_names(vm, &option_values)?;
            let options = parse_open_options(&names, true);
            let channel = channel_open(vm, &path, &options)?;
            apply_file_attributes(vm, &path, &attrs)?;
            channel
        }
        (FILE_CHANNEL, "read", [buffers]) if vm.kind(*buffers).ok().is_some_and(|kind| kind.starts_with('[')) => {
            let len = vm.obj(*buffers)?.elements.len() as i32;
            channel_read_gather(vm, o, *buffers, 0, len)?
        }
        (FILE_CHANNEL, "read", [buffers, I(offset), I(length)]) => {
            channel_read_gather(vm, o, *buffers, *offset, *length)?
        }
        (FILE_CHANNEL, "read", [buffer]) => channel_read(vm, o, *buffer, None)?,
        (FILE_CHANNEL, "read", [buffer, J(position)]) => {
            if *position < 0 {
                return Err(vm.exception("java/lang/IllegalArgumentException"));
            }
            channel_read(vm, o, *buffer, Some(*position as u64))?
        }
        (FILE_CHANNEL, "write", [buffers]) if vm.kind(*buffers).ok().is_some_and(|kind| kind.starts_with('[')) => {
            let len = vm.obj(*buffers)?.elements.len() as i32;
            channel_write_gather(vm, o, *buffers, 0, len)?
        }
        (FILE_CHANNEL, "write", [buffers, I(offset), I(length)]) => {
            channel_write_gather(vm, o, *buffers, *offset, *length)?
        }
        (FILE_CHANNEL, "write", [buffer]) => channel_write(vm, o, *buffer, None)?,
        (FILE_CHANNEL, "write", [buffer, J(position)]) => {
            if *position < 0 {
                return Err(vm.exception("java/lang/IllegalArgumentException"));
            }
            channel_write(vm, o, *buffer, Some(*position as u64))?
        }
        (FILE_CHANNEL, "position", []) => {
            channel_check_open(vm, o)?;
            J(channel_position(vm, o)? as i64)
        }
        (FILE_CHANNEL, "position", [J(position)]) => {
            channel_check_open(vm, o)?;
            if *position < 0 {
                return Err(vm.exception("java/lang/IllegalArgumentException"));
            }
            channel_set_position(vm, o, *position as u64)?;
            o
        }
        (FILE_CHANNEL, "size", []) => {
            channel_check_open(vm, o)?;
            let path = channel_path(vm, o)?;
            let size = vm.fs.read(&path).map_err(|_| vm.exception("java/io/IOException"))?.map_or(0, |d| d.len());
            J(size as i64)
        }
        (FILE_CHANNEL, "truncate", [J(size)]) => {
            channel_check_open(vm, o)?;
            if *size < 0 {
                return Err(vm.exception("java/lang/IllegalArgumentException"));
            }
            let path = channel_path(vm, o)?;
            let current = vm.fs.read(&path).map_err(|_| vm.exception("java/io/IOException"))?.map_or(0, |d| d.len()) as u64;
            if (*size as u64) < current {
                vm.fs.truncate(&path, *size as u64).map_err(|_| vm.exception("java/io/IOException"))?;
                if channel_position(vm, o)? > *size as u64 {
                    channel_set_position(vm, o, *size as u64)?;
                }
            }
            o
        }
        (FILE_CHANNEL, "force", [_]) => {
            channel_check_open(vm, o)?;
            let path = channel_path(vm, o)?;
            if let Some(real) = vm
                .fs
                .root()
                .and_then(|root| VirtualFs::normalize(&path).map(|path| root.join(path)))
            {
                if let Ok(file) = std::fs::OpenOptions::new().write(true).open(real) {
                    let _ = file.sync_all();
                }
            }
            Void
        }
        (FILE_CHANNEL, "transferTo", [J(position), J(count), target]) => {
            if *position < 0 || *count < 0 {
                return Err(vm.exception("java/lang/IllegalArgumentException"));
            }
            channel_transfer_to(h, vm, o, *position as u64, *count as u64, *target)?
        }
        (FILE_CHANNEL, "transferFrom", [source, J(position), J(count)]) => {
            if *position < 0 || *count < 0 {
                return Err(vm.exception("java/lang/IllegalArgumentException"));
            }
            channel_transfer_from(h, vm, o, *source, *position as u64, *count as u64)?
        }
        (FILE_CHANNEL, "map", [mode, J(position), J(size)]) => {
            if *position < 0 || *size < 0 {
                return Err(vm.exception("java/lang/IllegalArgumentException"));
            }
            channel_map(vm, o, *mode, *position as u64, *size as u64)?
        }
        (FILE_CHANNEL, "lock", []) => channel_lock(vm, o, 0, i64::MAX, false, false)?,
        (FILE_CHANNEL, "tryLock", []) => channel_lock(vm, o, 0, i64::MAX, false, true)?,
        (FILE_CHANNEL, "lock", [J(position), J(size), I(shared)]) => {
            channel_lock(vm, o, *position, *size, *shared != 0, false)?
        }
        (FILE_CHANNEL, "tryLock", [J(position), J(size), I(shared)]) => {
            channel_lock(vm, o, *position, *size, *shared != 0, true)?
        }
        (FILE_CHANNEL, "lock", [J(position), J(size), I(shared), _attrs]) => {
            channel_lock(vm, o, *position, *size, *shared != 0, false)?
        }
        (FILE_CHANNEL, "tryLock", [J(position), J(size), I(shared), _attrs]) => {
            channel_lock(vm, o, *position, *size, *shared != 0, true)?
        }
        (FILE_CHANNEL, "close", []) => {
            if let Some(lock) = vm.obj(o)?.get("#lock")
                && lock != Null
            {
                release_lock(vm, lock)?;
            }
            let already_closed = vm.obj(o)?.get("#closed").map_or(0, |v| v.int().unwrap_or(0)) != 0;
            vm.set(o, "#closed", I(1))?;
            if !already_closed
                && vm.obj(o)?.get("#deleteOnClose").map_or(0, |v| v.int().unwrap_or(0)) != 0
            {
                let path = channel_path(vm, o)?;
                let _ = vm.fs.remove(&path);
            }
            Void
        }
        (FILE_CHANNEL, "isOpen", []) => I((vm.obj(o)?.get("#closed").map_or(0, |v| v.int().unwrap_or(0)) == 0) as i32),
        (FILE_CHANNEL, "toString", []) => {
            let path = channel_path(vm, o)?;
            vm.string(&format!("FileChannel[{path}]"))?
        }
        (BYTE_BUFFER, "force" | "load", []) if vm.kind(o).ok() == Some(MAPPED_BUFFER) => {
            byte_buffer_sync(vm, o)?;
            o
        }
        (BYTE_BUFFER, "force", [I(_), I(_)]) if vm.kind(o).ok() == Some(MAPPED_BUFFER) => {
            byte_buffer_sync(vm, o)?;
            o
        }
        (BYTE_BUFFER, "isLoaded", []) if vm.kind(o).ok() == Some(MAPPED_BUFFER) => I(1),
        (MAP_MODE, "toString" | "name", []) => {
            let text = vm.text(o)?.to_owned();
            vm.string(&text)?
        }
        (FILE_LOCK, "isValid", []) => {
            let valid = vm.obj(o)?.get("#valid").map_or(0, |v| v.int().unwrap_or(0)) != 0;
            let open = vm
                .obj(o)?
                .get("#channel")
                .and_then(|channel| vm.obj(channel).ok())
                .and_then(|channel| channel.get("#closed"))
                .map_or(true, |closed| closed.int().unwrap_or(0) == 0);
            I((valid && open) as i32)
        }
        (FILE_LOCK, "isShared", []) => vm.obj(o)?.get("#shared").unwrap_or(I(0)),
        (FILE_LOCK, "position", []) => vm.obj(o)?.get("#position").unwrap_or(J(0)),
        (FILE_LOCK, "size", []) => vm.obj(o)?.get("#size").unwrap_or(J(0)),
        (FILE_LOCK, "channel", []) => vm.obj(o)?.get("#channel").unwrap_or(Null),
        (FILE_LOCK, "release" | "close", []) => {
            release_lock(vm, o)?;
            Void
        }
        (FILE_LOCK, "toString", []) => {
            let position = vm.obj(o)?.get("#position").map_or(0, |v| v.long().unwrap_or(0));
            let size = vm.obj(o)?.get("#size").map_or(0, |v| v.long().unwrap_or(0));
            let shared = vm.obj(o)?.get("#shared").map_or(0, |v| v.int().unwrap_or(0)) != 0;
            vm.string(&format!("FileLock[{position}:{size}:{}]", if shared { "shared" } else { "exclusive" }))?
        }
        (FILE_LOCK, "equals", [other]) => {
            let same = vm.obj(o)?.get("#channel") == vm.obj(*other)?.get("#channel")
                && vm.obj(o)?.get("#position") == vm.obj(*other)?.get("#position")
                && vm.obj(o)?.get("#size") == vm.obj(*other)?.get("#size");
            I(same as i32)
        }
        (FILE_LOCK, "hashCode", []) => {
            let position = vm.obj(o)?.get("#position").map_or(0, |v| v.long().unwrap_or(0));
            let size = vm.obj(o)?.get("#size").map_or(0, |v| v.long().unwrap_or(0));
            I((position ^ size) as i32)
        }
        (WATCH_SERVICE, "poll", []) | (WATCH_SERVICE, "take", []) => {
            watch_scan(vm, o)?;
            watch_ready_key(vm, o)?
        }
        (WATCH_SERVICE, "poll", [J(timeout), unit]) => {
            let wait_ms = time_unit_millis(vm, *unit, *timeout)?;
            watch_poll(vm, o, wait_ms)?
        }
        (WATCH_SERVICE, "close", []) => {
            vm.set(o, "#closed", I(1))?;
            let keys = vm.obj(o)?.get("#keys").map(|v| vm.obj(v).map(|o| o.elements.clone())).transpose()?.unwrap_or_default();
            for key in keys {
                vm.set(key, "#valid", I(0))?;
                let empty = vm.sequence("java/util/ArrayList", &[])?;
                vm.set(key, "#events", empty)?;
            }
            Void
        }
        (WATCH_SERVICE, "toString", []) => {
            let closed = vm.obj(o)?.get("#closed").map_or(0, |v| v.int().unwrap_or(0)) != 0;
            vm.string(if closed { "WatchService[closed]" } else { "WatchService[open]" })?
        }
        (WATCH_KEY, "pollEvents", []) => {
            let events = watch_key_events(vm, o)?;
            vm.sequence("java/util/ArrayList", &events)?
        }
        (WATCH_KEY, "reset", []) => {
            let valid = vm.obj(o)?.get("#valid").map_or(0, |v| v.int().unwrap_or(0));
            I((valid != 0) as i32)
        }
        (WATCH_KEY, "cancel", []) => {
            vm.set(o, "#valid", I(0))?;
            let empty = vm.sequence("java/util/ArrayList", &[])?;
            vm.set(o, "#events", empty)?;
            Void
        }
        (WATCH_KEY, "isValid", []) => I((vm.obj(o)?.get("#valid").map_or(0, |v| v.int().unwrap_or(0)) != 0) as i32),
        (WATCH_KEY, "watchable", []) => vm.obj(o)?.get("#path").unwrap_or(Null),
        (WATCH_KEY, "toString", []) => {
            let path = vm.obj(o)?.get("#path").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            vm.string(&format!("WatchKey[{path}]"))?
        }
        (WATCH_EVENT, "kind", []) => vm.obj(o)?.get("#kind").unwrap_or(Null),
        (WATCH_EVENT, "context", []) => vm.obj(o)?.get("#context").unwrap_or(Null),
        (WATCH_EVENT, "count", []) => vm.obj(o)?.get("#count").unwrap_or(I(1)),
        (WATCH_EVENT, "toString", []) => {
            let kind = vm.obj(o)?.get("#kind").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let context = vm.obj(o)?.get("#context").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            vm.string(&format!("{kind}@{context}"))?
        }
        ("java/nio/file/StandardWatchEventKinds" | "java/nio/file/WatchEvent$Kind", "name" | "toString", []) => {
            let text = vm.text(o)?.to_owned();
            vm.string(&text)?
        }
        (FILE_TIME, "from", [instant]) => {
            let millis = time_millis(vm, *instant)?.unwrap_or(0);
            file_time(vm, millis)?
        }
        (FILE_TIME, "fromMillis", [J(millis)]) => file_time(vm, *millis)?,
        (FILE_TIME, "toInstant", []) => {
            let millis = vm.obj(o)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
            instant(vm, millis)?
        }
        (FILE_TIME, "toMillis", []) => J(vm.obj(o)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0))),
        (FILE_TIME, "toString", []) => {
            let millis = vm.obj(o)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
            vm.string(&format!("{millis}ms"))?
        }
        (FILE_TIME, "equals", [other]) => {
            let left = vm.obj(o)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
            let right = vm.obj(*other)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
            I((left == right) as i32)
        }
        (FILE_TIME, "compareTo", [other]) => {
            let left = vm.obj(o)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
            let right = vm.obj(*other)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
            I(left.cmp(&right) as i32)
        }
        (FILE_TIME, "hashCode", []) => {
            let millis = vm.obj(o)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
            I((millis ^ (millis >> 32)) as i32)
        }
        (INSTANT, "now", []) => {
            let millis = h.current_time_millis().unwrap_or_else(|| {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
                }
                #[cfg(target_arch = "wasm32")]
                {
                    0
                }
            });
            instant(vm, millis)?
        }
        (INSTANT, "ofEpochMilli", [J(millis)]) => instant(vm, *millis)?,
        (INSTANT, "ofEpochSecond", [J(seconds)]) => instant_parts(vm, *seconds, 0)?,
        (INSTANT, "ofEpochSecond", [J(seconds), J(nanos)]) => instant_parts(vm, *seconds, *nanos)?,
        (INSTANT, "parse", [input]) => {
            let input = vm.text(*input)?.to_owned();
            parse_instant(vm, &input)?
        }
        (INSTANT, "toEpochMilli", []) => {
            let (seconds, nanos) = instant_seconds_nanos(vm, o)?;
            J(seconds.saturating_mul(1000).saturating_add(i64::from(nanos / 1_000_000)))
        }
        (INSTANT, "getEpochSecond", []) => J(instant_seconds_nanos(vm, o)?.0),
        (INSTANT, "getNano", []) => I(instant_seconds_nanos(vm, o)?.1),
        (INSTANT, "plusMillis" | "minusMillis", [J(millis)]) => {
            let (seconds, nanos) = instant_seconds_nanos(vm, o)?;
            let delta = if n == "plusMillis" { *millis } else { -*millis };
            instant_parts(vm, seconds, i64::from(nanos) + delta.saturating_mul(1_000_000))?
        }
        (INSTANT, "plusSeconds" | "minusSeconds", [J(seconds)]) => {
            let (current, nanos) = instant_seconds_nanos(vm, o)?;
            let delta = if n == "plusSeconds" { *seconds } else { -*seconds };
            instant_parts(vm, current.saturating_add(delta), i64::from(nanos))?
        }
        (INSTANT, "plusNanos" | "minusNanos", [J(nanos)]) => {
            let (seconds, current) = instant_seconds_nanos(vm, o)?;
            let delta = if n == "plusNanos" { *nanos } else { -*nanos };
            let total = i128::from(seconds) * 1_000_000_000 + i128::from(current) + i128::from(delta);
            let new_seconds = i64::try_from(total.div_euclid(1_000_000_000)).map_err(|_| vm.exception("java/time/DateTimeException"))?;
            let new_nanos = total.rem_euclid(1_000_000_000) as i64;
            instant_parts(vm, new_seconds, new_nanos)?
        }
        (INSTANT, "plus" | "minus", [duration]) => {
            let (seconds, nanos) = instant_seconds_nanos(vm, o)?;
            let d_seconds = vm.obj(*duration)?.get("#seconds").map_or(0, |v| v.long().unwrap_or(0));
            let d_nanos = vm.obj(*duration)?.get("#nanos").map_or(0, |v| v.int().unwrap_or(0));
            let sign = if n == "plus" { 1i128 } else { -1i128 };
            let total = i128::from(seconds) * 1_000_000_000
                + i128::from(nanos)
                + sign * (i128::from(d_seconds) * 1_000_000_000 + i128::from(d_nanos));
            let new_seconds = i64::try_from(total.div_euclid(1_000_000_000)).map_err(|_| vm.exception("java/time/DateTimeException"))?;
            let new_nanos = total.rem_euclid(1_000_000_000) as i64;
            instant_parts(vm, new_seconds, new_nanos)?
        }
        (INSTANT, "isBefore" | "isAfter", [other]) => {
            let left = instant_seconds_nanos(vm, o)?;
            let right = instant_seconds_nanos(vm, *other)?;
            let result = if n == "isBefore" { left < right } else { left > right };
            I(result as i32)
        }
        (INSTANT, "toString", []) => {
            let (seconds, nanos) = instant_seconds_nanos(vm, o)?;
            vm.string(&instant_to_string(seconds, nanos))?
        }
        (INSTANT, "equals", [other]) => {
            let equal = *other != Null
                && vm.kind(*other).ok() == Some(INSTANT)
                && instant_seconds_nanos(vm, o)? == instant_seconds_nanos(vm, *other)?;
            I(equal as i32)
        }
        (INSTANT, "compareTo", [other]) => {
            let left = instant_seconds_nanos(vm, o)?;
            let right = instant_seconds_nanos(vm, *other)?;
            I(left.cmp(&right) as i32)
        }
        (INSTANT, "hashCode", []) => {
            let (seconds, nanos) = instant_seconds_nanos(vm, o)?;
            I((seconds as i32 ^ (seconds >> 32) as i32).wrapping_add(51i32.wrapping_mul(nanos)))
        }
        (PATH, "of", [first, rest @ ..]) if vm.kind(*first).ok() == Some("java/net/URI") => {
            let text = uri_text(vm, *first)?;
            let path = uri_path(&text);
            path_value(vm, path)?
        }
        (PATH, "of", [first, rest @ ..]) => {
            let mut parts = vec![*first];
            parts.extend_from_slice(rest);
            let text = join_paths(&parts, vm)?;
            path_value(vm, &text)?
        }
        (PATH, "getFileSystem", []) => vm.intern("java/nio/file/FileSystem", "default")?,
        (PATH, "isAbsolute", []) => I(vm.text(o)?.starts_with('/') as i32),
        (PATH, "getFileName", []) => {
            let text = vm.text(o)?.to_owned();
            if text == "/" || text.is_empty() {
                Null
            } else {
                let name = path_name(&text);
                if name.is_empty() { Null } else { path_value(vm, name)? }
            }
        }
        (PATH, "getParent", []) => {
            let text = vm.text(o)?.to_owned();
            match path_parent_text(&text) {
                Some(parent) => path_value(vm, &parent)?,
                None => Null,
            }
        }
        (PATH, "getRoot", []) => {
            let text = vm.text(o)?.to_owned();
            if text.starts_with('/') {
                path_value(vm, "/")?
            } else {
                Null
            }
        }
        (PATH, "getNameCount", []) => {
            let text = vm.text(o)?.to_owned();
            I(path_components(&text).len() as i32)
        }
        (PATH, "getName", [I(index)]) => {
            let text = vm.text(o)?.to_owned();
            let parts = path_components(&text);
            let index = usize::try_from(*index).map_err(|_| vm.exception("java/lang/IllegalArgumentException"))?;
            let part = parts.get(index).ok_or_else(|| vm.exception("java/lang/IllegalArgumentException"))?;
            path_value(vm, part)?
        }
        (PATH, "startsWith", [other]) => {
            let base = path_components(vm.text(o)?);
            let target = path_components(vm.text(*other)?);
            let left_abs = vm.text(o)?.starts_with('/');
            let right_abs = vm.text(*other)?.starts_with('/');
            I((left_abs == right_abs && base.len() >= target.len() && base[..target.len()] == target[..]) as i32)
        }
        (PATH, "endsWith", [other]) => {
            let base = path_components(vm.text(o)?);
            let target = path_components(vm.text(*other)?);
            I((base.len() >= target.len() && base[base.len() - target.len()..] == target[..]) as i32)
        }
        (PATH, "normalize", []) => {
            let text = vm.text(o)?.to_owned();
            path_value(vm, &normalize_path_text(&text))?
        }
        (PATH, "toAbsolutePath" | "toRealPath", []) => {
            let text = vm.text(o)?.to_owned();
            if text.starts_with('/') {
                path_value(vm, &text)?
            } else {
                path_value(vm, &format!("/{text}"))?
            }
        }
        (PATH, "toFile", []) => {
            let text = vm.text(o)?.to_owned();
            file_value(vm, &text)?
        }
        (PATH, "toUri", []) => {
            let text = vm.text(o)?.to_owned();
            let trimmed = text.trim_start_matches('/');
            vm.intern("java/net/URI", &format!("file:///{trimmed}"))?
        }
        (PATH, "toString", []) => {
            let text = vm.text(o)?.to_owned();
            vm.string(&text)?
        }
        (PATH, "equals", [other]) => {
            let left = vm.text(o)?.to_owned();
            let right = vm.text(*other)?.to_owned();
            I((left == right) as i32)
        }
        (PATH, "hashCode", []) => {
            let text = vm.text(o)?.to_owned();
            I(text.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b))) as i32)
        }
        (PATH, "subpath", [I(begin), I(end)]) => {
            let text = vm.text(o)?.to_owned();
            let parts = path_components(&text);
            let begin = usize::try_from(*begin).map_err(|_| vm.exception("java/lang/IllegalArgumentException"))?;
            let end = usize::try_from(*end).map_err(|_| vm.exception("java/lang/IllegalArgumentException"))?;
            if begin > end || end > parts.len() {
                return Err(vm.exception("java/lang/IllegalArgumentException"));
            }
            let joined = parts[begin..end].join("/");
            path_value(vm, &joined)?
        }
        (PATH, "relativize", [other]) => {
            let left_abs = vm.text(o)?.starts_with('/');
            let right_abs = vm.text(*other)?.starts_with('/');
            if left_abs != right_abs {
                return Err(vm.exception("java/lang/IllegalArgumentException"));
            }
            let base = path_components(vm.text(o)?);
            let target = path_components(vm.text(*other)?);
            let mut common = 0;
            while common < base.len() && common < target.len() && base[common] == target[common] {
                common += 1;
            }
            let mut parts: Vec<&str> = Vec::new();
            for _ in common..base.len() {
                parts.push("..");
            }
            parts.extend_from_slice(&target[common..]);
            path_value(vm, &parts.join("/"))?
        }
        (PATH, "compareTo", [other]) => {
            let left = vm.text(o)?.to_owned();
            let right = vm.text(*other)?.to_owned();
            I(left.cmp(&right) as i32)
        }
        (PATH, "iterator", []) => {
            let text = vm.text(o)?.to_owned();
            let names: Vec<String> = path_components(&text).iter().map(|part| (*part).to_owned()).collect();
            let mut parts = Vec::new();
            for part in names {
                parts.push(path_value(vm, &part)?);
            }
            let list = vm.sequence("java/util/ArrayList", &parts)?;
            let iterator = vm.alloc("java/util/Iterator")?;
            vm.set(iterator, "#list", list)?;
            vm.set(iterator, "#index", I(0))?;
            iterator
        }
        (PATH, "resolve", [other]) => {
            let base = vm.text(o)?.to_owned();
            let tail = vm.text(*other)?.to_owned();
            path_value(vm, &path_join(&base, &tail))?
        }
        (PATH, "resolveSibling", [other]) => {
            let base = vm.text(o)?.to_owned();
            let tail = vm.text(*other)?.to_owned();
            let joined = match path_parent_text(&base) {
                Some(parent) => path_join(&parent, &tail),
                None => tail,
            };
            path_value(vm, &joined)?
        }
        (PATH, "register", [service, kinds, rest @ ..]) => {
            if vm.kind(*service)? != WATCH_SERVICE {
                return Err(vm.exception("java/lang/IllegalArgumentException"));
            }
            if vm.obj(*service)?.get("#closed").map_or(0, |v| v.int().unwrap_or(0)) != 0 {
                return Err(vm.exception("java/nio/file/ClosedWatchServiceException"));
            }
            let path = vm.text(o)?.to_owned();
            if !vm.fs.is_dir(&path) {
                return Err(vm.exception("java/nio/file/NotDirectoryException"));
            }
            let keys = vm.obj(*service)?.get("#keys").map(|v| vm.obj(v).map(|o| o.elements.len())).transpose()?.unwrap_or(0);
            if keys >= MAX_WATCHES {
                return Err(vm.exception("java/lang/IllegalStateException"));
            }
            let kind_names = option_names(vm, &[*kinds])?;
            let kind_values: Vec<Value> = kind_names
                .iter()
                .map(|kind| watch_kind(vm, kind))
                .collect::<Result<Vec<_>>>()?;
            let kinds_list = vm.sequence("java/util/ArrayList", &kind_values)?;
            let key = vm.alloc(WATCH_KEY)?;
            let watch_path = path_value(vm, &path)?;
            vm.set(key, "#path", watch_path)?;
            vm.set(key, "#service", *service)?;
            vm.set(key, "#kinds", kinds_list)?;
            vm.set(key, "#valid", I(1))?;
            let empty = vm.sequence("java/util/ArrayList", &[])?;
            vm.set(key, "#events", empty)?;
            let entries = vm.fs.watch_snapshot(&path).map_err(|_| vm.exception("java/io/IOException"))?;
            let snapshot_values: Vec<Value> = entries
                .iter()
                .map(|entry| vm.string(&snapshot_entry(&entry.name, entry.size, entry.modified, entry.fingerprint)))
                .collect::<Result<Vec<_>>>()?;
            let snapshot = vm.sequence("java/util/ArrayList", &snapshot_values)?;
            vm.set(key, "#snapshot", snapshot)?;
            let existing = vm.obj(*service)?.get("#keys").map(|v| vm.obj(v).map(|o| o.elements.clone())).transpose()?.unwrap_or_default();
            let mut all = existing;
            all.push(key);
            let list = vm.sequence("java/util/ArrayList", &all)?;
            vm.set(*service, "#keys", list)?;
            let _ = rest;
            key
        }
        ("java/nio/file/Paths", "get", [first, rest @ ..]) if vm.kind(*first).ok() == Some("java/net/URI") => {
            let text = uri_text(vm, *first)?;
            let path = uri_path(&text);
            path_value(vm, path)?
        }
        ("java/nio/file/Paths", "get", [first, rest @ ..]) => {
            let mut parts = vec![*first];
            parts.extend_from_slice(rest);
            let text = join_paths(&parts, vm)?;
            path_value(vm, &text)?
        }
        ("java/nio/file/FileSystems", "getDefault", []) => {
            vm.intern("java/nio/file/FileSystem", "default")?
        }
        ("java/nio/file/FileSystems", "getFileSystem", [_]) => {
            vm.intern("java/nio/file/FileSystem", "default")?
        }
        ("java/nio/file/FileSystem", "getPath", [first, rest @ ..]) => {
            let mut parts = vec![*first];
            parts.extend_from_slice(rest);
            let text = join_paths(&parts, vm)?;
            path_value(vm, &text)?
        }
        ("java/nio/file/FileSystem", "getSeparator", []) => vm.string("/")?,
        ("java/nio/file/FileSystem", "isReadOnly", []) => I(0),
        ("java/nio/file/FileSystem", "isOpen", []) => I(1),
        ("java/nio/file/FileSystem", "close", []) => Void,
        ("java/nio/file/FileSystem", "getRootDirectories", []) => {
            let root = path_value(vm, "/")?;
            vm.sequence("java/util/ArrayList", &[root])?
        }
        ("java/nio/file/FileSystem", "supportedFileAttributeViews", []) => {
            let views = ["basic", "posix", "dos", "owner", "user"]
                .iter()
                .map(|view| vm.string(view))
                .collect::<Result<Vec<_>>>()?;
            vm.sequence("java/util/HashSet", &views)?
        }
        ("java/nio/file/FileSystem", "newWatchService", []) => {
            let service = vm.alloc(WATCH_SERVICE)?;
            let keys = vm.sequence("java/util/ArrayList", &[])?;
            vm.set(service, "#keys", keys)?;
            vm.set(service, "#closed", I(0))?;
            service
        }
        ("java/nio/file/FileSystem", "getFileStores", []) => {
            let store = file_store_value(vm, "config")?;
            vm.sequence("java/util/ArrayList", &[store])?
        }
        ("java/nio/file/FileSystem", "provider", []) => {
            let provider = vm.alloc("java/nio/file/spi/FileSystemProvider")?;
            let scheme = vm.string("file")?;
            vm.set(provider, "#scheme", scheme)?;
            provider
        }
        ("java/nio/file/FileSystem", "getUserPrincipalLookupService", []) => {
            vm.alloc("java/nio/file/attribute/UserPrincipalLookupService")?
        }
        ("java/nio/file/spi/FileSystemProvider", "getScheme", []) => vm.obj(o)?.get("#scheme").unwrap_or(Null),
        ("java/nio/file/spi/FileSystemProvider", "getFileSystem", [_]) => vm.intern("java/nio/file/FileSystem", "default")?,
        ("java/nio/file/spi/FileSystemProvider", "getPath", [uri]) => {
            let text = uri_text(vm, *uri)?;
            let path = uri_path(&text);
            path_value(vm, path)?
        }
        ("java/nio/file/spi/FileSystemProvider", "toString", []) => vm.string("FileSystemProvider[file]")?,
        ("java/nio/file/attribute/UserPrincipalLookupService", "lookupPrincipalByName", [name]) => {
            let name = vm.text(*name)?.to_owned();
            principal(vm, "java/nio/file/attribute/UserPrincipal", &name)?
        }
        ("java/nio/file/attribute/UserPrincipalLookupService", "lookupPrincipalByGroupName", [name]) => {
            let name = vm.text(*name)?.to_owned();
            principal(vm, "java/nio/file/attribute/GroupPrincipal", &name)?
        }
        (FILES, "exists", [path, rest @ ..]) => {
            let path = path_text(vm, *path)?;
            let follow = follow_from_options(vm, rest)?;
            I(vm.fs.metadata(&path, follow).ok().flatten().is_some() as i32)
        }
        (FILES, "notExists", [path, rest @ ..]) => {
            let path = path_text(vm, *path)?;
            let follow = follow_from_options(vm, rest)?;
            I(vm.fs.metadata(&path, follow).ok().flatten().is_none() as i32)
        }
        (FILES, "isDirectory", [path, rest @ ..]) => {
            let path = path_text(vm, *path)?;
            let follow = follow_from_options(vm, rest)?;
            I(vm.fs.metadata(&path, follow).ok().flatten().is_some_and(|m| m.is_dir) as i32)
        }
        (FILES, "isRegularFile", [path, rest @ ..]) => {
            let path = path_text(vm, *path)?;
            let follow = follow_from_options(vm, rest)?;
            I(vm.fs.metadata(&path, follow).ok().flatten().is_some_and(|m| m.is_file) as i32)
        }
        (FILES, "isSymbolicLink", [path]) => {
            let path = path_text(vm, *path)?;
            I(vm.fs.is_symlink(&path) as i32)
        }
        (FILES, "isReadable", [path]) => {
            let path = path_text(vm, *path)?;
            I(vm.fs.metadata(&path, true).ok().flatten().is_some_and(|m| m.permissions & 0o444 != 0) as i32)
        }
        (FILES, "isWritable", [path]) => {
            let path = path_text(vm, *path)?;
            I(vm.fs.metadata(&path, true).ok().flatten().is_some_and(|m| m.permissions & 0o222 != 0) as i32)
        }
        (FILES, "isExecutable", [path]) => {
            let path = path_text(vm, *path)?;
            I(vm.fs.metadata(&path, true).ok().flatten().is_some_and(|m| m.permissions & 0o111 != 0) as i32)
        }
        (FILES, "isHidden", [path]) => {
            let path = path_text(vm, *path)?;
            I(vm.fs.metadata(&path, true).ok().flatten().is_some_and(|m| m.hidden) as i32)
        }
        (FILES, "isSameFile", [left, right]) => {
            let left = path_text(vm, *left)?;
            let right = path_text(vm, *right)?;
            let left_meta = metadata_or_error(vm, &left, true)?;
            let right_meta = metadata_or_error(vm, &right, true)?;
            I((left_meta.file_key == right_meta.file_key) as i32)
        }
        (FILES, "size", [path]) => {
            let path = path_text(vm, *path)?;
            let meta = metadata_or_error(vm, &path, true)?;
            J(meta.size as i64)
        }
        (FILES, "getLastModifiedTime", [path, rest @ ..]) => {
            let path = path_text(vm, *path)?;
            let follow = follow_from_options(vm, rest)?;
            let meta = metadata_or_error(vm, &path, follow)?;
            file_time(vm, epoch_millis(meta.modified))?
        }
        (FILES, "setLastModifiedTime", [path, time]) => {
            let path = path_text(vm, *path)?;
            let millis = time_millis(vm, *time)?;
            vm.fs.set_times(&path, system_time(millis), None, None).map_err(|e| fs_error(vm, e))?;
            path_value(vm, &path)?
        }
        (FILES, "getOwner", [path, rest @ ..]) => {
            let path = path_text(vm, *path)?;
            let follow = follow_from_options(vm, rest)?;
            let meta = metadata_or_error(vm, &path, follow)?;
            principal(vm, "java/nio/file/attribute/UserPrincipal", &meta.owner)?
        }
        (FILES, "setOwner", [path, owner]) => {
            let path = path_text(vm, *path)?;
            let owner = principal_name(vm, *owner)?;
            vm.fs.set_owner(&path, &owner, None).map_err(|e| fs_error(vm, e))?;
            path_value(vm, &path)?
        }
        (FILES, "getPosixFilePermissions", [path, rest @ ..]) => {
            let path = path_text(vm, *path)?;
            let follow = follow_from_options(vm, rest)?;
            let meta = metadata_or_error(vm, &path, follow)?;
            permissions_set(vm, meta.permissions)?
        }
        (FILES, "setPosixFilePermissions", [path, permissions]) => {
            let path = path_text(vm, *path)?;
            let mode = permissions_mode(vm, *permissions)?;
            vm.fs.set_permissions(&path, mode).map_err(|e| fs_error(vm, e))?;
            path_value(vm, &path)?
        }
        (FILES, "getAttribute", [path, name, rest @ ..]) => {
            let path = path_text(vm, *path)?;
            let follow = follow_from_options(vm, rest)?;
            let meta = metadata_or_error(vm, &path, follow)?;
            let name = vm.text(*name)?.to_owned();
            if let Some(attr) = name.strip_prefix("user:") {
                match vm.fs.user_attr_read(&path, attr).map_err(|e| fs_error(vm, e))? {
                    Some(data) => byte_array(vm, &data)?,
                    None => return Err(vm.exception("java/nio/file/FileSystemException")),
                }
            } else {
                attribute_value(vm, &meta, &name)?
            }
        }
        (FILES, "setAttribute", [path, name, value, rest @ ..]) => {
            let path = path_text(vm, *path)?;
            let follow = follow_from_options(vm, rest)?;
            let name = vm.text(*name)?.to_owned();
            if let Some(attr) = name.strip_prefix("user:") {
                metadata_or_error(vm, &path, follow)?;
                let data = bytes_of(vm, *value)?;
                vm.fs
                    .user_attr_write(&path, attr, &data)
                    .map_err(|e| fs_error(vm, e))?;
            } else {
                set_attribute_value(vm, &path, &name, *value, follow)?;
            }
            path_value(vm, &path)?
        }
        (FILES, "readAttributes", [path, target, rest @ ..]) => {
            let path = path_text(vm, *path)?;
            let follow = follow_from_options(vm, rest)?;
            let meta = metadata_or_error(vm, &path, follow)?;
            let class = vm.kind(*target)?.to_owned();
            if class == "java/lang/Class" {
                let name = vm.text(*target)?.to_owned();
                if !matches!(
                    name.as_str(),
                    "java/nio/file/attribute/BasicFileAttributes"
                        | "java/nio/file/attribute/PosixFileAttributes"
                        | "java/nio/file/attribute/DosFileAttributes"
                ) {
                    return Err(vm.exception("java/lang/UnsupportedOperationException"));
                }
                basic_attributes(vm, &meta, &name)?
            } else {
                let spec = vm.text(*target)?.to_owned();
                if let Some(attrs) = spec.strip_prefix("user:") {
                    let mut pairs = Vec::new();
                    let names: Vec<String> = if attrs == "*" {
                        vm.fs.user_attr_list(&path).map_err(|e| fs_error(vm, e))?
                    } else {
                        attrs
                            .split(',')
                            .map(str::trim)
                            .filter(|name| !name.is_empty())
                            .map(str::to_owned)
                            .collect()
                    };
                    for attr in names {
                        let data = vm
                            .fs
                            .user_attr_read(&path, &attr)
                            .map_err(|e| fs_error(vm, e))?
                            .ok_or_else(|| vm.exception("java/nio/file/FileSystemException"))?;
                        pairs.push(vm.string(&attr)?);
                        pairs.push(byte_array(vm, &data)?);
                    }
                    vm.sequence("java/util/HashMap", &pairs)?
                } else {
                    attributes_map(vm, &meta, &spec)?
                }
            }
        }
        (FILES, "getFileAttributeView", [path, class, rest @ ..]) => {
            let path = path_text(vm, *path)?;
            let follow = follow_from_options(vm, rest)?;
            let class = vm.text(*class)?.to_owned();
            attribute_view(vm, &path, &class, follow)?
        }
        (FILES, "createFile", [path, attrs @ ..]) => {
            let path = path_text(vm, *path)?;
            if vm.fs.exists(&path) || vm.fs.is_symlink(&path) {
                return Err(vm.exception("java/nio/file/FileAlreadyExistsException"));
            }
            vm.fs.create_file(&path).map_err(|e| fs_error(vm, e))?;
            apply_file_attributes(vm, &path, attrs)?;
            path_value(vm, &path)?
        }
        (FILES, "createDirectory", [path, attrs @ ..]) => {
            let path = path_text(vm, *path)?;
            if vm.fs.exists(&path) || vm.fs.is_symlink(&path) {
                return Err(vm.exception("java/nio/file/FileAlreadyExistsException"));
            }
            vm.fs.create_directory(&path).map_err(|e| fs_error(vm, e))?;
            apply_file_attributes(vm, &path, attrs)?;
            path_value(vm, &path)?
        }
        (FILES, "createDirectories", [path, attrs @ ..]) => {
            let path = path_text(vm, *path)?;
            vm.fs.create_dir_all(&path).map_err(|e| fs_error(vm, e))?;
            apply_file_attributes(vm, &path, attrs)?;
            path_value(vm, &path)?
        }
        (FILES, "createTempFile", [dir, prefix, suffix, attrs @ ..]) if vm.kind(*dir).ok() != Some("java/lang/String") => {
            let dir = path_text(vm, *dir)?;
            let prefix = vm.text(*prefix)?.to_owned();
            let suffix = vm.text(*suffix)?.to_owned();
            let path = vm.fs.create_temp_file(&dir, &prefix, &suffix).map_err(|e| fs_error(vm, e))?;
            apply_file_attributes(vm, &path, attrs)?;
            path_value(vm, &path)?
        }
        (FILES, "createTempFile", [prefix, suffix, attrs @ ..]) => {
            let prefix = vm.text(*prefix)?.to_owned();
            let suffix = vm.text(*suffix)?.to_owned();
            vm.fs.create_dir_all("config").map_err(|e| fs_error(vm, e))?;
            let path = vm.fs.create_temp_file("config", &prefix, &suffix).map_err(|e| fs_error(vm, e))?;
            apply_file_attributes(vm, &path, attrs)?;
            path_value(vm, &path)?
        }
        (FILES, "createTempDirectory", [dir, prefix, attrs @ ..]) if vm.kind(*dir).ok() != Some("java/lang/String") => {
            let dir = path_text(vm, *dir)?;
            let prefix = vm.text(*prefix)?.to_owned();
            let path = vm.fs.create_temp_dir(&dir, &prefix).map_err(|e| fs_error(vm, e))?;
            apply_file_attributes(vm, &path, attrs)?;
            path_value(vm, &path)?
        }
        (FILES, "createTempDirectory", [prefix, attrs @ ..]) => {
            let prefix = vm.text(*prefix)?.to_owned();
            vm.fs.create_dir_all("config").map_err(|e| fs_error(vm, e))?;
            let path = vm.fs.create_temp_dir("config", &prefix).map_err(|e| fs_error(vm, e))?;
            apply_file_attributes(vm, &path, attrs)?;
            path_value(vm, &path)?
        }
        (FILES, "createLink", [link, existing]) => {
            let link = path_text(vm, *link)?;
            let existing = path_text(vm, *existing)?;
            vm.fs.hard_link(&link, &existing).map_err(|e| fs_error(vm, e))?;
            path_value(vm, &link)?
        }
        (FILES, "createSymbolicLink", [link, target, _attrs @ ..]) => {
            let link = path_text(vm, *link)?;
            let target = path_text(vm, *target)?;
            vm.fs.create_symlink(&link, &target).map_err(|e| fs_error(vm, e))?;
            path_value(vm, &link)?
        }
        (FILES, "readSymbolicLink", [path]) => {
            let path = path_text(vm, *path)?;
            let target = vm.fs.read_symlink(&path).map_err(|e| fs_error(vm, e))?;
            path_value(vm, &target)?
        }
        (FILES, "delete", [path]) => {
            let path = path_text(vm, *path)?;
            if !vm.fs.remove_entry(&path).map_err(|e| fs_error(vm, e))? {
                return Err(vm.exception("java/nio/file/NoSuchFileException"));
            }
            Void
        }
        (FILES, "deleteIfExists", [path]) => {
            let path = path_text(vm, *path)?;
            I(vm.fs.remove_entry(&path).map_err(|e| fs_error(vm, e))? as i32)
        }
        (FILES, "copy", [source, target, rest @ ..]) => {
            let source = path_text(vm, *source)?;
            let target = path_text(vm, *target)?;
            let names = option_names(vm, rest)?;
            vm.fs
                .copy_with_options(&source, &target, has_option(&names, "REPLACE_EXISTING"), has_option(&names, "COPY_ATTRIBUTES"))
                .map_err(|e| fs_error(vm, e))?;
            path_value(vm, &target)?
        }
        (FILES, "move", [source, target, rest @ ..]) => {
            let source = path_text(vm, *source)?;
            let target = path_text(vm, *target)?;
            let names = option_names(vm, rest)?;
            vm.fs
                .rename_with_options(&source, &target, has_option(&names, "REPLACE_EXISTING"), has_option(&names, "ATOMIC_MOVE"))
                .map_err(|e| fs_error(vm, e))?;
            path_value(vm, &target)?
        }
        (FILES, "readAllBytes", [path, _rest @ ..]) => {
            let path = path_text(vm, *path)?;
            let data = vm.fs.read(&path).map_err(|_| vm.exception("java/io/IOException"))?.ok_or_else(|| vm.exception("java/nio/file/NoSuchFileException"))?;
            byte_array(vm, &data)?
        }
        (FILES, "readString", [path, _rest @ ..]) => {
            let path = path_text(vm, *path)?;
            let data = vm.fs.read(&path).map_err(|_| vm.exception("java/io/IOException"))?.ok_or_else(|| vm.exception("java/nio/file/NoSuchFileException"))?;
            let text = String::from_utf8_lossy(&data).into_owned();
            vm.string(&text)?
        }
        (FILES, "readAllLines", [path, _rest @ ..]) => {
            let path = path_text(vm, *path)?;
            let data = vm.fs.read(&path).map_err(|_| vm.exception("java/io/IOException"))?.ok_or_else(|| vm.exception("java/nio/file/NoSuchFileException"))?;
            let text = String::from_utf8_lossy(&data);
            let mut lines = Vec::new();
            for line in text.lines() {
                lines.push(vm.string(line)?);
            }
            vm.sequence("java/util/ArrayList", &lines)?
        }
        (FILES, "write", [path, bytes, rest @ ..]) => {
            let path = path_text(vm, *path)?;
            let data = bytes_of(vm, *bytes)?;
            let names = option_names(vm, rest)?;
            let mut options = parse_open_options(&names, false);
            if names.is_empty() {
                options.write = true;
                options.create = true;
                options.truncate = true;
            }
            options.write = true;
            vm.fs.write_with_options(&path, &data, &options).map_err(|e| fs_error(vm, e))?;
            path_value(vm, &path)?
        }
        (FILES, "writeString", [path, text, rest @ ..]) => {
            let path = path_text(vm, *path)?;
            let text = vm.display(*text)?;
            let mut option_values = Vec::new();
            for value in rest {
                if vm.kind(*value).ok() == Some("java/nio/charset/Charset") {
                    continue;
                }
                option_values.push(*value);
            }
            let names = option_names(vm, &option_values)?;
            let mut options = parse_open_options(&names, false);
            if names.is_empty() {
                options.write = true;
                options.create = true;
                options.truncate = true;
            }
            options.write = true;
            vm.fs.write_with_options(&path, text.as_bytes(), &options).map_err(|e| fs_error(vm, e))?;
            path_value(vm, &path)?
        }
        (FILES, "newInputStream", [path, rest @ ..]) => {
            let path = path_text(vm, *path)?;
            let names = option_names(vm, rest)?;
            let options = parse_open_options(&names, true);
            if !vm.fs.exists(&path) && !options.create && !options.create_new {
                return Err(vm.exception("java/nio/file/NoSuchFileException"));
            }
            input_stream_value(vm, &path)?
        }
        (FILES, "newOutputStream", [path, rest @ ..]) => {
            let path = path_text(vm, *path)?;
            let names = option_names(vm, rest)?;
            let mut options = parse_open_options(&names, false);
            if names.is_empty() {
                options.write = true;
                options.create = true;
                options.truncate = true;
            }
            options.write = true;
            if options.create_new && vm.fs.exists(&path) {
                return Err(vm.exception("java/nio/file/FileAlreadyExistsException"));
            }
            if !vm.fs.exists(&path) && !options.create && !options.create_new {
                return Err(vm.exception("java/nio/file/NoSuchFileException"));
            }
            if !vm.fs.exists(&path) {
                vm.fs.create_file(&path).map_err(|e| fs_error(vm, e))?;
            }
            if options.truncate {
                vm.fs.truncate(&path, 0).map_err(|e| fs_error(vm, e))?;
            }
            output_stream_value(vm, &path, options.append)?
        }
        (FILES, "newBufferedWriter", [path, rest @ ..]) => {
            let path = path_text(vm, *path)?;
            let mut option_values = Vec::new();
            for value in rest {
                if vm.kind(*value).ok() == Some("java/nio/charset/Charset") {
                    continue;
                }
                option_values.push(*value);
            }
            let names = option_names(vm, &option_values)?;
            let mut options = parse_open_options(&names, false);
            if names.is_empty() {
                options.write = true;
                options.create = true;
                options.truncate = true;
            }
            options.write = true;
            if options.create_new && vm.fs.exists(&path) {
                return Err(vm.exception("java/nio/file/FileAlreadyExistsException"));
            }
            if !vm.fs.exists(&path) && !options.create && !options.create_new {
                return Err(vm.exception("java/nio/file/NoSuchFileException"));
            }
            if !vm.fs.exists(&path) {
                vm.fs.create_file(&path).map_err(|e| fs_error(vm, e))?;
            }
            if options.truncate {
                vm.fs.truncate(&path, 0).map_err(|e| fs_error(vm, e))?;
            }
            let writer = vm.alloc("java/io/BufferedWriter")?;
            let path_value = vm.string(&path)?;
            vm.set(writer, "#path", path_value)?;
            vm.set(writer, "#append", I(options.append as i32))?;
            writer
        }
        (FILES, "newByteChannel", [path, options, attrs @ ..]) => {
            let path = path_text(vm, *path)?;
            let names = option_names(vm, &[*options])?;
            let options = parse_open_options(&names, true);
            let channel = channel_open(vm, &path, &options)?;
            apply_file_attributes(vm, &path, attrs)?;
            channel
        }
        (FILES, "walkFileTree", [path, visitor]) => {
            let path = path_text(vm, *path)?;
            walk_file_tree(vm, h, *visitor, &path, usize::MAX, false)?;
            path_value(vm, &path)?
        }
        (FILES, "walkFileTree", [path, options, I(max_depth), visitor]) => {
            if *max_depth < 0 {
                return Err(vm.exception("java/lang/IllegalArgumentException"));
            }
            let path = path_text(vm, *path)?;
            let names = option_names(vm, &[*options])?;
            let follow = has_option(&names, "FOLLOW_LINKS");
            walk_file_tree(vm, h, *visitor, &path, *max_depth as usize, follow)?;
            path_value(vm, &path)?
        }
        (FILES, "find", [path, I(max_depth), matcher, _options @ ..]) => {
            if *max_depth < 0 {
                return Err(vm.exception("java/lang/IllegalArgumentException"));
            }
            let path = path_text(vm, *path)?;
            if vm.fs.metadata(&path, false).map_err(|e| fs_error(vm, e))?.is_none() {
                return Err(vm.exception("java/nio/file/NoSuchFileException"));
            }
            let paths = walk_paths(vm, &path, *max_depth as usize).map_err(|_| vm.exception("java/io/IOException"))?;
            let mut values = Vec::new();
            for entry in paths {
                let Some(meta) = vm.fs.metadata(&entry, false).map_err(|e| fs_error(vm, e))? else {
                    continue;
                };
                let attrs = basic_attributes(vm, &meta, "java/nio/file/attribute/BasicFileAttributes")?;
                let path_value = path_value(vm, &entry)?;
                let keep = vm.call(
                    h,
                    *matcher,
                    &Method::new(
                        "java/util/function/BiPredicate",
                        "test",
                        "(Ljava/lang/Object;Ljava/lang/Object;)Z",
                    ),
                    &[path_value, attrs],
                )?;
                if keep.boolean()? {
                    values.push(path_value);
                }
            }
            vm.sequence("java/util/stream/Stream", &values)?
        }
        (FILES, "walk", [path, rest @ ..]) => {
            let path = path_text(vm, *path)?;
            let max_depth = match rest.first() {
                Some(I(depth)) => {
                    if *depth < 0 {
                        return Err(vm.exception("java/lang/IllegalArgumentException"));
                    }
                    *depth as usize
                }
                _ => usize::MAX,
            };
            if vm.fs.metadata(&path, true).map_err(|e| fs_error(vm, e))?.is_none() {
                return Err(vm.exception("java/nio/file/NoSuchFileException"));
            }
            let paths = walk_paths(vm, &path, max_depth).map_err(|_| vm.exception("java/io/IOException"))?;
            let mut values = Vec::new();
            for entry in paths {
                values.push(path_value(vm, &entry)?);
            }
            vm.sequence("java/util/stream/Stream", &values)?
        }
        (FILES, "lines", [path, _rest @ ..]) => {
            let path = path_text(vm, *path)?;
            let data = vm.fs.read(&path).map_err(|_| vm.exception("java/io/IOException"))?.ok_or_else(|| vm.exception("java/nio/file/NoSuchFileException"))?;
            let text = String::from_utf8_lossy(&data);
            let mut lines = Vec::new();
            for line in text.lines() {
                lines.push(vm.string(line)?);
            }
            vm.sequence("java/util/stream/Stream", &lines)?
        }
        (FILES, "getFileStore", [path]) => {
            let path = path_text(vm, *path)?;
            metadata_or_error(vm, &path, true)?;
            file_store_value(vm, &path)?
        }
        (FILES, "getFileSystem", [_]) => vm.intern("java/nio/file/FileSystem", "default")?,
        (FILES, "mismatch", [left, right]) => {
            let left = path_text(vm, *left)?;
            let right = path_text(vm, *right)?;
            let a = vm.fs.read(&left).map_err(|_| vm.exception("java/io/IOException"))?.ok_or_else(|| vm.exception("java/nio/file/NoSuchFileException"))?;
            let b = vm.fs.read(&right).map_err(|_| vm.exception("java/io/IOException"))?.ok_or_else(|| vm.exception("java/nio/file/NoSuchFileException"))?;
            if a == b {
                J(-1)
            } else {
                let index = a.iter().zip(b.iter()).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
                J(index as i64)
            }
        }
        (FILES, "probeContentType", [_]) => Null,
        ("java/nio/file/attribute/BasicFileAttributes" | "java/nio/file/attribute/PosixFileAttributes" | "java/nio/file/attribute/DosFileAttributes", "isRegularFile", []) => vm.obj(o)?.get("#isRegularFile").unwrap_or(I(0)),
        ("java/nio/file/attribute/BasicFileAttributes" | "java/nio/file/attribute/PosixFileAttributes" | "java/nio/file/attribute/DosFileAttributes", "isDirectory", []) => vm.obj(o)?.get("#isDirectory").unwrap_or(I(0)),
        ("java/nio/file/attribute/BasicFileAttributes" | "java/nio/file/attribute/PosixFileAttributes" | "java/nio/file/attribute/DosFileAttributes", "isSymbolicLink", []) => vm.obj(o)?.get("#isSymbolicLink").unwrap_or(I(0)),
        ("java/nio/file/attribute/BasicFileAttributes" | "java/nio/file/attribute/PosixFileAttributes" | "java/nio/file/attribute/DosFileAttributes", "isOther", []) => vm.obj(o)?.get("#isOther").unwrap_or(I(0)),
        ("java/nio/file/attribute/BasicFileAttributes" | "java/nio/file/attribute/PosixFileAttributes" | "java/nio/file/attribute/DosFileAttributes", "size", []) => vm.obj(o)?.get("#size").unwrap_or(J(0)),
        ("java/nio/file/attribute/BasicFileAttributes" | "java/nio/file/attribute/PosixFileAttributes" | "java/nio/file/attribute/DosFileAttributes", "fileKey", []) => vm.obj(o)?.get("#fileKey").unwrap_or(Null),
        ("java/nio/file/attribute/BasicFileAttributes" | "java/nio/file/attribute/PosixFileAttributes" | "java/nio/file/attribute/DosFileAttributes", "lastModifiedTime", []) => vm.obj(o)?.get("#lastModifiedTime").unwrap_or(Null),
        ("java/nio/file/attribute/BasicFileAttributes" | "java/nio/file/attribute/PosixFileAttributes" | "java/nio/file/attribute/DosFileAttributes", "lastAccessTime", []) => vm.obj(o)?.get("#lastAccessTime").unwrap_or(Null),
        ("java/nio/file/attribute/BasicFileAttributes" | "java/nio/file/attribute/PosixFileAttributes" | "java/nio/file/attribute/DosFileAttributes", "creationTime", []) => vm.obj(o)?.get("#creationTime").unwrap_or(Null),
        ("java/nio/file/attribute/PosixFileAttributes", "permissions", []) => vm.obj(o)?.get("#permissions").unwrap_or(Null),
        ("java/nio/file/attribute/PosixFileAttributes" | "java/nio/file/attribute/FileOwnerAttributeView", "owner", []) => vm.obj(o)?.get("#owner").unwrap_or(Null),
        ("java/nio/file/attribute/PosixFileAttributes", "group", []) => vm.obj(o)?.get("#group").unwrap_or(Null),
        ("java/nio/file/attribute/DosFileAttributes", "isReadOnly", []) => vm.obj(o)?.get("#readonly").unwrap_or(I(0)),
        ("java/nio/file/attribute/DosFileAttributes", "isHidden", []) => vm.obj(o)?.get("#hidden").unwrap_or(I(0)),
        ("java/nio/file/attribute/DosFileAttributes", "isArchive", []) => vm.obj(o)?.get("#archive").unwrap_or(I(0)),
        ("java/nio/file/attribute/DosFileAttributes", "isSystem", []) => vm.obj(o)?.get("#system").unwrap_or(I(0)),
        ("java/nio/file/attribute/FileAttributeView" | "java/nio/file/attribute/BasicFileAttributeView" | "java/nio/file/attribute/PosixFileAttributeView" | "java/nio/file/attribute/DosFileAttributeView" | "java/nio/file/attribute/FileOwnerAttributeView" | "java/nio/file/attribute/UserDefinedFileAttributeView", "name", []) => {
            let name = match vm.kind(o)? {
                "java/nio/file/attribute/PosixFileAttributeView" => "posix",
                "java/nio/file/attribute/DosFileAttributeView" => "dos",
                "java/nio/file/attribute/FileOwnerAttributeView" => "owner",
                "java/nio/file/attribute/UserDefinedFileAttributeView" => "user",
                _ => "basic",
            };
            vm.string(name)?
        }
        ("java/nio/file/attribute/BasicFileAttributeView" | "java/nio/file/attribute/PosixFileAttributeView" | "java/nio/file/attribute/DosFileAttributeView" | "java/nio/file/attribute/FileOwnerAttributeView", "readAttributes", []) => {
            let path = vm.obj(o)?.get("#path").ok_or("view has no path")?;
            let path = path_text(vm, path)?;
            let follow = vm.obj(o)?.get("#follow").map_or(1, |v| v.int().unwrap_or(1)) != 0;
            let meta = metadata_or_error(vm, &path, follow)?;
            let class = match vm.kind(o)? {
                "java/nio/file/attribute/PosixFileAttributeView" => "java/nio/file/attribute/PosixFileAttributes",
                "java/nio/file/attribute/DosFileAttributeView" => "java/nio/file/attribute/DosFileAttributes",
                _ => "java/nio/file/attribute/BasicFileAttributes",
            };
            basic_attributes(vm, &meta, class)?
        }
        ("java/nio/file/attribute/BasicFileAttributeView" | "java/nio/file/attribute/PosixFileAttributeView" | "java/nio/file/attribute/DosFileAttributeView", "setTimes", [modified, accessed, created]) => {
            let path = vm.obj(o)?.get("#path").ok_or("view has no path")?;
            let path = path_text(vm, path)?;
            let modified = time_millis(vm, *modified)?;
            let accessed = time_millis(vm, *accessed)?;
            let created = time_millis(vm, *created)?;
            vm.fs.set_times(&path, system_time(modified), system_time(accessed), system_time(created)).map_err(|e| fs_error(vm, e))?;
            Void
        }
        ("java/nio/file/attribute/PosixFileAttributeView", "setPermissions", [permissions]) => {
            let path = vm.obj(o)?.get("#path").ok_or("view has no path")?;
            let path = path_text(vm, path)?;
            let mode = permissions_mode(vm, *permissions)?;
            vm.fs.set_permissions(&path, mode).map_err(|e| fs_error(vm, e))?;
            Void
        }
        ("java/nio/file/attribute/PosixFileAttributeView" | "java/nio/file/attribute/FileOwnerAttributeView", "setOwner", [owner]) => {
            let path = vm.obj(o)?.get("#path").ok_or("view has no path")?;
            let path = path_text(vm, path)?;
            let owner = principal_name(vm, *owner)?;
            vm.fs.set_owner(&path, &owner, None).map_err(|e| fs_error(vm, e))?;
            Void
        }
        ("java/nio/file/attribute/PosixFileAttributeView", "setGroup", [group]) => {
            let path = vm.obj(o)?.get("#path").ok_or("view has no path")?;
            let path = path_text(vm, path)?;
            let group = principal_name(vm, *group)?;
            let follow = vm.obj(o)?.get("#follow").map_or(1, |v| v.int().unwrap_or(1)) != 0;
            let meta = metadata_or_error(vm, &path, follow)?;
            vm.fs.set_owner(&path, &meta.owner, Some(&group)).map_err(|e| fs_error(vm, e))?;
            Void
        }
        ("java/nio/file/attribute/BasicFileAttributeView" | "java/nio/file/attribute/PosixFileAttributeView" | "java/nio/file/attribute/DosFileAttributeView", "setAttribute", [name, value]) => {
            let path = vm.obj(o)?.get("#path").ok_or("view has no path")?;
            let path = path_text(vm, path)?;
            let name = vm.text(*name)?.to_owned();
            let view = match vm.kind(o)? {
                "java/nio/file/attribute/PosixFileAttributeView" => "posix",
                "java/nio/file/attribute/DosFileAttributeView" => "dos",
                _ => "basic",
            };
            let name = if name.contains(':') { name } else { format!("{view}:{name}") };
            let follow = vm.obj(o)?.get("#follow").map_or(1, |v| v.int().unwrap_or(1)) != 0;
            set_attribute_value(vm, &path, &name, *value, follow)?;
            Void
        }
        ("java/nio/file/attribute/DosFileAttributeView", "setReadOnly" | "setHidden" | "setArchive" | "setSystem", [I(flag)]) => {
            let path = vm.obj(o)?.get("#path").ok_or("view has no path")?;
            let path = path_text(vm, path)?;
            let follow = vm.obj(o)?.get("#follow").map_or(1, |v| v.int().unwrap_or(1)) != 0;
            let mut meta = metadata_or_error(vm, &path, follow)?;
            match n {
                "setReadOnly" => {
                    meta.readonly = *flag != 0;
                    if meta.readonly {
                        meta.permissions &= !0o222;
                    } else {
                        meta.permissions |= 0o200;
                    }
                }
                "setHidden" => meta.hidden = *flag != 0,
                "setArchive" => meta.archive = *flag != 0,
                "setSystem" => meta.system = *flag != 0,
                _ => {}
            }
            vm.fs.set_metadata(&path, &meta).map_err(|e| fs_error(vm, e))?;
            Void
        }
        ("java/nio/file/attribute/FileOwnerAttributeView" | "java/nio/file/attribute/PosixFileAttributeView", "getOwner", []) => {
            let path = vm.obj(o)?.get("#path").ok_or("view has no path")?;
            let path = path_text(vm, path)?;
            let follow = vm.obj(o)?.get("#follow").map_or(1, |v| v.int().unwrap_or(1)) != 0;
            let meta = metadata_or_error(vm, &path, follow)?;
            principal(vm, "java/nio/file/attribute/UserPrincipal", &meta.owner)?
        }
        ("java/nio/file/attribute/PosixFileAttributeView", "getGroup", []) => {
            let path = vm.obj(o)?.get("#path").ok_or("view has no path")?;
            let path = path_text(vm, path)?;
            let follow = vm.obj(o)?.get("#follow").map_or(1, |v| v.int().unwrap_or(1)) != 0;
            let meta = metadata_or_error(vm, &path, follow)?;
            principal(vm, "java/nio/file/attribute/GroupPrincipal", &meta.group)?
        }
        ("java/nio/file/attribute/UserDefinedFileAttributeView", "list", []) => {
            let path = vm.obj(o)?.get("#path").ok_or("view has no path")?;
            let path = path_text(vm, path)?;
            let names = vm.fs.user_attr_list(&path).map_err(|e| fs_error(vm, e))?;
            let mut values = Vec::new();
            for name in names {
                values.push(vm.string(&name)?);
            }
            vm.sequence("java/util/ArrayList", &values)?
        }
        ("java/nio/file/attribute/UserDefinedFileAttributeView", "size", [name]) => {
            let path = vm.obj(o)?.get("#path").ok_or("view has no path")?;
            let path = path_text(vm, path)?;
            let name = vm.text(*name)?.to_owned();
            match vm.fs.user_attr_size(&path, &name).map_err(|e| fs_error(vm, e))? {
                Some(size) => I(size as i32),
                None => return Err(vm.exception("java/nio/file/FileSystemException")),
            }
        }
        ("java/nio/file/attribute/UserDefinedFileAttributeView", "read", [name, buffer]) => {
            let path = vm.obj(o)?.get("#path").ok_or("view has no path")?;
            let path = path_text(vm, path)?;
            let name = vm.text(*name)?.to_owned();
            let data = vm
                .fs
                .user_attr_read(&path, &name)
                .map_err(|e| fs_error(vm, e))?
                .ok_or_else(|| vm.exception("java/nio/file/FileSystemException"))?;
            if byte_buffer_remaining(vm, *buffer)? < data.len() {
                return Err(vm.exception("java/nio/file/FileSystemException"));
            }
            let written = byte_buffer_write(vm, *buffer, &data)?;
            I(written as i32)
        }
        ("java/nio/file/attribute/UserDefinedFileAttributeView", "write", [name, buffer]) => {
            let path = vm.obj(o)?.get("#path").ok_or("view has no path")?;
            let path = path_text(vm, path)?;
            let name = vm.text(*name)?.to_owned();
            let remaining = byte_buffer_remaining(vm, *buffer)?;
            let data = byte_buffer_read(vm, *buffer, remaining)?;
            let len = data.len();
            vm.fs
                .user_attr_write(&path, &name, &data)
                .map_err(|e| fs_error(vm, e))?;
            I(len as i32)
        }
        ("java/nio/file/attribute/UserDefinedFileAttributeView", "delete", [name]) => {
            let path = vm.obj(o)?.get("#path").ok_or("view has no path")?;
            let path = path_text(vm, path)?;
            let name = vm.text(*name)?.to_owned();
            if !vm.fs.user_attr_delete(&path, &name).map_err(|e| fs_error(vm, e))? {
                return Err(vm.exception("java/nio/file/FileSystemException"));
            }
            Void
        }
        ("java/nio/file/FileStore", "name", []) => vm.obj(o)?.get("#name").unwrap_or(Null),
        ("java/nio/file/FileStore", "type", []) => vm.obj(o)?.get("#type").unwrap_or(Null),
        ("java/nio/file/FileStore", "isReadOnly", []) => vm.obj(o)?.get("#readonly").unwrap_or(I(0)),
        ("java/nio/file/FileStore", "getTotalSpace", []) => vm.obj(o)?.get("#total").unwrap_or(J(0)),
        ("java/nio/file/FileStore", "getUsableSpace", []) => vm.obj(o)?.get("#usable").unwrap_or(J(0)),
        ("java/nio/file/FileStore", "getUnallocatedSpace", []) => vm.obj(o)?.get("#unallocated").unwrap_or(J(0)),
        ("java/nio/file/FileStore", "supportsFileAttributeView", [view]) => {
            let view = vm.text(*view)?.to_owned();
            let view = if view.contains("Posix") {
                "posix"
            } else if view.contains("Dos") {
                "dos"
            } else if view.contains("Owner") {
                "owner"
            } else if view.contains("UserDefined") {
                "user"
            } else if view.contains("Basic") {
                "basic"
            } else {
                view.as_str()
            };
            I(matches!(view, "basic" | "posix" | "dos" | "owner" | "user") as i32)
        }
        ("java/nio/file/FileStore", "toString", []) => {
            let name = vm.obj(o)?.get("#name").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            vm.string(&format!("FileStore[{name}]"))?
        }
        ("java/nio/file/FileStore", "getAttribute", [name]) => {
            let name = vm.text(*name)?.to_owned();
            match name.as_str() {
                "totalSpace" => super::standard::box_primitive(
                    vm,
                    "java/lang/Long",
                    vm.obj(o)?.get("#total").unwrap_or(J(0)),
                )?,
                "usableSpace" => super::standard::box_primitive(
                    vm,
                    "java/lang/Long",
                    vm.obj(o)?.get("#usable").unwrap_or(J(0)),
                )?,
                "unallocatedSpace" => super::standard::box_primitive(
                    vm,
                    "java/lang/Long",
                    vm.obj(o)?.get("#unallocated").unwrap_or(J(0)),
                )?,
                "readOnly" => super::standard::box_primitive(
                    vm,
                    "java/lang/Boolean",
                    I(vm.obj(o)?.get("#readonly").map_or(0, |v| v.int().unwrap_or(0))),
                )?,
                _ => {
                    let path = vm.obj(o)?.get("#path").ok_or("store has no path")?;
                    let path = path_text(vm, path)?;
                    let meta = metadata_or_error(vm, &path, true)?;
                    attribute_value(vm, &meta, &name)?
                }
            }
        }
        ("java/nio/file/attribute/PosixFilePermissions", "fromString", [text]) => {
            let mode = permissions_from_string(vm.text(*text)?).map_err(|_| vm.exception("java/lang/IllegalArgumentException"))?;
            permissions_set(vm, mode)?
        }
        ("java/nio/file/attribute/PosixFilePermissions", "toString", [permissions]) => {
            let mode = permissions_mode(vm, *permissions)?;
            vm.string(&permissions_string(mode))?
        }
        ("java/nio/file/attribute/PosixFilePermissions", "asFileAttribute", [permissions]) => {
            let attr = vm.alloc("java/nio/file/attribute/FileAttribute")?;
            let name = vm.string("posix:permissions")?;
            vm.set(attr, "#name", name)?;
            vm.set(attr, "#value", *permissions)?;
            attr
        }
        ("java/nio/file/attribute/FileAttribute", "name", []) => vm.obj(o)?.get("#name").unwrap_or(Null),
        ("java/nio/file/attribute/FileAttribute", "value", []) => vm.obj(o)?.get("#value").unwrap_or(Null),
        ("java/nio/file/attribute/UserPrincipal" | "java/nio/file/attribute/GroupPrincipal", "getName" | "toString", []) => vm.obj(o)?.get("#name").unwrap_or(Null),
        ("java/nio/file/attribute/UserPrincipal" | "java/nio/file/attribute/GroupPrincipal", "equals", [other]) => {
            let left = vm.obj(o)?.get("#name").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let right = vm.obj(*other)?.get("#name").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            I((left == right) as i32)
        }
        ("java/nio/file/attribute/UserPrincipal" | "java/nio/file/attribute/GroupPrincipal", "hashCode", []) => {
            let name = vm.obj(o)?.get("#name").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            I(name.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b))) as i32)
        }
        ("java/io/File", "<init>", [uri]) if vm.kind(*uri).ok() == Some("java/net/URI") => {
            let text = uri_text(vm, *uri)?;
            let path = uri_path(&text);
            let value = vm.string(path)?;
            vm.set(o, "#path", value)?;
            Void
        }
        ("java/io/File", "<init>", [path]) => {
            let path = path_text(vm, *path)?;
            let value = vm.string(&path)?;
            vm.set(o, "#path", value)?;
            Void
        }
        ("java/io/File", "<init>", [parent, child]) => {
            let parent = file_path(vm, *parent)?;
            let child = vm.text(*child)?.to_owned();
            let path = if parent.is_empty() { child } else { format!("{parent}/{child}") };
            let value = vm.string(&path)?;
            vm.set(o, "#path", value)?;
            Void
        }
        ("java/io/File", "toPath", []) => {
            let path = file_path(vm, o)?;
            path_value(vm, &path)?
        }
        ("java/io/File", "getPath" | "toString", []) => {
            let path = file_path(vm, o)?;
            vm.string(&path)?
        }
        ("java/io/File", "getAbsolutePath" | "getCanonicalPath", []) => {
            let path = file_path(vm, o)?;
            let absolute = if path.starts_with('/') { path } else { format!("/{path}") };
            vm.string(&absolute)?
        }
        ("java/io/File", "isAbsolute", []) => {
            let path = file_path(vm, o)?;
            I(path.starts_with('/') as i32)
        }
        ("java/io/File", "getName", []) => {
            let path = file_path(vm, o)?;
            vm.string(path_name(&path))?
        }
        ("java/io/File", "getParent", []) => {
            let path = file_path(vm, o)?;
            match path_parent_text(&path) {
                Some(parent) => vm.string(&parent)?,
                None => Null,
            }
        }
        ("java/io/File", "getParentFile", []) => {
            let path = file_path(vm, o)?;
            match path_parent_text(&path) {
                Some(parent) => file_value(vm, &parent)?,
                None => Null,
            }
        }
        ("java/io/File", "getAbsoluteFile" | "getCanonicalFile", []) => {
            let path = file_path(vm, o)?;
            let absolute = if path.starts_with('/') { path } else { format!("/{path}") };
            file_value(vm, &absolute)?
        }
        ("java/io/File", "exists", []) => {
            let path = file_path(vm, o)?;
            I(vm.fs.exists(&path) as i32)
        }
        ("java/io/File", "isFile", []) => {
            let path = file_path(vm, o)?;
            I(vm.fs.is_file(&path) as i32)
        }
        ("java/io/File", "isDirectory", []) => {
            let path = file_path(vm, o)?;
            I(vm.fs.is_dir(&path) as i32)
        }
        ("java/io/File", "isHidden", []) => {
            let path = file_path(vm, o)?;
            I(vm.fs.metadata(&path, true).ok().flatten().is_some_and(|m| m.hidden) as i32)
        }
        ("java/io/File", "length", []) => {
            let path = file_path(vm, o)?;
            J(vm.fs.metadata(&path, true).ok().flatten().map_or(0, |m| m.size) as i64)
        }
        ("java/io/File", "lastModified", []) => {
            let path = file_path(vm, o)?;
            J(vm.fs.metadata(&path, true).ok().flatten().map_or(0, |m| epoch_millis(m.modified)))
        }
        ("java/io/File", "setLastModified", [J(millis)]) => {
            let path = file_path(vm, o)?;
            I(vm.fs.set_times(&path, system_time(Some(*millis)), None, None).is_ok() as i32)
        }
        ("java/io/File", "canRead", []) => {
            let path = file_path(vm, o)?;
            I(vm.fs.metadata(&path, true).ok().flatten().is_some_and(|m| m.permissions & 0o444 != 0) as i32)
        }
        ("java/io/File", "canWrite", []) => {
            let path = file_path(vm, o)?;
            I(vm.fs.metadata(&path, true).ok().flatten().is_some_and(|m| m.permissions & 0o222 != 0) as i32)
        }
        ("java/io/File", "canExecute", []) => {
            let path = file_path(vm, o)?;
            I(vm.fs.metadata(&path, true).ok().flatten().is_some_and(|m| m.permissions & 0o111 != 0) as i32)
        }
        ("java/io/File", "setReadable" | "setWritable" | "setExecutable", [I(flag), ..]) => {
            let path = file_path(vm, o)?;
            match metadata_or_error(vm, &path, true) {
                Ok(mut meta) => {
                    let bit = match n {
                        "setReadable" => 0o444,
                        "setWritable" => 0o222,
                        _ => 0o111,
                    };
                    if *flag != 0 {
                        meta.permissions |= bit;
                    } else {
                        meta.permissions &= !bit;
                    }
                    I(vm.fs.set_metadata(&path, &meta).is_ok() as i32)
                }
                Err(_) => I(0),
            }
        }
        ("java/io/File", "setReadOnly", []) => {
            let path = file_path(vm, o)?;
            match metadata_or_error(vm, &path, true) {
                Ok(mut meta) => {
                    meta.permissions &= !0o222;
                    meta.readonly = true;
                    I(vm.fs.set_metadata(&path, &meta).is_ok() as i32)
                }
                Err(_) => I(0),
            }
        }
        ("java/io/File", "delete", []) => {
            let path = file_path(vm, o)?;
            I(vm.fs.remove_entry(&path).unwrap_or(false) as i32)
        }
        ("java/io/File", "deleteOnExit", []) => Void,
        ("java/io/File", "mkdir", []) => {
            let path = file_path(vm, o)?;
            I(vm.fs.create_directory(&path).is_ok() as i32)
        }
        ("java/io/File", "mkdirs", []) => {
            let path = file_path(vm, o)?;
            if vm.fs.exists(&path) || vm.fs.is_symlink(&path) {
                I(0)
            } else {
                I(vm.fs.create_dir_all(&path).is_ok() as i32)
            }
        }
        ("java/io/File", "createNewFile", []) => {
            let path = file_path(vm, o)?;
            if vm.fs.exists(&path) {
                I(0)
            } else {
                I(vm.fs.create_file(&path).is_ok() as i32)
            }
        }
        ("java/io/File", "renameTo", [target]) => {
            let from = file_path(vm, o)?;
            let to = file_path(vm, *target)?;
            I(vm.fs.rename_with_options(&from, &to, true, false).is_ok() as i32)
        }
        ("java/io/File", "list", []) => {
            let path = file_path(vm, o)?;
            if !vm.fs.is_dir(&path) {
                Null
            } else {
                match vm.fs.list(&path) {
                    Ok(entries) => {
                        let mut names = Vec::new();
                        for entry in entries {
                            names.push(vm.string(path_name(&entry))?);
                        }
                        vm.sequence("[Ljava/lang/String;", &names)?
                    }
                    Err(_) => Null,
                }
            }
        }
        ("java/io/File", "listFiles", []) => {
            let path = file_path(vm, o)?;
            if !vm.fs.is_dir(&path) {
                Null
            } else {
                match vm.fs.list(&path) {
                    Ok(entries) => {
                        let mut files = Vec::new();
                        for entry in entries {
                            files.push(file_value(vm, &entry)?);
                        }
                        vm.sequence("[Ljava/io/File;", &files)?
                    }
                    Err(_) => Null,
                }
            }
        }
        ("java/io/File", "getFreeSpace" | "getTotalSpace" | "getUsableSpace", []) => {
            let path = file_path(vm, o)?;
            let (_, _, _, total, usable, _) = if vm.fs.exists(&path) {
                vm.fs.file_store(&path).unwrap_or_default()
            } else {
                Default::default()
            };
            J(if n == "getTotalSpace" { total } else { usable } as i64)
        }
        ("java/io/File", "toURI", []) => {
            let path = file_path(vm, o)?;
            let absolute = if path.starts_with('/') { path } else { format!("/{path}") };
            vm.intern("java/net/URI", &format!("file://{absolute}"))?
        }
        ("java/io/File", "toURL", []) => {
            let path = file_path(vm, o)?;
            let absolute = if path.starts_with('/') { path } else { format!("/{path}") };
            vm.intern("java/net/URL", &format!("file://{absolute}"))?
        }
        ("java/io/File", "equals", [other]) => {
            let left = file_path(vm, o)?;
            let right = file_path(vm, *other)?;
            I((VirtualFs::normalize(&left) == VirtualFs::normalize(&right)) as i32)
        }
        ("java/io/File", "hashCode", []) => {
            let path = file_path(vm, o)?;
            I(path.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b))) as i32)
        }
        ("java/io/File", "compareTo", [other]) => {
            let left = file_path(vm, o)?;
            let right = file_path(vm, *other)?;
            I(left.cmp(&right) as i32)
        }
        ("java/io/InputStream", "read", []) => {
            let data = input_stream_read(vm, o, 1)?;
            if data.is_empty() { I(-1) } else { I(i32::from(data[0])) }
        }
        ("java/io/InputStream", "read", [array]) => {
            let len = vm.obj(*array)?.elements.len();
            let data = input_stream_read(vm, o, len)?;
            if data.is_empty() {
                I(-1)
            } else {
                let values: Vec<Value> = data.iter().map(|b| I(i32::from(*b))).collect();
                vm.obj_mut(*array)?.elements = values;
                I(data.len() as i32)
            }
        }
        ("java/io/InputStream", "read", [array, I(offset), I(length)]) => {
            let offset = usize::try_from(*offset).map_err(|_| vm.exception("java/lang/IndexOutOfBoundsException"))?;
            let length = usize::try_from(*length).map_err(|_| vm.exception("java/lang/IndexOutOfBoundsException"))?;
            let elements_len = vm.obj(*array)?.elements.len();
            if offset.saturating_add(length) > elements_len {
                return Err(vm.exception("java/lang/IndexOutOfBoundsException"));
            }
            let data = input_stream_read(vm, o, length)?;
            if data.is_empty() {
                I(-1)
            } else {
                let elements = &mut vm.obj_mut(*array)?.elements;
                for (i, byte) in data.iter().enumerate() {
                    elements[offset + i] = I(i32::from(*byte));
                }
                I(data.len() as i32)
            }
        }
        ("java/io/InputStream", "skip", [J(count)]) => {
            if *count <= 0 {
                J(0)
            } else {
                let limit = usize::try_from((*count).min(MAX_FILE as i64)).unwrap_or(MAX_FILE);
                let data = input_stream_read(vm, o, limit)?;
                J(data.len() as i64)
            }
        }
        ("java/io/InputStream", "readAllBytes", []) => {
            let data = input_stream_read(vm, o, MAX_FILE)?;
            byte_array(vm, &data)?
        }
        ("java/io/InputStream", "available", []) => {
            if vm.obj(o)?.get("#closed").map_or(0, |v| v.int().unwrap_or(0)) != 0 {
                return Err(vm.exception("java/io/IOException"));
            }
            let kind = vm.kind(o)?.to_owned();
            if kind == "java/io/ByteArrayInputStream" || vm.obj(o)?.get("#content").is_some() {
                let size = if let Some(content) = vm.obj(o)?.get("#content") {
                    vm.text(content)?.len()
                } else {
                    vm.obj(o)?.bytes.len()
                };
                let pos = vm.obj(o)?.get("#pos").map_or(0, |v| v.int().unwrap_or(0)).max(0) as usize;
                return Ok(Some(I(size.saturating_sub(pos) as i32)));
            }
            let path = vm.obj(o)?.get("#path").ok_or("stream has no path")?;
            let path = path_text(vm, path)?;
            let position = vm.obj(o)?.get("#position").map_or(0, |v| v.long().unwrap_or(0)).max(0) as u64;
            let size = vm.fs.read(&path).map_err(|_| vm.exception("java/io/IOException"))?.map_or(0, |d| d.len() as u64);
            I(size.saturating_sub(position) as i32)
        }
        ("java/io/InputStream", "close", []) => {
            vm.set(o, "#closed", I(1))?;
            Void
        }
        ("java/io/OutputStream", "write", [I(value)]) => {
            output_stream_write(vm, o, &[*value as u8])?;
            Void
        }
        ("java/io/OutputStream", "write", [array]) => {
            let data = bytes_of(vm, *array)?;
            output_stream_write(vm, o, &data)?;
            Void
        }
        ("java/io/OutputStream", "write", [array, I(offset), I(length)]) => {
            let data = bytes_of(vm, *array)?;
            let offset = usize::try_from(*offset).map_err(|_| vm.exception("java/lang/IndexOutOfBoundsException"))?;
            let length = usize::try_from(*length).map_err(|_| vm.exception("java/lang/IndexOutOfBoundsException"))?;
            if offset.saturating_add(length) > data.len() {
                return Err(vm.exception("java/lang/IndexOutOfBoundsException"));
            }
            output_stream_write(vm, o, &data[offset..offset + length])?;
            Void
        }
        ("java/io/OutputStream", "flush", []) => {
            if vm.obj(o)?.get("#closed").map_or(0, |v| v.int().unwrap_or(0)) != 0 {
                return Err(vm.exception("java/io/IOException"));
            }
            Void
        }
        ("java/io/OutputStream", "close", []) => {
            vm.set(o, "#closed", I(1))?;
            Void
        }
        _ => return Ok(None),
    };
    Ok(Some(v))
}
