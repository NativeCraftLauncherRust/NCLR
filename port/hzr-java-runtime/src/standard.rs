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

pub(crate) fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = year - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn days_in_month(year: i64, month: i64) -> i64 {
    let (next_year, next_month) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    days_from_civil(next_year, next_month, 1) - days_from_civil(year, month, 1)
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
    tz: &crate::timezone::TimeZoneData,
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

#[derive(Clone)]
pub(crate) struct CalendarFields {
    pub(crate) year: i64,
    pub(crate) month: i64,
    pub(crate) day: i64,
    pub(crate) hour: i64,
    pub(crate) minute: i64,
    pub(crate) second: i64,
    pub(crate) millis: i64,
    pub(crate) weekday: i64,
    pub(crate) day_of_year: i64,
    pub(crate) zone_offset: i64,
    pub(crate) dst_offset: i64,
}

pub(crate) fn calendar_fields(millis: i64, tz: &crate::timezone::TimeZoneData) -> CalendarFields {
    let offset = tz.offset_at_millis(millis);
    let (year, month, day, hour, minute, second, ms, weekday) = local_parts(millis, offset);
    let day_of_year = days_from_civil(year, month, day) - days_from_civil(year, 1, 1) + 1;
    let dst = tz
        .type_at_seconds(millis.div_euclid(1000))
        .filter(|t| t.is_dst)
        .map_or(0, |_| tz.dst_savings());
    CalendarFields {
        year,
        month,
        day,
        hour,
        minute,
        second,
        millis: ms,
        weekday,
        day_of_year,
        zone_offset: i64::from(offset) * 1000,
        dst_offset: i64::from(dst) * 1000,
    }
}

pub(crate) fn calendar_to_millis(fields: &CalendarFields, tz: &crate::timezone::TimeZoneData) -> i64 {
    local_to_millis(
        fields.year,
        fields.month,
        fields.day,
        fields.hour,
        fields.minute,
        fields.second,
        fields.millis,
        tz,
    )
}

pub(crate) fn calendar_init(
    vm: &mut Vm,
    o: Value,
    year: i64,
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
) -> Result<()> {
    let tz = default_timezone_object(vm)?;
    let data = timezone_for_object(vm, tz);
    let fields = CalendarFields {
        year,
        month: month + 1,
        day,
        hour,
        minute,
        second,
        millis: 0,
        weekday: 0,
        day_of_year: 0,
        zone_offset: 0,
        dst_offset: 0,
    };
    let millis = calendar_to_millis(&fields, &data);
    vm.set(o, "#millis", J(millis))?;
    vm.set(o, "#timezone", tz)?;
    Ok(())
}

fn calendar_set_field(fields: &mut CalendarFields, field: i32, value: i64) {
    match field {
        1 => fields.year = value,
        2 => fields.month = value + 1,
        5 | 6 => {
            if field == 5 {
                fields.day = value;
            } else {
                let start = days_from_civil(fields.year, 1, 1);
                let (year, month, day) = civil_from_days(start + value - 1);
                fields.year = year;
                fields.month = month;
                fields.day = day;
            }
        }
        7 => {
            let current = fields.weekday;
            let delta = (value - current).rem_euclid(7);
            let days = days_from_civil(fields.year, fields.month, fields.day) + delta;
            let (year, month, day) = civil_from_days(days);
            fields.year = year;
            fields.month = month;
            fields.day = day;
        }
        9 => {
            let hour12 = fields.hour % 12;
            fields.hour = if value == 1 { hour12 + 12 } else { hour12 };
        }
        10 => {
            let pm = fields.hour >= 12;
            let hour12 = value.rem_euclid(12);
            fields.hour = if pm { hour12 + 12 } else { hour12 };
        }
        11 => fields.hour = value,
        12 => fields.minute = value,
        13 => fields.second = value,
        14 => fields.millis = value,
        _ => {}
    }
}

pub(crate) fn calendar_add(fields: &mut CalendarFields, field: i32, amount: i64) {
    match field {
        1 => {
            fields.year += amount;
            let max = days_in_month(fields.year, fields.month);
            fields.day = fields.day.clamp(1, max);
        }
        2 => {
            let total = fields.year * 12 + (fields.month - 1) + amount;
            fields.year = total.div_euclid(12);
            fields.month = total.rem_euclid(12) + 1;
            let max = days_in_month(fields.year, fields.month);
            fields.day = fields.day.clamp(1, max);
        }
        5 | 6 | 7 | 10 | 11 | 12 | 13 | 14 => {
            let unit = match field {
                5 | 6 | 7 => 86_400_000,
                10 | 11 => 3_600_000,
                12 => 60_000,
                13 => 1000,
                _ => 1,
            };
            let naive = days_from_civil(fields.year, fields.month, fields.day) * 86_400_000
                + fields.hour * 3_600_000
                + fields.minute * 60_000
                + fields.second * 1000
                + fields.millis
                + amount * unit;
            let days = naive.div_euclid(86_400_000);
            let rem = naive.rem_euclid(86_400_000);
            let (year, month, day) = civil_from_days(days);
            fields.year = year;
            fields.month = month;
            fields.day = day;
            fields.hour = rem / 3_600_000;
            fields.minute = (rem % 3_600_000) / 60_000;
            fields.second = (rem % 60_000) / 1000;
            fields.millis = rem % 1000;
        }
        _ => {}
    }
}

pub(crate) fn calendar_timezone(vm: &mut Vm, cal: Value) -> crate::timezone::TimeZoneData {
    if let Ok(obj) = vm.obj(cal) {
        if let Some(tz) = obj.get("#timezone") {
            if tz != Null {
                return timezone_for_object(vm, tz);
            }
        }
    }
    vm.timezone()
}

pub(crate) fn timezone_for_object(vm: &mut Vm, tz: Value) -> crate::timezone::TimeZoneData {
    if tz != Null {
        if let Ok(obj) = vm.obj(tz) {
            if let Some(id) = obj.get("#id") {
                if id != Null {
                    if let Ok(text) = vm.text(id) {
                        return crate::timezone::for_id(text);
                    }
                }
            }
        }
    }
    vm.timezone()
}

pub(crate) fn timezone_object(vm: &mut Vm, id: &str) -> Result<Value> {
    let data = crate::timezone::for_id(id);
    let canonical = data.id().to_owned();
    let tz = vm.intern("java/util/TimeZone", &canonical)?;
    let value = vm.string(&canonical)?;
    vm.set(tz, "#id", value)?;
    Ok(tz)
}

pub(crate) fn default_timezone_object(vm: &mut Vm) -> Result<Value> {
    let data = vm.timezone();
    let id = data.id().to_owned();
    timezone_object(vm, &id)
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

fn is_throwable_name(name: &str) -> bool {
    name == "java/lang/Throwable"
        || name == "java/lang/Exception"
        || name == "java/lang/RuntimeException"
        || name == "java/lang/Error"
        || name.ends_with("Exception")
        || name.ends_with("Error")
        || matches!(
            name,
            "java/util/NoSuchElementException"
                | "java/util/ConcurrentModificationException"
                | "java/util/InputMismatchException"
                | "java/util/IllegalFormatException"
                | "java/util/ServiceConfigurationError"
                | "java/util/regex/PatternSyntaxException"
                | "java/time/DateTimeException"
                | "java/io/UncheckedIOException"
                | "java/nio/file/InvalidPathException"
                | "java/nio/file/FileSystemAlreadyExistsException"
                | "java/nio/file/FileSystemNotFoundException"
                | "java/nio/file/ProviderNotFoundException"
                | "java/util/concurrent/CompletionException"
                | "java/util/concurrent/ExecutionException"
                | "java/util/concurrent/TimeoutException"
                | "java/util/concurrent/CancellationException"
                | "java/util/concurrent/RejectedExecutionException"
                | "java/util/concurrent/BrokenBarrierException"
                | "java/lang/reflect/InvocationTargetException"
                | "java/lang/reflect/UndeclaredThrowableException"
                | "java/lang/annotation/AnnotationTypeMismatchException"
                | "java/lang/annotation/IncompleteAnnotationException"
                | "java/util/zip/DataFormatException"
        )
}

fn is_runtime_exception_name(name: &str) -> bool {
    matches!(
        name,
        "java/lang/RuntimeException"
            | "java/lang/NullPointerException"
            | "java/lang/IllegalArgumentException"
            | "java/lang/IllegalStateException"
            | "java/lang/IndexOutOfBoundsException"
            | "java/lang/ArrayIndexOutOfBoundsException"
            | "java/lang/StringIndexOutOfBoundsException"
            | "java/lang/ClassCastException"
            | "java/lang/ArithmeticException"
            | "java/lang/NumberFormatException"
            | "java/lang/UnsupportedOperationException"
            | "java/lang/SecurityException"
            | "java/lang/NegativeArraySizeException"
            | "java/lang/ArrayStoreException"
            | "java/lang/EnumConstantNotPresentException"
            | "java/lang/TypeNotPresentException"
            | "java/lang/IllegalMonitorStateException"
            | "java/lang/IllegalThreadStateException"
            | "java/util/NoSuchElementException"
            | "java/util/ConcurrentModificationException"
            | "java/util/InputMismatchException"
            | "java/util/IllegalFormatException"
            | "java/util/FormatFlagsConversionMismatchException"
            | "java/util/UnknownFormatConversionException"
            | "java/util/MissingFormatArgumentException"
            | "java/util/MissingFormatWidthException"
            | "java/util/DuplicateFormatFlagsException"
            | "java/util/IllegalFormatCodePointException"
            | "java/util/IllegalFormatConversionException"
            | "java/util/IllegalFormatFlagsException"
            | "java/util/IllegalFormatPrecisionException"
            | "java/util/IllegalFormatWidthException"
            | "java/util/FormatterClosedException"
            | "java/util/regex/PatternSyntaxException"
            | "java/time/DateTimeException"
            | "java/io/UncheckedIOException"
            | "java/nio/file/InvalidPathException"
            | "java/nio/file/FileSystemAlreadyExistsException"
            | "java/nio/file/FileSystemNotFoundException"
            | "java/nio/file/ProviderNotFoundException"
            | "java/util/concurrent/CompletionException"
            | "java/util/concurrent/RejectedExecutionException"
            | "java/util/concurrent/CancellationException"
            | "java/util/concurrent/atomic/AtomicMoveNotSupportedException"
    )
}

pub fn is_a(name: &str, parent: &str) -> bool {
    if name == "java/lang/reflect/Proxy" {
        return true;
    }
    match parent {
        "java/lang/Number" => matches!(
            name,
            "java/lang/Number"
                | "java/lang/Integer"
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
            "java/lang/String"
                | "java/lang/StringBuilder"
                | "java/lang/StringBuffer"
                | "java/nio/CharBuffer"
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
                | "java/math/RoundingMode"
        ),
        "java/io/Serializable" => {
            name.starts_with('[')
                || matches!(
                    name,
                    "java/lang/String"
                        | "java/lang/Boolean"
                        | "java/lang/Byte"
                        | "java/lang/Short"
                        | "java/lang/Character"
                        | "java/lang/Integer"
                        | "java/lang/Long"
                        | "java/lang/Float"
                        | "java/lang/Double"
                        | "java/lang/Throwable"
                        | "java/lang/Exception"
                        | "java/lang/RuntimeException"
                        | "java/util/Date"
                        | "java/util/Calendar"
                        | "java/util/UUID"
                        | "java/util/Locale"
                        | "java/util/BitSet"
                        | "java/util/ArrayList"
                        | "java/util/HashMap"
                        | "java/util/HashSet"
                        | "java/util/LinkedHashMap"
                        | "java/util/LinkedHashSet"
                        | "java/util/Properties"
                        | "java/util/GregorianCalendar"
                        | "java/time/Duration"
                        | "java/time/Instant"
                        | "java/text/SimpleDateFormat"
                        | "java/text/DecimalFormat"
                        | "java/text/DecimalFormatSymbols"
                        | "java/util/Currency"
                        | "java/util/concurrent/atomic/AtomicIntegerArray"
                        | "java/util/concurrent/atomic/AtomicLongArray"
                        | "java/lang/StringBuilder"
                        | "java/lang/StringBuffer"
                        | "java/net/URL"
                        | "java/net/URI"
                        | "java/math/BigDecimal"
                        | "java/math/BigInteger"
                        | "com/google/gson/internal/LazilyParsedNumber"
                )
        }
        "java/lang/Cloneable" => {
            name.starts_with('[')
                || matches!(
                    name,
                    "java/util/Date"
                        | "java/util/Calendar"
                        | "java/util/GregorianCalendar"
                        | "java/util/Properties"
                        | "java/text/SimpleDateFormat"
                        | "java/text/DecimalFormat"
                        | "java/text/DecimalFormatSymbols"
                        | "java/util/Locale"
                        | "java/util/BitSet"
                        | "java/util/ArrayList"
                        | "java/util/HashMap"
                        | "java/util/HashSet"
                )
        }
        "java/lang/Throwable" => is_throwable_name(name),
        "java/lang/Exception" => {
            is_throwable_name(name)
                && name != "java/lang/Throwable"
                && name != "java/lang/Error"
                && !name.ends_with("Error")
        }
        "java/lang/RuntimeException" => is_runtime_exception_name(name),
        "java/lang/Error" => {
            is_throwable_name(name)
                && name != "java/lang/Throwable"
                && name != "java/lang/Exception"
                && (name.ends_with("Error") || name == "java/lang/Error")
        }
        "java/lang/IndexOutOfBoundsException" => name == "java/lang/ArrayIndexOutOfBoundsException",
        "java/lang/Iterable" if name == "java/util/ServiceLoader" => true,
        "java/lang/Iterable" | "java/lang/Comparable" if name == "java/nio/file/Path" => true,
        "java/lang/Comparable" => matches!(
            name,
            "java/lang/String"
                | "java/lang/Integer"
                | "java/lang/Long"
                | "java/lang/Short"
                | "java/lang/Byte"
                | "java/lang/Character"
                | "java/lang/Boolean"
                | "java/lang/Double"
                | "java/lang/Float"
                | "java/lang/Enum"
                | "java/io/File"
                | "java/nio/ByteBuffer"
                | "java/nio/MappedByteBuffer"
                | "java/nio/file/attribute/FileTime"
                | "java/time/Instant"
                | "java/time/Duration"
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
                | "java/io/ByteArrayInputStream"
                | "java/io/ByteArrayOutputStream"
                | "java/io/FileInputStream"
                | "java/io/FileOutputStream"
                | "java/io/FilterInputStream"
                | "java/io/FilterOutputStream"
                | "java/io/BufferedInputStream"
                | "java/io/BufferedOutputStream"
                | "java/io/DataInputStream"
                | "java/io/DataOutputStream"
                | "java/io/Reader"
                | "java/io/Writer"
                | "java/io/InputStreamReader"
                | "java/io/OutputStreamWriter"
                | "java/io/FileReader"
                | "java/io/FileWriter"
                | "java/io/BufferedReader"
                | "java/io/BufferedWriter"
                | "java/io/PrintWriter"
                | "java/io/PrintStream"
                | "java/nio/file/DirectoryStream"
                | "java/util/stream/Stream"
        ),
        "java/io/InputStream" => matches!(
            name,
            "java/io/InputStream"
                | "java/io/ByteArrayInputStream"
                | "java/io/FileInputStream"
                | "java/io/FilterInputStream"
                | "java/io/BufferedInputStream"
                | "java/io/DataInputStream"
                | "java/io/InflaterInputStream"
                | "java/util/zip/GZIPInputStream"
                | "java/util/zip/ZipInputStream"
        ),
        "java/io/OutputStream" => matches!(
            name,
            "java/io/OutputStream"
                | "java/io/ByteArrayOutputStream"
                | "java/io/FileOutputStream"
                | "java/io/FilterOutputStream"
                | "java/io/BufferedOutputStream"
                | "java/io/DataOutputStream"
                | "java/io/PrintStream"
                | "java/io/DeflaterOutputStream"
                | "java/util/zip/GZIPOutputStream"
                | "java/util/zip/ZipOutputStream"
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
            "java/io/Writer"
                | "java/io/BufferedWriter"
                | "java/io/StringWriter"
                | "java/io/OutputStreamWriter"
                | "java/io/FileWriter"
                | "java/io/PrintWriter"
        ),
        "java/io/Reader" => matches!(
            name,
            "java/io/Reader"
                | "java/io/BufferedReader"
                | "java/io/StringReader"
                | "java/io/InputStreamReader"
                | "java/io/FileReader"
        ),
        "java/io/Flushable" => matches!(
            name,
            "java/io/Writer"
                | "java/io/BufferedWriter"
                | "java/io/StringWriter"
                | "java/io/OutputStreamWriter"
                | "java/io/FileWriter"
                | "java/io/PrintWriter"
                | "java/io/PrintStream"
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
            name == "java/lang/Iterable"
                || name == "java/util/Collection"
                || is_a(name, "java/util/List")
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
            "java/util/List"
                | "java/util/ArrayList"
                | "java/util/AbstractList"
                | "java/util/Vector"
                | "java/util/Stack"
                | "java/util/LinkedList"
                | "com/google/common/collect/ImmutableList"
                | "net/minecraft/core/NonNullList"
                | "java/util/Arrays$ArrayList"
                | "java/util/ImmutableCollections$ListN"
                | "java/util/ImmutableCollections$List12"
        ),
        "java/util/Set" => matches!(
            name,
            "java/util/Set"
                | "java/util/HashSet"
                | "java/util/LinkedHashSet"
                | "java/util/TreeSet"
                | "java/util/EnumSet"
                | "com/google/common/collect/ImmutableSet"
                | "java/util/concurrent/ConcurrentHashMap$KeySetView"
                | "java/util/ImmutableCollections$SetN"
                | "java/util/ImmutableCollections$Set12"
        ),
        "java/util/Map" => matches!(
            name,
            "java/util/Map"
                | "java/util/HashMap"
                | "java/util/LinkedHashMap"
                | "java/util/TreeMap"
                | "java/util/Hashtable"
                | "java/util/Properties"
                | "java/util/EnumMap"
                | "java/util/IdentityHashMap"
                | "java/util/WeakHashMap"
                | "java/util/concurrent/ConcurrentHashMap"
                | "java/util/concurrent/ConcurrentMap"
                | "java/util/SortedMap"
                | "java/util/NavigableMap"
                | "com/google/common/collect/HashBiMap"
                | "com/google/common/collect/BiMap"
                | "java/util/ImmutableCollections$MapN"
                | "java/util/ImmutableCollections$Map1"
        ),
        "java/util/Map$Entry" => matches!(name, "java/util/Map$Entry" | "java/util/AbstractMap$SimpleEntry" | "java/util/AbstractMap$SimpleImmutableEntry"),
        "java/lang/reflect/Member" => matches!(name, "java/lang/reflect/Method" | "java/lang/reflect/Constructor" | "java/lang/reflect/Field"),
        "java/lang/reflect/AnnotatedElement" => matches!(name, "java/lang/Class" | "java/lang/reflect/Method" | "java/lang/reflect/Constructor" | "java/lang/reflect/Field"),
        "java/lang/reflect/GenericDeclaration" => matches!(name, "java/lang/Class" | "java/lang/reflect/Method" | "java/lang/reflect/Constructor"),
        "[Ljava/lang/Object;" => name.starts_with("[L") || name.starts_with("[["),
        "java/util/Calendar" => matches!(name, "java/util/Calendar" | "java/util/GregorianCalendar"),
        "java/util/Hashtable" | "java/util/Dictionary" => matches!(name, "java/util/Hashtable" | "java/util/Properties"),
        "java/util/Enumeration" => matches!(name, "java/util/Enumeration" | "java/util/StringTokenizer"),
        "java/util/Random" => matches!(name, "java/util/Random" | "java/security/SecureRandom"),
        "java/util/zip/Checksum" => matches!(name, "java/util/zip/Checksum" | "java/util/zip/CRC32" | "java/util/zip/Adler32"),
        "java/util/zip/Deflater" => name == "java/util/zip/Deflater",
        "java/util/zip/Inflater" => name == "java/util/zip/Inflater",
        "java/util/zip/ZipEntry" => name == "java/util/zip/ZipEntry",
        "java/util/zip/ZipFile" => name == "java/util/zip/ZipFile",
        "java/util/concurrent/Executor" => matches!(name, "java/util/concurrent/Executor" | "java/util/concurrent/ExecutorService"),
        "java/util/concurrent/ExecutorService" => name == "java/util/concurrent/ExecutorService",
        "java/util/concurrent/Future" => name == "java/util/concurrent/CompletableFuture",
        "java/util/concurrent/CompletionStage" => name == "java/util/concurrent/CompletableFuture",
        "java/text/DateFormat" => matches!(name, "java/text/DateFormat" | "java/text/SimpleDateFormat"),
        "java/text/DateFormatSymbols" => name == "java/text/DateFormatSymbols",
        "java/text/ParsePosition" => name == "java/text/ParsePosition",
        "java/text/FieldPosition" => name == "java/text/FieldPosition",
        "java/text/NumberFormat" => matches!(name, "java/text/NumberFormat" | "java/text/DecimalFormat"),
        "java/text/Format" => matches!(name, "java/text/Format" | "java/text/DateFormat" | "java/text/SimpleDateFormat" | "java/text/NumberFormat" | "java/text/DecimalFormat"),
        "java/lang/reflect/InvocationHandler" => name == "java/lang/reflect/InvocationHandler",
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

fn is_boxed_class(class: &str) -> bool {
    matches!(
        class,
        "java/lang/Boolean"
            | "java/lang/Byte"
            | "java/lang/Short"
            | "java/lang/Character"
            | "java/lang/Integer"
            | "java/lang/Long"
            | "java/lang/Float"
            | "java/lang/Double"
    )
}

pub(crate) fn java_string_hash(text: &str) -> i32 {
    let mut hash: i32 = 0;
    for unit in text.encode_utf16() {
        hash = hash.wrapping_mul(31).wrapping_add(i32::from(unit));
    }
    hash
}

fn java_string_compare(left: &str, right: &str) -> i32 {
    let mut a = left.encode_utf16();
    let mut b = right.encode_utf16();
    loop {
        match (a.next(), b.next()) {
            (Some(x), Some(y)) if x == y => {}
            (Some(x), Some(y)) => return i32::from(x) - i32::from(y),
            (Some(_), None) => return 1 + a.count() as i32,
            (None, Some(_)) => return -(1 + b.count() as i32),
            (None, None) => return 0,
        }
    }
}

fn java_double_bits(value: f64) -> u64 {
    if value.is_nan() {
        0x7ff8_0000_0000_0000
    } else {
        value.to_bits()
    }
}

fn java_float_bits(value: f32) -> u32 {
    if value.is_nan() {
        0x7fc0_0000
    } else {
        value.to_bits()
    }
}

fn java_next_after_f64(x: f64, y: f64) -> f64 {
    if x.is_nan() || y.is_nan() {
        return f64::NAN;
    }
    if x == y {
        return y;
    }
    if x == 0.0 {
        return if y > 0.0 { f64::from_bits(1) } else { -f64::from_bits(1) };
    }
    let bits = x.to_bits();
    let next = if (x > 0.0) == (y > x) { bits + 1 } else { bits - 1 };
    f64::from_bits(next)
}

fn java_next_after_f32(x: f32, y: f32) -> f32 {
    if x.is_nan() || y.is_nan() {
        return f32::NAN;
    }
    if x == y {
        return y;
    }
    if x == 0.0 {
        return if y > 0.0 { f32::from_bits(1) } else { -f32::from_bits(1) };
    }
    let bits = x.to_bits();
    let next = if (x > 0.0) == (y > x) { bits + 1 } else { bits - 1 };
    f32::from_bits(next)
}

fn java_double_compare(left: f64, right: f64) -> i32 {
    if left < right {
        return -1;
    }
    if left > right {
        return 1;
    }
    let a = java_double_bits(left);
    let b = java_double_bits(right);
    if a == b {
        0
    } else if a < b {
        -1
    } else {
        1
    }
}

fn java_float_compare(left: f32, right: f32) -> i32 {
    if left < right {
        return -1;
    }
    if left > right {
        return 1;
    }
    let a = java_float_bits(left);
    let b = java_float_bits(right);
    if a == b {
        0
    } else if a < b {
        -1
    } else {
        1
    }
}

fn unbox_primitive(vm: &Vm, value: Value) -> Result<Value> {
    if let Ref(_) = value
        && let Ok(obj) = vm.obj(value)
        && let Some(inner) = obj.get("#value")
        && !matches!(inner, Ref(_))
    {
        return Ok(inner);
    }
    Ok(value)
}

fn value_int(vm: &Vm, value: Value) -> Result<i32> {
    unbox_primitive(vm, value)?.int()
}

fn value_long(vm: &Vm, value: Value) -> Result<i64> {
    unbox_primitive(vm, value)?.long()
}

fn value_double(vm: &Vm, value: Value) -> Result<f64> {
    unbox_primitive(vm, value)?.double()
}

fn value_bool(vm: &Vm, value: Value) -> Result<bool> {
    unbox_primitive(vm, value)?.boolean()
}

fn boxed_equals(vm: &Vm, class: &str, left: Value, right: Value) -> Result<bool> {
    Ok(match class {
        "java/lang/Boolean" => left.boolean()? == right.boolean()?,
        "java/lang/Character" | "java/lang/Integer" | "java/lang/Short" | "java/lang/Byte" => {
            left.int()? == right.int()?
        }
        "java/lang/Long" => left.long()? == right.long()?,
        "java/lang/Float" => java_float_bits(left.float()?) == java_float_bits(right.float()?),
        "java/lang/Double" => java_double_bits(left.double()?) == java_double_bits(right.double()?),
        _ => {
            let _ = vm;
            false
        }
    })
}

pub(crate) fn equals_value(vm: &mut Vm, h: &mut dyn Bindings, left: Value, right: Value) -> Result<bool> {
    if left == right {
        return Ok(true);
    }
    if left == Null || right == Null {
        return Ok(false);
    }
    if !matches!((left, right), (Ref(_), Ref(_))) {
        return Ok(match (left, right) {
            (I(a), I(b)) => a == b,
            (J(a), J(b)) => a == b,
            (F(a), F(b)) => java_float_bits(a) == java_float_bits(b),
            (D(a), D(b)) => java_double_bits(a) == java_double_bits(b),
            _ => false,
        });
    }
    let left_class = vm.kind(left)?.to_owned();
    let right_class = vm.kind(right)?.to_owned();
    if left_class == "java/lang/String" && right_class == "java/lang/String" {
        return Ok(vm.text(left)? == vm.text(right)?);
    }
    if left_class.starts_with('[') || right_class.starts_with('[') {
        return Ok(false);
    }
    if is_boxed_class(&left_class) && left_class == right_class {
        let a = vm.obj(left)?.get("#value").unwrap_or(Null);
        let b = vm.obj(right)?.get("#value").unwrap_or(Null);
        return boxed_equals(vm, &left_class, a, b);
    }
    if left_class == "java/util/Date" && right_class == "java/util/Date" {
        let a = vm.obj(left)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
        let b = vm.obj(right)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
        return Ok(a == b);
    }
    if left_class == "java/util/Calendar" && right_class == "java/util/Calendar" {
        let a = vm.obj(left)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
        let b = vm.obj(right)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
        return Ok(a == b);
    }
    if matches!(
        left_class.as_str(),
        "java/util/UUID" | "java/lang/Class" | "java/util/Locale" | "java/net/URI" | "java/net/URL"
    ) && left_class == right_class
    {
        return Ok(vm.display(left)? == vm.display(right)?);
    }
    let method = Method::new(&left_class, "equals", "(Ljava/lang/Object;)Z");
    match vm.call(h, left, &method, &[right]) {
        Ok(I(value)) => Ok(value != 0),
        Ok(_) => Ok(false),
        Err(err)
            if err.exception.is_none() && err.to_string().starts_with("unbound ") =>
        {
            Ok(vm.obj(left)?.get("#value").is_some()
                && vm.obj(left)?.get("#value") == vm.obj(right)?.get("#value"))
        }
        Err(err) => Err(err),
    }
}

pub(crate) fn hash_value(vm: &mut Vm, h: &mut dyn Bindings, value: Value) -> Result<i32> {
    match value {
        Null => Ok(0),
        I(v) => Ok(v),
        J(v) => Ok((v ^ (v >> 32)) as i32),
        F(v) => Ok(java_float_bits(v) as i32),
        D(v) => {
            let bits = java_double_bits(v);
            Ok((bits ^ (bits >> 32)) as i32)
        }
        Void => Ok(0),
        Ref(_) => {
            let class = vm.kind(value)?.to_owned();
            if class == "java/lang/String" {
                return Ok(java_string_hash(vm.text(value)?));
            }
            if is_boxed_class(&class) {
                let inner = vm.obj(value)?.get("#value").unwrap_or(Null);
                return Ok(match class.as_str() {
                    "java/lang/Boolean" => {
                        if inner.boolean()? { 1231 } else { 1237 }
                    }
                    "java/lang/Character" | "java/lang/Integer" | "java/lang/Short" | "java/lang/Byte" => {
                        inner.int()?
                    }
                    "java/lang/Long" => {
                        let v = inner.long()?;
                        (v ^ (v >> 32)) as i32
                    }
                    "java/lang/Float" => java_float_bits(inner.float()?) as i32,
                    "java/lang/Double" => {
                        let bits = java_double_bits(inner.double()?);
                        (bits ^ (bits >> 32)) as i32
                    }
                    _ => 0,
                });
            }
            if class.starts_with('[') {
                return vm.identity_hash(value);
            }
            let method = Method::new(&class, "hashCode", "()I");
            match vm.call(h, value, &method, &[]) {
                Ok(I(v)) => Ok(v),
                Ok(_) => vm.identity_hash(value),
                Err(err)
                    if err.exception.is_none() && err.to_string().starts_with("unbound ") =>
                {
                    vm.identity_hash(value)
                }
                Err(err) => Err(err),
            }
        }
    }
}

pub(crate) fn compare_values(vm: &mut Vm, h: &mut dyn Bindings, left: Value, right: Value) -> Result<i32> {
    if left == right {
        return Ok(0);
    }
    if left == Null {
        return Ok(-1);
    }
    if right == Null {
        return Ok(1);
    }
    let a = unbox_primitive(vm, left)?;
    let b = unbox_primitive(vm, right)?;
    match (a, b) {
        (I(x), I(y)) => return Ok(x.cmp(&y) as i32),
        (J(x), J(y)) => return Ok(x.cmp(&y) as i32),
        (F(x), F(y)) => return Ok(java_float_compare(x, y)),
        (D(x), D(y)) => return Ok(java_double_compare(x, y)),
        (I(x), J(y)) => return Ok(i64::from(x).cmp(&y) as i32),
        (J(x), I(y)) => return Ok(x.cmp(&i64::from(y)) as i32),
        (I(x), F(y)) => return Ok(java_float_compare(x as f32, y)),
        (F(x), I(y)) => return Ok(java_float_compare(x, y as f32)),
        (I(x), D(y)) => return Ok(java_double_compare(f64::from(x), y)),
        (D(x), I(y)) => return Ok(java_double_compare(x, f64::from(y))),
        (J(x), F(y)) => return Ok(java_float_compare(x as f32, y)),
        (F(x), J(y)) => return Ok(java_float_compare(x, y as f32)),
        (J(x), D(y)) => return Ok(java_double_compare(x as f64, y)),
        (D(x), J(y)) => return Ok(java_double_compare(x, y as f64)),
        (F(x), D(y)) => return Ok(java_double_compare(f64::from(x), y)),
        (D(x), F(y)) => return Ok(java_double_compare(x, f64::from(y))),
        _ => {}
    }
    let left_class = vm.kind(left).ok().map(str::to_owned);
    let right_class = vm.kind(right).ok().map(str::to_owned);
    if left_class.as_deref() == Some("java/lang/String")
        && right_class.as_deref() == Some("java/lang/String")
    {
        return Ok(java_string_compare(vm.text(left)?, vm.text(right)?));
    }
    if left_class.as_deref() == Some("java/util/Date")
        && right_class.as_deref() == Some("java/util/Date")
    {
        let a = vm.obj(left)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
        let b = vm.obj(right)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
        return Ok(a.cmp(&b) as i32);
    }
    if left_class.as_deref() == Some("java/util/Calendar")
        && right_class.as_deref() == Some("java/util/Calendar")
    {
        let a = vm.obj(left)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
        let b = vm.obj(right)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
        return Ok(a.cmp(&b) as i32);
    }
    if left_class.as_deref() == Some("java/time/Instant")
        && right_class.as_deref() == Some("java/time/Instant")
    {
        let a = (
            vm.obj(left)?.get("#seconds").map_or(0, |v| v.long().unwrap_or(0)),
            vm.obj(left)?.get("#nanos").map_or(0, |v| v.int().unwrap_or(0)),
        );
        let b = (
            vm.obj(right)?.get("#seconds").map_or(0, |v| v.long().unwrap_or(0)),
            vm.obj(right)?.get("#nanos").map_or(0, |v| v.int().unwrap_or(0)),
        );
        return Ok(a.cmp(&b) as i32);
    }
    if left_class.as_deref() == Some("java/time/Duration")
        && right_class.as_deref() == Some("java/time/Duration")
    {
        let a = (
            vm.obj(left)?.get("#seconds").map_or(0, |v| v.long().unwrap_or(0)),
            vm.obj(left)?.get("#nanos").map_or(0, |v| v.int().unwrap_or(0)),
        );
        let b = (
            vm.obj(right)?.get("#seconds").map_or(0, |v| v.long().unwrap_or(0)),
            vm.obj(right)?.get("#nanos").map_or(0, |v| v.int().unwrap_or(0)),
        );
        return Ok(a.cmp(&b) as i32);
    }
    if let Some(class) = left_class.as_deref() {
        if vm.is_assignable(h, class, "java/lang/Enum") {
            let a = vm.obj(left)?.get("#ordinal").unwrap_or(I(0)).int()?;
            let b = vm.obj(right)?.get("#ordinal").unwrap_or(I(0)).int()?;
            return Ok(a.cmp(&b) as i32);
        }
        let other = right_class.as_deref().unwrap_or("java/lang/Object");
        for desc in [format!("(L{other};)I"), "(Ljava/lang/Object;)I".to_owned()] {
            let method = Method::new(class, "compareTo", &desc);
            match vm.call(h, left, &method, &[right]) {
                Ok(I(v)) => return Ok(v),
                Ok(_) => {}
                Err(err)
                    if err.exception.is_none() && err.to_string().starts_with("unbound ") => {}
                Err(err) => return Err(err),
            }
        }
    }
    Ok(vm.display(left)?.cmp(&vm.display(right)?) as i32)
}

fn new_comparator(
    vm: &mut Vm,
    kind: &str,
    delegate: Value,
    key: Value,
    first: Value,
    second: Value,
) -> Result<Value> {
    let comparator = vm.alloc("java/util/Comparator")?;
    let kind_value = vm.string(kind)?;
    vm.set(comparator, "#kind", kind_value)?;
    if delegate != Null {
        vm.set(comparator, "#delegate", delegate)?;
    }
    if key != Null {
        vm.set(comparator, "#key", key)?;
    }
    if first != Null {
        vm.set(comparator, "#first", first)?;
    }
    if second != Null {
        vm.set(comparator, "#second", second)?;
    }
    Ok(comparator)
}

fn natural_comparator(vm: &mut Vm) -> Result<Value> {
    new_comparator(vm, "natural", Null, Null, Null, Null)
}

fn is_comparator_object(vm: &Vm, value: Value) -> bool {
    vm.kind(value).ok() == Some("java/util/Comparator")
}

fn sort_array_range(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    array: Value,
    from: i32,
    to: i32,
    comparator: Value,
) -> Result<()> {
    let len = vm.obj(array)?.elements.len() as i64;
    let from = i64::from(from);
    let to = i64::from(to);
    if from < 0 || to < 0 || from > to || to > len {
        return Err(vm.exception("java/lang/ArrayIndexOutOfBoundsException"));
    }
    let mut values = vm.obj(array)?.elements[from as usize..to as usize].to_vec();
    sort_values(vm, h, &mut values, comparator)?;
    vm.obj_mut(array)?.elements[from as usize..to as usize].copy_from_slice(&values);
    Ok(())
}

fn sort_values(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    values: &mut Vec<Value>,
    comparator: Value,
) -> Result<()> {
    let len = values.len();
    if len < 2 {
        return Ok(());
    }
    let mut buffer = values.clone();
    let mut width = 1usize;
    while width < len {
        let mut left = 0usize;
        while left < len {
            let mid = (left + width).min(len);
            let right = (left + 2 * width).min(len);
            let (mut i, mut j, mut k) = (left, mid, left);
            while i < mid && j < right {
                let order = comparator_compare(vm, h, comparator, values[i], values[j])?;
                if order <= 0 {
                    buffer[k] = values[i];
                    i += 1;
                } else {
                    buffer[k] = values[j];
                    j += 1;
                }
                k += 1;
            }
            while i < mid {
                buffer[k] = values[i];
                i += 1;
                k += 1;
            }
            while j < right {
                buffer[k] = values[j];
                j += 1;
                k += 1;
            }
            left += 2 * width;
        }
        values.copy_from_slice(&buffer);
        width *= 2;
    }
    Ok(())
}

fn comparator_compare(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    comparator: Value,
    left: Value,
    right: Value,
) -> Result<i32> {
    if comparator == Null {
        return compare_values(vm, h, left, right);
    }
    let (kind, delegate, key, first, second, is_lambda, text) = if let Ok(obj) = vm.obj(comparator) {
        let kind = match obj.get("#kind") {
            Some(value) => Some(vm.text(value)?.to_owned()),
            None => None,
        };
        (
            kind,
            obj.get("#delegate").unwrap_or(Null),
            obj.get("#key").unwrap_or(Null),
            obj.get("#first").unwrap_or(Null),
            obj.get("#second").unwrap_or(Null),
            obj.lambda.is_some(),
            obj.text.clone(),
        )
    } else {
        (None, Null, Null, Null, Null, false, String::new())
    };
    if kind.is_none() && text == "natural" {
        return compare_values(vm, h, left, right);
    }
    if kind.is_none() && text == "reverse" {
        return Ok(-compare_values(vm, h, left, right)?);
    }
    if let Some(kind) = kind {
        match kind.as_str() {
            "natural" => return compare_values(vm, h, left, right),
            "reverse" => {
                let inner = if delegate == Null { comparator } else { delegate };
                return Ok(-comparator_compare(vm, h, inner, left, right)?);
            }
            "comparing" => {
                let a = vm.apply(h, key, &[left])?;
                let b = vm.apply(h, key, &[right])?;
                return comparator_compare(vm, h, delegate, a, b);
            }
            "then" => {
                let c = comparator_compare(vm, h, first, left, right)?;
                if c != 0 {
                    return Ok(c);
                }
                return comparator_compare(vm, h, second, left, right);
            }
            "entryKey" | "entryValue" => {
                let index = usize::from(kind == "entryValue");
                let a = vm.obj(left)?.elements.get(index).copied().unwrap_or(Null);
                let b = vm.obj(right)?.elements.get(index).copied().unwrap_or(Null);
                return comparator_compare(vm, h, delegate, a, b);
            }
            "nullsFirst" | "nullsLast" => {
                let first_null = kind == "nullsFirst";
                if left == Null || right == Null {
                    if left == right {
                        return Ok(0);
                    }
                    return Ok(if (left == Null) == first_null { -1 } else { 1 });
                }
                return comparator_compare(vm, h, delegate, left, right);
            }
            _ => {}
        }
    }
    if is_lambda {
        let result = vm.apply(h, comparator, &[left, right])?;
        return value_int(vm, result);
    }
    let class = vm.kind(comparator)?.to_owned();
    let method = Method::new(&class, "compare", "(Ljava/lang/Object;Ljava/lang/Object;)I");
    match vm.call(h, comparator, &method, &[left, right]) {
        Ok(I(v)) => Ok(v),
        Ok(_) => Ok(0),
        Err(err) if err.exception.is_none() && err.to_string().starts_with("unbound ") => {
            compare_values(vm, h, left, right)
        }
        Err(err) => Err(err),
    }
}

pub(crate) fn value_to_string(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    value: Value,
) -> Result<String> {
    if value == Null {
        return Ok("null".into());
    }
    if let Ref(_) = value {
        let class = vm.kind(value)?.to_owned();
        if !vm.classes.contains(&class) {
            if let Ok(text) = vm.display(value) {
                return Ok(text);
            }
        }
        let method = Method::new(&class, "toString", "()Ljava/lang/String;");
        match vm.call(h, value, &method, &[]) {
            Ok(v) if v != Null => return Ok(vm.text(v)?.to_owned()),
            Ok(_) => {}
            Err(err) if err.exception.is_none() && err.to_string().starts_with("unbound ") => {}
            Err(err) => return Err(err),
        }
    }
    vm.display(value)
}

fn now_millis(h: &dyn Bindings) -> i64 {
    if let Some(value) = h.current_time_millis() {
        return value;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    }
    #[cfg(target_arch = "wasm32")]
    {
        0
    }
}

fn nano_time(h: &dyn Bindings) -> i64 {
    if let Some(value) = h.nano_time() {
        return value;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::sync::OnceLock;
        static START: OnceLock<std::time::Instant> = OnceLock::new();
        START.get_or_init(std::time::Instant::now).elapsed().as_nanos() as i64
    }
    #[cfg(target_arch = "wasm32")]
    {
        0
    }
}

fn seed_uniquifier() -> i64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static UNIQUIFIER: AtomicU64 = AtomicU64::new(8_682_522_807_148_012);
    let mut current = UNIQUIFIER.load(Ordering::Relaxed);
    loop {
        let next = current.wrapping_mul(1_181_783_497_276_652_981);
        match UNIQUIFIER.compare_exchange_weak(current, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return current as i64,
            Err(value) => current = value,
        }
    }
}

fn random_next(vm: &mut Vm, o: Value, bits: u32) -> Result<i32> {
    let seed = vm.obj(o)?.get("#seed").unwrap_or(J(0)).long()?;
    let next = seed.wrapping_mul(0x5DEE_CE66_D).wrapping_add(0xB) & ((1i64 << 48) - 1);
    vm.set(o, "#seed", J(next))?;
    Ok((next >> (48 - bits)) as i32)
}

fn random_next_double(vm: &mut Vm, o: Value) -> Result<f64> {
    let high = i64::from(random_next(vm, o, 26)?);
    let low = i64::from(random_next(vm, o, 27)?);
    Ok((((high << 27) + low) as f64) / ((1u64 << 53) as f64))
}

fn random_next_float(vm: &mut Vm, o: Value) -> Result<f32> {
    Ok(random_next(vm, o, 24)? as f32 / ((1u32 << 24) as f32))
}

fn math_random(h: &dyn Bindings) -> f64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEED: AtomicU64 = AtomicU64::new(0);
    const MASK: u64 = (1u64 << 48) - 1;
    let mut seed = SEED.load(Ordering::Relaxed);
    if seed == 0 {
        let init = (now_millis(h) as u64)
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ (nano_time(h) as u64)
            ^ 0x5DEE_CE66_D;
        let init = (init & MASK).max(1);
        let _ = SEED.compare_exchange(0, init, Ordering::Relaxed, Ordering::Relaxed);
        seed = SEED.load(Ordering::Relaxed);
    }
    loop {
        let next = seed.wrapping_mul(0x5DEE_CE66_D).wrapping_add(0xB) & MASK;
        if SEED
            .compare_exchange_weak(seed, next, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
        {
            return (next as f64) / ((1u64 << 48) as f64);
        }
        seed = SEED.load(Ordering::Relaxed);
    }
}

fn java_min_f64(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() || b.is_sign_negative() { -0.0 } else { 0.0 }
    } else if a < b { a } else { b }
}

fn java_max_f64(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_positive() || b.is_sign_positive() { 0.0 } else { -0.0 }
    } else if a > b { a } else { b }
}

fn java_min_f32(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() {
        f32::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() || b.is_sign_negative() { -0.0 } else { 0.0 }
    } else if a < b { a } else { b }
}

fn java_max_f32(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() {
        f32::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_positive() || b.is_sign_positive() { 0.0 } else { -0.0 }
    } else if a > b { a } else { b }
}

fn system_property(key: &str) -> Option<String> {
    let value = match key {
        "os.name" => {
            if cfg!(target_os = "macos") {
                "Mac OS X"
            } else if cfg!(target_os = "windows") {
                "Windows 10"
            } else if cfg!(target_os = "ios") {
                "iOS"
            } else {
                "Linux"
            }
        }
        "os.arch" => match std::env::consts::ARCH {
            "x86_64" => "amd64",
            "aarch64" => "aarch64",
            "x86" => "x86",
            other => other,
        },
        "os.version" => "14.0",
        "java.version" | "java.runtime.version" | "java.vm.version" => "21.0.0",
        "java.specification.version" | "java.vm.specification.version" => "21",
        "java.class.version" => "65.0",
        "java.vendor" | "java.vm.vendor" | "java.vm.name" | "java.runtime.name" => "NCLR",
        "java.specification.name" => "Java Platform API Specification",
        "java.specification.vendor" => "Oracle Corporation",
        "java.vendor.url" => "https://nclr.invalid/",
        "java.home" => "/",
        "java.io.tmpdir" => "/tmp",
        "user.dir" => "/",
        "user.home" => "/",
        "user.name" => "guest",
        "file.separator" => "/",
        "path.separator" => ":",
        "line.separator" => "\n",
        "file.encoding" | "native.encoding" | "sun.jnu.encoding" => "UTF-8",
        "java.awt.headless" => "true",
        "java.library.path" | "java.class.path" => "",
        "sun.arch.data.model" => "64",
        "java.vm.specification.name" => "Java Virtual Machine Specification",
        "java.vm.specification.vendor" => "Oracle Corporation",
        "java.vm.info" => "mixed mode, sharing",
        "java.io.tmpdir" => "/tmp",
        _ => return None,
    };
    Some(value.to_owned())
}

fn system_properties_object(vm: &mut Vm) -> Result<Value> {
    let field = Method::new("java/lang/System", "#properties", "Ljava/util/Properties;");
    if let Some(value) = vm.statics.get(&field).copied() {
        return Ok(value);
    }
    let props = vm.alloc("java/util/Properties")?;
    let keys = [
        "os.name",
        "os.arch",
        "os.version",
        "java.version",
        "java.runtime.version",
        "java.vm.version",
        "java.specification.version",
        "java.vm.specification.version",
        "java.class.version",
        "java.vendor",
        "java.vm.vendor",
        "java.vm.name",
        "java.runtime.name",
        "java.specification.name",
        "java.specification.vendor",
        "java.vendor.url",
        "java.home",
        "java.io.tmpdir",
        "user.dir",
        "user.home",
        "user.name",
        "file.separator",
        "path.separator",
        "line.separator",
        "file.encoding",
        "native.encoding",
        "sun.jnu.encoding",
        "java.awt.headless",
        "java.library.path",
        "java.class.path",
        "sun.arch.data.model",
        "java.vm.specification.name",
        "java.vm.specification.vendor",
        "java.vm.info",
    ];
    let mut elements = Vec::new();
    for key in keys {
        if let Some(value) = system_property(key) {
            let key_value = vm.string(key)?;
            let value_value = vm.string(&value)?;
            elements.extend([key_value, value_value]);
        }
    }
    vm.obj_mut(props)?.elements = elements;
    vm.statics.insert(field, props);
    Ok(props)
}

fn system_property_lookup(vm: &Vm, key: &str) -> Option<String> {
    let field = Method::new("java/lang/System", "#properties", "Ljava/util/Properties;");
    let props = vm.statics.get(&field).copied()?;
    let elements = vm.obj(props).ok()?.elements.clone();
    for pair in elements.chunks_exact(2) {
        if vm.text(pair[0]).ok() == Some(key) {
            return vm.text(pair[1]).ok().map(str::to_owned);
        }
    }
    None
}

fn parse_int_radix(vm: &mut Vm, text: &str, radix: u32) -> Result<i32> {
    if !(2..=36).contains(&radix) {
        return Err(vm.exception("java/lang/NumberFormatException"));
    }
    let text = text.trim();
    let (negative, digits) = if let Some(rest) = text.strip_prefix('-') {
        (true, rest)
    } else if let Some(rest) = text.strip_prefix('+') {
        (false, rest)
    } else {
        (false, text)
    };
    if digits.is_empty() {
        return Err(vm.exception("java/lang/NumberFormatException"));
    }
    let value = i128::from_str_radix(digits, radix)
        .map_err(|_| vm.exception("java/lang/NumberFormatException"))?;
    let value = if negative { -value } else { value };
    i32::try_from(value).map_err(|_| vm.exception("java/lang/NumberFormatException"))
}

fn parse_long_radix(vm: &mut Vm, text: &str, radix: u32) -> Result<i64> {
    if !(2..=36).contains(&radix) {
        return Err(vm.exception("java/lang/NumberFormatException"));
    }
    let text = text.trim();
    let (negative, digits) = if let Some(rest) = text.strip_prefix('-') {
        (true, rest)
    } else if let Some(rest) = text.strip_prefix('+') {
        (false, rest)
    } else {
        (false, text)
    };
    if digits.is_empty() {
        return Err(vm.exception("java/lang/NumberFormatException"));
    }
    let value = i128::from_str_radix(digits, radix)
        .map_err(|_| vm.exception("java/lang/NumberFormatException"))?;
    let value = if negative { -value } else { value };
    i64::try_from(value).map_err(|_| vm.exception("java/lang/NumberFormatException"))
}

fn parse_unsigned_int(vm: &mut Vm, text: &str, radix: u32) -> Result<i32> {
    if !(2..=36).contains(&radix) {
        return Err(vm.exception("java/lang/NumberFormatException"));
    }
    let text = text.trim().trim_start_matches('+');
    let value = u128::from_str_radix(text, radix)
        .map_err(|_| vm.exception("java/lang/NumberFormatException"))?;
    let value = u32::try_from(value).map_err(|_| vm.exception("java/lang/NumberFormatException"))?;
    Ok(value as i32)
}

fn parse_unsigned_long(vm: &mut Vm, text: &str, radix: u32) -> Result<i64> {
    if !(2..=36).contains(&radix) {
        return Err(vm.exception("java/lang/NumberFormatException"));
    }
    let text = text.trim().trim_start_matches('+');
    let value = u128::from_str_radix(text, radix)
        .map_err(|_| vm.exception("java/lang/NumberFormatException"))?;
    let value = u64::try_from(value).map_err(|_| vm.exception("java/lang/NumberFormatException"))?;
    Ok(value as i64)
}

fn radix_string(value: i64, radix: u32) -> String {
    if radix == 10 {
        return value.to_string();
    }
    if value < 0 {
        format!("-{}", radix_string_unsigned(value.unsigned_abs(), radix))
    } else {
        radix_string_unsigned(value as u64, radix)
    }
}

fn radix_string_unsigned(value: u64, radix: u32) -> String {
    if value == 0 {
        return "0".into();
    }
    let digits = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    let mut value = value;
    while value > 0 {
        out.push(digits[(value % u64::from(radix)) as usize] as char);
        value /= u64::from(radix);
    }
    out.iter().rev().collect()
}

fn format_signed(value: i64, flags: &str) -> String {
    let mut digits = value.unsigned_abs().to_string();
    if flags.contains(',') {
        let mut grouped = String::new();
        for (index, c) in digits.chars().rev().enumerate() {
            if index > 0 && index % 3 == 0 {
                grouped.push(',');
            }
            grouped.push(c);
        }
        digits = grouped.chars().rev().collect();
    }
    if value < 0 {
        if flags.contains('(') {
            format!("({digits})")
        } else {
            format!("-{digits}")
        }
    } else if flags.contains('+') {
        format!("+{digits}")
    } else if flags.contains(' ') {
        format!(" {digits}")
    } else {
        digits
    }
}

fn format_java(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    template: &str,
    values: &[Value],
) -> Result<String> {
    let chars: Vec<char> = template.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    let mut next_arg = 0usize;
    let mut last_arg: Option<usize> = None;
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        if c != '%' {
            out.push(c);
            continue;
        }
        if i >= chars.len() {
            out.push('%');
            break;
        }
        if chars[i] == '%' {
            out.push('%');
            i += 1;
            continue;
        }
        if chars[i] == 'n' {
            out.push('\n');
            i += 1;
            continue;
        }
        let mut explicit: Option<usize> = None;
        let start = i;
        while i < chars.len() && chars[i].is_ascii_digit() {
            i += 1;
        }
        if i < chars.len() && chars[i] == '$' && i > start {
            let index: usize = chars[start..i]
                .iter()
                .collect::<String>()
                .parse()
                .unwrap_or(1);
            explicit = Some(index.saturating_sub(1));
            i += 1;
        } else {
            i = start;
        }
        if i < chars.len() && chars[i] == '<' {
            explicit = last_arg;
            i += 1;
        }
        let mut flags = String::new();
        while i < chars.len() && "-+ 0,(#".contains(chars[i]) {
            flags.push(chars[i]);
            i += 1;
        }
        let wstart = i;
        while i < chars.len() && chars[i].is_ascii_digit() {
            i += 1;
        }
        let width: Option<usize> = if i > wstart {
            chars[wstart..i].iter().collect::<String>().parse().ok()
        } else {
            None
        };
        let mut precision: Option<usize> = None;
        if i < chars.len() && chars[i] == '.' {
            i += 1;
            let pstart = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            precision = chars[pstart..i].iter().collect::<String>().parse().ok();
        }
        if i >= chars.len() {
            break;
        }
        let conv = chars[i];
        i += 1;
        let arg_index = explicit.unwrap_or_else(|| {
            let index = next_arg;
            next_arg += 1;
            index
        });
        last_arg = Some(arg_index);
        let value = values.get(arg_index).copied().unwrap_or(Null);
        let mut text = match conv {
            's' | 'S' => {
                let mut s = vm.display(value)?;
                if let Some(p) = precision {
                    s = s.chars().take(p).collect();
                }
                if conv == 'S' {
                    s = s.to_uppercase();
                }
                s
            }
            'b' | 'B' => {
                let boolean = if value == Null {
                    false
                } else if vm.kind(value).ok() == Some("java/lang/Boolean") {
                    value_bool(vm, value)?
                } else {
                    true
                };
                let s = if boolean { "true" } else { "false" }.to_owned();
                if conv == 'B' { s.to_uppercase() } else { s }
            }
            'c' | 'C' => {
                let code = value_int(vm, value).unwrap_or(0) as u32;
                let s = char::from_u32(code)
                    .map(|c| c.to_string())
                    .unwrap_or_default();
                if conv == 'C' { s.to_uppercase() } else { s }
            }
            'd' => match unbox_primitive(vm, value)? {
                J(v) => format_signed(v, &flags),
                I(v) => format_signed(i64::from(v), &flags),
                _ => "0".into(),
            },
            'x' | 'X' | 'o' => match unbox_primitive(vm, value)? {
                J(v) => match conv {
                    'o' => format!("{:o}", v as u64),
                    'X' => format!("{:X}", v as u64),
                    _ => format!("{:x}", v as u64),
                },
                I(v) => match conv {
                    'o' => format!("{:o}", v as u32),
                    'X' => format!("{:X}", v as u32),
                    _ => format!("{:x}", v as u32),
                },
                _ => "0".into(),
            },
            'f' | 'F' | 'e' | 'E' | 'g' | 'G' => {
                let v = value_double(vm, value).unwrap_or(0.0);
                let p = precision.unwrap_or(6);
                let s = if v.is_nan() {
                    "NaN".into()
                } else if v.is_infinite() {
                    if v.is_sign_negative() {
                        "-Infinity".into()
                    } else {
                        "Infinity".into()
                    }
                } else {
                    match conv {
                        'e' | 'E' => {
                            let raw = format!("{:.*e}", p, v);
                            let (mantissa, exponent) = raw.split_once('e').unwrap_or((&raw, "0"));
                            let exp: i32 = exponent.parse().unwrap_or(0);
                            let s = format!(
                                "{mantissa}e{}{:02}",
                                if exp < 0 { '-' } else { '+' },
                                exp.abs()
                            );
                            if conv == 'E' { s.to_uppercase() } else { s }
                        }
                        'g' | 'G' => {
                            let abs = v.abs();
                            if abs != 0.0 && (abs < 1e-4 || abs >= 10f64.powi(p as i32)) {
                                format!("{:.*e}", p.saturating_sub(1), v)
                            } else {
                                format!("{:.*}", p, v)
                            }
                        }
                        _ => format!("{:.*}", p, v),
                    }
                };
                if flags.contains('+') && v >= 0.0 && !v.is_nan() {
                    format!("+{s}")
                } else {
                    s
                }
            }
            'h' | 'H' => {
                let hash = hash_value(vm, h, value)?;
                let s = format!("{:x}", hash as u32);
                if conv == 'H' { s.to_uppercase() } else { s }
            }
            _ => vm.display(value)?,
        };
        if let Some(w) = width {
            let len = text.chars().count();
            if len < w {
                let pad = w - len;
                if flags.contains('-') {
                    text.push_str(&" ".repeat(pad));
                } else if flags.contains('0')
                    && matches!(conv, 'd' | 'x' | 'X' | 'o' | 'f' | 'F' | 'e' | 'E' | 'g' | 'G')
                {
                    let (sign, rest) = if text.starts_with('-') || text.starts_with('+') {
                        text.split_at(1)
                    } else {
                        ("", text.as_str())
                    };
                    text = format!("{sign}{}{rest}", "0".repeat(pad));
                } else {
                    text = format!("{}{text}", " ".repeat(pad));
                }
            }
        }
        out.push_str(&text);
        if out.len() > 65536 {
            return Err("format size".into());
        }
    }
    Ok(out)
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
fn buffered_reader_read(
    vm: &mut Vm,
    o: Value,
    buffer: Option<Value>,
    off: i32,
    len: i32,
) -> Result<i32> {
    if let Some(buffer) = buffer {
        if off < 0 || len < 0 {
            return Err(vm.exception("java/lang/IndexOutOfBoundsException"));
        }
        let start = off as usize;
        let elements_len = vm.obj(buffer)?.elements.len();
        if start > elements_len || (len as usize) > elements_len - start {
            return Err(vm.exception("java/lang/IndexOutOfBoundsException"));
        }
        if len == 0 {
            return Ok(0);
        }
    }
    let text = reader_text(vm, o)?;
    let pos = vm.obj(o)?.get("#pos").unwrap_or(I(0)).int()?.max(0) as usize;
    let rest = text.get(pos..).unwrap_or("");
    if rest.is_empty() {
        return Ok(-1);
    }
    if let Some(buffer) = buffer {
        let start = off as usize;
        let mut elements = vm.obj(buffer)?.elements.clone();
        let mut written = 0usize;
        let mut bytes = 0usize;
        for c in rest.chars().take(len as usize) {
            elements[start + written] = I(c as i32);
            written += 1;
            bytes += c.len_utf8();
        }
        vm.obj_mut(buffer)?.elements = elements;
        vm.set(o, "#pos", I((pos + bytes) as i32))?;
        Ok(written as i32)
    } else {
        let c = rest.chars().next().ok_or_else(|| vm.exception("java/io/IOException"))?;
        vm.set(o, "#pos", I((pos + c.len_utf8()) as i32))?;
        Ok(c as i32)
    }
}

fn reader_remaining_text(vm: &mut Vm, h: &mut dyn Bindings, reader: Value) -> Result<String> {
    let kind = vm.kind(reader)?.to_owned();
    if is_a(&kind, "java/io/Reader") {
        if vm.obj(reader)?.get("#content").is_some() || vm.obj(reader)?.get("#pos").is_some() {
            let text = reader_text(vm, reader)?;
            let pos = vm.obj(reader)?.get("#pos").unwrap_or(I(0)).int()?.max(0) as usize;
            let pos = pos.min(text.len());
            let remaining = text.get(pos..).unwrap_or("").to_owned();
            vm.set(reader, "#pos", I(text.len() as i32))?;
            return Ok(remaining);
        }
        let mut out = String::new();
        loop {
            let value = vm.call(h, reader, &Method::new(&kind, "read", "()I"), &[])?;
            let code = value.int().unwrap_or(-1);
            if code < 0 {
                break;
            }
            if let Some(c) = char::from_u32(code as u32) {
                out.push(c);
            }
        }
        return Ok(out);
    }
    let data = stream_bytes(vm, reader)?;
    Ok(String::from_utf8_lossy(&data).into_owned())
}
pub(crate) fn byte_array(vm: &mut Vm, data: &[u8]) -> Result<Value> {
    let values: Vec<Value> = data.iter().map(|b| I(i32::from(*b))).collect();
    vm.sequence("[B", &values)
}
pub(crate) fn bytes_of(vm: &Vm, v: Value) -> Result<Vec<u8>> {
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

fn regex_compile(vm: &mut Vm, pattern: &str, flags: i32) -> Result<crate::regex::Regex> {
    crate::regex::Regex::compile(pattern, flags as u32)
        .map_err(|message| {
            let mut error = vm.exception("java/util/regex/PatternSyntaxException");
            if let Some(exception) = error.exception {
                if let Ok(text) = vm.string(&message) {
                    let _ = vm.set(exception, "#message", text);
                }
            }
            error
        })
}

fn pattern_compile(vm: &mut Vm, regex: Value, flags: i32) -> Result<Value> {
    let text = vm.text(regex)?.to_owned();
    regex_compile(vm, &text, flags)?;
    let pattern = vm.alloc("java/util/regex/Pattern")?;
    let text_value = vm.string(&text)?;
    vm.set(pattern, "#pattern", text_value)?;
    vm.set(pattern, "#flags", I(flags))?;
    Ok(pattern)
}

fn matcher_input(vm: &Vm, value: Value) -> Result<String> {
    if value == Null {
        return Err("null matcher input".into());
    }
    if vm.kind(value).ok() == Some("java/lang/String") {
        return Ok(vm.text(value)?.to_owned());
    }
    if let Ok(obj) = vm.obj(value) {
        if !obj.text.is_empty() {
            return Ok(obj.text.clone());
        }
        if let Some(content) = obj.get("#content") {
            return Ok(vm.text(content)?.to_owned());
        }
    }
    vm.display(value)
}

fn char_slice(input: &str, start: usize, end: usize) -> String {
    input.chars().skip(start).take(end.saturating_sub(start)).collect()
}

fn utf16_offset(input: &str, char_index: usize) -> i32 {
    input
        .chars()
        .take(char_index)
        .map(|c| c.len_utf16())
        .sum::<usize>() as i32
}

fn matcher_set_match(
    vm: &mut Vm,
    matcher: Value,
    input: &str,
    found: &crate::regex::Match,
) -> Result<()> {
    let start = utf16_offset(input, found.start);
    let end = utf16_offset(input, found.end);
    vm.set(matcher, "#start", I(start))?;
    vm.set(matcher, "#end", I(end))?;
    vm.set(matcher, "#char_start", I(found.start as i32))?;
    vm.set(matcher, "#char_end", I(found.end as i32))?;
    vm.set(matcher, "#matched", I(1))?;
    let mut groups = Vec::new();
    let mut starts = Vec::new();
    let mut ends = Vec::new();
    for index in 0..found.groups.len() {
        match found.groups[index] {
            Some((group_start, group_end)) => {
                let text = char_slice(input, group_start, group_end);
                groups.push(vm.string(&text)?);
                starts.push(I(utf16_offset(input, group_start)));
                ends.push(I(utf16_offset(input, group_end)));
            }
            None => {
                groups.push(Null);
                starts.push(I(-1));
                ends.push(I(-1));
            }
        }
    }
    let group0 = groups.first().copied().unwrap_or(Null);
    vm.set(matcher, "#group0", group0)?;
    let groups = vm.sequence("[Ljava/lang/String;", &groups)?;
    vm.set(matcher, "#groups", groups)?;
    let starts = vm.sequence("[I", &starts)?;
    vm.set(matcher, "#group_starts", starts)?;
    let ends = vm.sequence("[I", &ends)?;
    vm.set(matcher, "#group_ends", ends)?;
    Ok(())
}

fn matcher_pattern(vm: &mut Vm, matcher: Value) -> Result<(String, i32)> {
    let pattern = vm.obj(matcher)?.get("#pattern").ok_or("matcher without pattern")?;
    let text = vm.obj(pattern)?.get("#pattern").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
    let flags = vm.obj(pattern)?.get("#flags").map(|v| v.int().unwrap_or(0)).unwrap_or(0);
    Ok((text, flags))
}

fn matcher_match(vm: &mut Vm, matcher: Value, mode: &str) -> Result<bool> {
    let (pattern, flags) = matcher_pattern(vm, matcher)?;
    let regex = regex_compile(vm, &pattern, flags)?;
    let input_value = vm.obj(matcher)?.get("#input").unwrap_or(Null);
    let input = matcher_input(vm, input_value)?;
    let found = match mode {
        "matches" => regex.matches(&input),
        "lookingAt" => regex.looking_at(&input),
        _ => {
            let search = vm.obj(matcher)?.get("#search").map(|v| v.int().unwrap_or(0)).unwrap_or(0).max(0) as usize;
            regex.find(&input, search)
        }
    };
    if let Some(found) = found {
        matcher_set_match(vm, matcher, &input, &found)?;
        let next = if found.end > found.start { found.end } else { found.end + 1 };
        vm.set(matcher, "#search", I(next as i32))?;
        Ok(true)
    } else {
        vm.set(matcher, "#matched", I(0))?;
        Ok(false)
    }
}

fn expand_replacement(
    replacement: &str,
    input: &str,
    found: &crate::regex::Match,
) -> String {
    let chars: Vec<char> = replacement.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if chars[i] == '$' && i + 1 < chars.len() {
            if chars[i + 1] == '{' {
                if let Some(close) = chars[i + 2..].iter().position(|c| *c == '}') {
                    let name: String = chars[i + 2..i + 2 + close].iter().collect();
                    if let Ok(index) = name.parse::<usize>() {
                        if let Some(Some((start, end))) = found.groups.get(index) {
                            out.push_str(&char_slice(input, *start, *end));
                        }
                    }
                    i += close + 3;
                    continue;
                }
            } else if chars[i + 1].is_ascii_digit() {
                let mut digits = String::new();
                let mut j = i + 1;
                while j < chars.len() && chars[j].is_ascii_digit() {
                    digits.push(chars[j]);
                    j += 1;
                }
                if let Ok(index) = digits.parse::<usize>() {
                    if let Some(Some((start, end))) = found.groups.get(index) {
                        out.push_str(&char_slice(input, *start, *end));
                    }
                }
                i = j;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn regex_replace(
    regex: &crate::regex::Regex,
    input: &str,
    replacement: &str,
    first_only: bool,
) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::new();
    let mut last = 0usize;
    let mut search = 0usize;
    while let Some(found) = regex.find(input, search) {
        out.push_str(&chars[last..found.start].iter().collect::<String>());
        out.push_str(&expand_replacement(replacement, input, &found));
        last = found.end;
        if first_only {
            break;
        }
        search = if found.end > found.start { found.end } else { found.end + 1 };
        if search > chars.len() {
            break;
        }
    }
    out.push_str(&chars[last..].iter().collect::<String>());
    out
}

fn regex_split(regex: &crate::regex::Regex, input: &str, limit: i32) -> Vec<String> {
    let chars: Vec<char> = input.chars().collect();
    let mut parts = Vec::new();
    let mut last = 0usize;
    let mut search = 0usize;
    while let Some(found) = regex.find(input, search) {
        if limit > 0 && parts.len() + 1 >= limit as usize {
            break;
        }
        parts.push(chars[last..found.start].iter().collect::<String>());
        last = found.end;
        search = if found.end > found.start { found.end } else { found.end + 1 };
        if search > chars.len() {
            break;
        }
    }
    parts.push(chars[last..].iter().collect::<String>());
    if limit == 0 {
        while parts.len() > 1 && parts.last().is_some_and(|part| part.is_empty()) {
            parts.pop();
        }
    }
    parts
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
pub(crate) fn class_name_to_descriptor(name: &str) -> String {
    match name {
        "boolean" => "Z".into(),
        "byte" => "B".into(),
        "char" => "C".into(),
        "short" => "S".into(),
        "int" => "I".into(),
        "long" => "J".into(),
        "float" => "F".into(),
        "double" => "D".into(),
        "void" => "V".into(),
        _ if name.starts_with('[') => name.to_owned(),
        _ => format!("L{name};"),
    }
}

fn field_object(
    vm: &mut Vm,
    declaring: &str,
    index: usize,
    field_name: &str,
    access: u16,
    descriptor: &str,
) -> Result<Value> {
    let field = vm.alloc("java/lang/reflect/Field")?;
    let text = vm.string(field_name)?;
    vm.set(field, "#name", text)?;
    vm.set(field, "#modifiers", I(i32::from(access)))?;
    let declaring_class = vm.intern("java/lang/Class", declaring)?;
    vm.set(field, "#declaringClass", declaring_class)?;
    let desc = vm.string(descriptor)?;
    vm.set(field, "#descriptor", desc)?;
    let annotations = field_annotations(vm, declaring, index)?;
    vm.set(field, "#annotations", annotations)?;
    if let Some(signature) = vm.classes.field_signature(declaring, index).map(str::to_owned) {
        let signature = vm.string(&signature)?;
        vm.set(field, "#signature", signature)?;
    }
    Ok(field)
}

fn method_object(
    vm: &mut Vm,
    owner: &str,
    name: &str,
    desc: &str,
    access: u16,
    index: usize,
) -> Result<Value> {
    let method = vm.alloc("java/lang/reflect/Method")?;
    let name_value = vm.string(name)?;
    vm.set(method, "#name", name_value)?;
    let desc_value = vm.string(desc)?;
    vm.set(method, "#descriptor", desc_value)?;
    vm.set(method, "#modifiers", I(i32::from(access)))?;
    let declaring = vm.intern("java/lang/Class", owner)?;
    vm.set(method, "#declaringClass", declaring)?;
    let signature = Method::new(owner, name, desc);
    let sig = signature.signature()?;
    let mut params = Vec::new();
    for arg in &sig.args {
        params.push(vm.intern("java/lang/Class", &descriptor_class_name(arg))?);
    }
    let params = vm.sequence("[Ljava/lang/Class;", &params)?;
    vm.set(method, "#parameterTypes", params)?;
    let ret = vm.intern("java/lang/Class", &descriptor_class_name(sig.ret))?;
    vm.set(method, "#returnType", ret)?;
    let annotations = vm
        .classes
        .method_annotations(owner, index)
        .unwrap_or_default()
        .to_vec();
    let annotations = annotation_array(vm, &annotations)?;
    vm.set(method, "#annotations", annotations)?;
    Ok(method)
}

fn constructor_object(vm: &mut Vm, owner: &str, desc: &str, access: u16, index: usize) -> Result<Value> {
    let constructor = vm.alloc("java/lang/reflect/Constructor")?;
    let desc_value = vm.string(desc)?;
    vm.set(constructor, "#descriptor", desc_value)?;
    vm.set(constructor, "#modifiers", I(i32::from(access)))?;
    let declaring = vm.intern("java/lang/Class", owner)?;
    vm.set(constructor, "#declaringClass", declaring)?;
    let signature = Method::new(owner, "<init>", desc);
    let sig = signature.signature()?;
    let mut params = Vec::new();
    for arg in &sig.args {
        params.push(vm.intern("java/lang/Class", &descriptor_class_name(arg))?);
    }
    let params = vm.sequence("[Ljava/lang/Class;", &params)?;
    vm.set(constructor, "#parameterTypes", params)?;
    let annotations = vm
        .classes
        .method_annotations(owner, index)
        .unwrap_or_default()
        .to_vec();
    let annotations = annotation_array(vm, &annotations)?;
    vm.set(constructor, "#annotations", annotations)?;
    Ok(constructor)
}

fn collect_methods(
    vm: &mut Vm,
    class: &str,
    declared: bool,
    constructors: bool,
    public_only: bool,
) -> Result<Vec<Value>> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut current = class.to_owned();
    let mut depth = 0;
    loop {
        depth += 1;
        if depth > 64 {
            break;
        }
        let Some(file) = vm.classes.file(&current) else {
            break;
        };
        let methods: Vec<(usize, String, String, u16)> = file
            .methods
            .iter()
            .enumerate()
            .map(|(index, m)| (index, m.name.clone(), m.descriptor.clone(), m.access))
            .collect();
        let parent = file.super_name.clone();
        for (index, name, descriptor, access) in methods {
            let is_ctor = name == "<init>";
            if constructors != is_ctor {
                continue;
            }
            if !constructors && (name == "<clinit>" || name.starts_with('<')) {
                continue;
            }
            if public_only && (access & 0x1 == 0) {
                continue;
            }
            if !seen.insert((name.clone(), descriptor.clone())) {
                continue;
            }
            let value = if constructors {
                constructor_object(vm, &current, &descriptor, access, index)?
            } else {
                method_object(vm, &current, &name, &descriptor, access, index)?
            };
            out.push(value);
        }
        if declared || parent.is_empty() || parent == "java/lang/Object" {
            break;
        }
        current = parent;
    }
    if !declared && !constructors {
        let is_interface = vm
            .classes
            .file(class)
            .is_some_and(|file| file.access & 0x0200 != 0);
        if !is_interface {
            for (name, desc) in [
                ("equals", "(Ljava/lang/Object;)Z"),
                ("getClass", "()Ljava/lang/Class;"),
                ("hashCode", "()I"),
                ("notify", "()V"),
                ("notifyAll", "()V"),
                ("toString", "()Ljava/lang/String;"),
                ("wait", "()V"),
                ("wait", "(J)V"),
                ("wait", "(JI)V"),
            ] {
                if seen.insert((name.to_owned(), desc.to_owned())) {
                    out.push(method_object(vm, "java/lang/Object", name, desc, 0x1, 0)?);
                }
            }
        }
        let mut stack: Vec<String> = Vec::new();
        let mut cur = class.to_owned();
        for _ in 0..64 {
            let Some(file) = vm.classes.file(&cur) else { break };
            if let Some(interfaces) = vm.classes.interfaces(&cur) {
                stack.extend(interfaces.iter().cloned());
            }
            let parent = file.super_name.clone();
            if parent.is_empty() || parent == "java/lang/Object" {
                break;
            }
            cur = parent;
        }
        let mut visited = std::collections::HashSet::new();
        while let Some(iface) = stack.pop() {
            if !visited.insert(iface.clone()) {
                continue;
            }
            let Some(file) = vm.classes.file(&iface) else { continue };
            let methods: Vec<(usize, String, String, u16)> = file
                .methods
                .iter()
                .enumerate()
                .map(|(index, m)| (index, m.name.clone(), m.descriptor.clone(), m.access))
                .collect();
            if let Some(interfaces) = vm.classes.interfaces(&iface) {
                stack.extend(interfaces.iter().cloned());
            }
            for (index, name, descriptor, access) in methods {
                if name == "<clinit>" || name.starts_with('<') {
                    continue;
                }
                if access & 0x1 == 0 || access & 0x8 != 0 {
                    continue;
                }
                if !seen.insert((name.clone(), descriptor.clone())) {
                    continue;
                }
                let value = method_object(vm, &iface, &name, &descriptor, access, index)?;
                out.push(value);
            }
        }
    }
    Ok(out)
}

pub(crate) fn reflection_arguments(vm: &mut Vm, args: Value, descs: &[String]) -> Result<Vec<Value>> {
    let values: Vec<Value> = if args == Null {
        Vec::new()
    } else if vm.kind(args).map(|k| k.starts_with('[')).unwrap_or(false) {
        vm.obj(args)?.elements.clone()
    } else {
        vec![args]
    };
    if values.len() != descs.len() {
        return Err(vm.exception("java/lang/IllegalArgumentException"));
    }
    let mut out = Vec::with_capacity(values.len());
    for (value, desc) in values.into_iter().zip(descs) {
        if value == Null && matches!(desc.as_str(), "Z" | "B" | "S" | "C" | "I" | "J" | "F" | "D") {
            return Err(vm.exception("java/lang/NullPointerException"));
        }
        out.push(unbox_field_value(vm, desc, value)?);
    }
    Ok(out)
}

pub(crate) fn reflection_invoke(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    owner: &str,
    name: &str,
    desc: &str,
    receiver: Value,
    args: Value,
) -> Result<Value> {
    let method = Method::new(owner, name, desc);
    let sig = method.signature()?;
    let arg_descs: Vec<String> = sig.args.iter().map(|s| (*s).to_owned()).collect();
    let ret = sig.ret.to_owned();
    let values = reflection_arguments(vm, args, &arg_descs)?;
    let result = if name == "<init>" {
        vm.construct(h, owner, desc, &values)
    } else if receiver == Null {
        vm.call_static(h, &method, &values)
    } else {
        vm.call(h, receiver, &method, &values)
    };
    match result {
        Ok(value) => {
            if name == "<init>" || ret == "V" {
                Ok(if name == "<init>" { value } else { Null })
            } else {
                box_field_value(vm, &ret, value)
            }
        }
        Err(err) if err.exception.is_some() => {
            let cause = err.exception.unwrap();
            let wrapped = vm.alloc("java/lang/reflect/InvocationTargetException")?;
            vm.set(wrapped, "#cause", cause)?;
            Err(crate::Error::thrown(
                wrapped,
                "java/lang/reflect/InvocationTargetException",
            ))
        }
        Err(err) => Err(err),
    }
}

fn class_for_name(vm: &mut Vm, h: &mut dyn Bindings, name: &str) -> Result<Value> {
    let binary = name.replace('.', "/");
    let known = vm.classes.contains(&binary)
        || binary.starts_with("java/")
        || binary.starts_with("javax/")
        || binary.starts_with("sun/")
        || binary.starts_with("jdk/")
        || binary.starts_with("net/minecraft/")
        || binary.starts_with("com/mojang/")
        || binary.starts_with("com/google/")
        || binary.starts_with("org/")
        || binary.starts_with("it/")
        || binary.starts_with("net/")
        || binary.starts_with("com/")
        || binary.starts_with('[');
    if !known {
        return Err(vm.exception("java/lang/ClassNotFoundException"));
    }
    let _ = h;
    vm.intern("java/lang/Class", &binary)
}

pub(crate) fn descriptor_class_name(desc: &str) -> String {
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
pub(crate) fn box_field_value(vm: &mut Vm, descriptor: &str, value: Value) -> Result<Value> {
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
pub(crate) fn unbox_field_value(vm: &Vm, descriptor: &str, value: Value) -> Result<Value> {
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
fn read_exact(vm: &mut Vm, o: Value, count: usize) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let value = stream_read(vm, o, None, 0, 0)?;
        if value < 0 {
            return Err(vm.exception("java/io/EOFException"));
        }
        out.push(value as u8);
    }
    Ok(out)
}

fn reader_read(
    vm: &mut Vm,
    o: Value,
    buffer: Option<Value>,
    off: i32,
    len: i32,
) -> Result<i32> {
    let text = reader_text(vm, o)?;
    let chars: Vec<char> = text.chars().collect();
    let pos = vm.obj(o)?.get("#pos").map(|v| v.int().unwrap_or(0)).unwrap_or(0).max(0) as usize;
    if pos >= chars.len() {
        return Ok(-1);
    }
    if let Some(buffer) = buffer {
        let start = off.max(0) as usize;
        let count = (len.max(0) as usize).min(chars.len() - pos);
        let mut elements = vm.obj(buffer)?.elements.clone();
        let mut written = 0usize;
        for index in 0..count {
            if start + index >= elements.len() {
                break;
            }
            elements[start + index] = I(chars[pos + index] as i32);
            written += 1;
        }
        vm.obj_mut(buffer)?.elements = elements;
        vm.set(o, "#pos", I((pos + written) as i32))?;
        Ok(written as i32)
    } else {
        vm.set(o, "#pos", I((pos + 1) as i32))?;
        Ok(chars[pos] as i32)
    }
}

fn file_writer_flush(vm: &mut Vm, o: Value) -> Result<()> {
    let Some(path) = vm.obj(o)?.get("#path") else {
        return Ok(());
    };
    let path = vm.text(path)?.to_owned();
    let text = vm.obj(o)?.text.clone();
    let append = vm.obj(o)?.get("#append").map(|v| v.boolean().unwrap_or(false)).unwrap_or(false);
    if append {
        let mut existing = vm.fs.read(&path).map_err(|_| vm.exception("java/io/IOException"))?.unwrap_or_default();
        existing.extend_from_slice(text.as_bytes());
        vm.fs.write(&path, &existing).map_err(|_| vm.exception("java/io/IOException"))?;
    } else {
        vm.fs.write(&path, text.as_bytes()).map_err(|_| vm.exception("java/io/IOException"))?;
    }
    vm.obj_mut(o)?.text.clear();
    Ok(())
}

pub(crate) fn writer_append(vm: &mut Vm, o: Value, text: &str) -> Result<()> {
    if text.is_empty() {
        return Ok(());
    }
    if let Some(out) = vm.obj(o)?.get("#out") {
        let kind = vm.kind(out)?.to_owned();
        if is_a(&kind, "java/io/OutputStream") {
            return stream_write(vm, out, text.as_bytes());
        }
        return writer_append(vm, out, text);
    }
    vm.reserve(text.len())?;
    vm.obj_mut(o)?.text.push_str(text);
    Ok(())
}
fn file_path_text(vm: &mut Vm, value: Value) -> Result<String> {
    if value == Null {
        return Err(vm.exception("java/lang/NullPointerException"));
    }
    if vm.kind(value).ok() == Some("java/io/File")
        && let Some(path) = vm.obj(value)?.get("#path")
    {
        return Ok(vm.text(path)?.to_owned());
    }
    Ok(vm.text(value)?.to_owned())
}

pub(crate) fn stream_bytes(vm: &Vm, o: Value) -> Result<Vec<u8>> {
    if let Some(input) = vm.obj(o)?.get("#in") {
        return stream_bytes(vm, input);
    }
    if let Some(out) = vm.obj(o)?.get("#out") {
        return stream_bytes(vm, out);
    }
    if let Some(content) = vm.obj(o)?.get("#content") {
        return Ok(vm.text(content)?.as_bytes().to_vec());
    }
    Ok(vm.obj(o)?.bytes.clone())
}

pub(crate) fn stream_read(
    vm: &mut Vm,
    o: Value,
    buffer: Option<Value>,
    off: i32,
    len: i32,
) -> Result<i32> {
    if let Some(input) = vm.obj(o)?.get("#in") {
        return stream_read(vm, input, buffer, off, len);
    }
    let data = stream_bytes(vm, o)?;
    let pos = vm.obj(o)?.get("#pos").map(|v| v.int().unwrap_or(0)).unwrap_or(0).max(0) as usize;
    if pos >= data.len() {
        return Ok(-1);
    }
    if let Some(buffer) = buffer {
        let start = off.max(0) as usize;
        let count = (len.max(0) as usize).min(data.len() - pos);
        let mut elements = vm.obj(buffer)?.elements.clone();
        let mut written = 0usize;
        for index in 0..count {
            if start + index >= elements.len() {
                break;
            }
            elements[start + index] = I(i32::from(data[pos + index]));
            written += 1;
        }
        vm.obj_mut(buffer)?.elements = elements;
        vm.set(o, "#pos", I((pos + written) as i32))?;
        Ok(written as i32)
    } else {
        vm.set(o, "#pos", I((pos + 1) as i32))?;
        Ok(i32::from(data[pos]))
    }
}

pub(crate) fn stream_read_all(vm: &mut Vm, o: Value) -> Result<Value> {
    if let Some(input) = vm.obj(o)?.get("#in") {
        return stream_read_all(vm, input);
    }
    let data = stream_bytes(vm, o)?;
    let pos = vm.obj(o)?.get("#pos").map(|v| v.int().unwrap_or(0)).unwrap_or(0).max(0) as usize;
    let remaining = data.get(pos..).unwrap_or(&[]).to_vec();
    vm.set(o, "#pos", I(data.len() as i32))?;
    byte_array(vm, &remaining)
}

pub(crate) fn stream_write(vm: &mut Vm, o: Value, data: &[u8]) -> Result<()> {
    if let Some(out) = vm.obj(o)?.get("#out") {
        return stream_write(vm, out, data);
    }
    vm.reserve(data.len())?;
    vm.obj_mut(o)?.bytes.extend_from_slice(data);
    Ok(())
}

pub(crate) fn stream_flush(vm: &mut Vm, o: Value) -> Result<()> {
    if let Some(out) = vm.obj(o)?.get("#out") {
        stream_flush(vm, out)?;
    }
    if let Some(path) = vm.obj(o)?.get("#path") {
        let path = vm.text(path)?.to_owned();
        let data = vm.obj(o)?.bytes.clone();
        let append = vm.obj(o)?.get("#append").map(|v| v.boolean().unwrap_or(false)).unwrap_or(false);
        if append {
            let mut existing = vm.fs.read(&path).map_err(|_| vm.exception("java/io/IOException"))?.unwrap_or_default();
            existing.extend_from_slice(&data);
            vm.fs.write(&path, &existing).map_err(|_| vm.exception("java/io/IOException"))?;
        } else {
            vm.fs.write(&path, &data).map_err(|_| vm.exception("java/io/IOException"))?;
        }
        vm.obj_mut(o)?.bytes.clear();
    }
    Ok(())
}

fn print_text(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    value: Value,
    desc: &str,
) -> Result<String> {
    if value == Null {
        return Ok("null".into());
    }
    Ok(match desc {
        "(Z)V" => {
            if value.boolean()? {
                "true".into()
            } else {
                "false".into()
            }
        }
        "(C)V" => char::from_u32(value.int()? as u32)
            .map(|c| c.to_string())
            .unwrap_or_default(),
        "(I)V" | "(S)V" | "(B)V" => value.int()?.to_string(),
        "(J)V" => value.long()?.to_string(),
        "(F)V" => super::java_float_string(value.float()?),
        "(D)V" => super::java_double_string(value.double()?),
        "([C)V" => {
            let mut out = String::new();
            for item in vm.obj(value)?.elements.clone() {
                if let Some(c) = char::from_u32(item.int()? as u32) {
                    out.push(c);
                }
            }
            out
        }
        "(Ljava/lang/String;)V" | "(Ljava/lang/CharSequence;)V" => {
            if vm.kind(value).ok() == Some("java/lang/String") {
                vm.text(value)?.to_owned()
            } else {
                value_to_string(vm, h, value)?
            }
        }
        _ => value_to_string(vm, h, value)?,
    })
}

pub(crate) fn print_write(vm: &mut Vm, h: &mut dyn Bindings, o: Value, text: &str) -> Result<()> {
    if let Some(stream) = vm.obj(o)?.get("#stream") {
        let name = vm.text(stream)?.to_owned();
        h.write_stream(&name, text);
        return Ok(());
    }
    if let Some(out) = vm.obj(o)?.get("#out") {
        let kind = vm.kind(out)?.to_owned();
        if matches!(kind.as_str(), "java/io/PrintStream" | "java/io/PrintWriter") {
            return print_write(vm, h, out, text);
        }
        if is_a(&kind, "java/io/Writer")
            || matches!(kind.as_str(), "java/lang/StringBuilder" | "java/lang/StringBuffer" | "java/io/StringWriter")
        {
            writer_append(vm, out, text)?;
            return Ok(());
        }
        return stream_write(vm, out, text.as_bytes());
    }
    if vm.obj(o)?.get("#path").is_some() {
        vm.reserve(text.len())?;
        vm.obj_mut(o)?.text.push_str(text);
        return Ok(());
    }
    Ok(())
}

fn print_flush(vm: &mut Vm, h: &mut dyn Bindings, o: Value) -> Result<()> {
    if let Some(out) = vm.obj(o)?.get("#out") {
        let kind = vm.kind(out)?.to_owned();
        if matches!(kind.as_str(), "java/io/PrintStream" | "java/io/PrintWriter") {
            return print_flush(vm, h, out);
        }
        if is_a(&kind, "java/io/Writer") {
            writer_flush(vm, out)?;
        } else {
            stream_flush(vm, out)?;
        }
    }
    if let Some(path) = vm.obj(o)?.get("#path") {
        let path = vm.text(path)?.to_owned();
        let text = vm.obj(o)?.text.clone();
        let bytes = vm.obj(o)?.bytes.clone();
        let data = if !bytes.is_empty() { bytes } else { text.into_bytes() };
        let append = vm.obj(o)?.get("#append").map(|v| v.boolean().unwrap_or(false)).unwrap_or(false);
        if append {
            let mut existing = vm.fs.read(&path).map_err(|_| vm.exception("java/io/IOException"))?.unwrap_or_default();
            existing.extend_from_slice(&data);
            vm.fs.write(&path, &existing).map_err(|_| vm.exception("java/io/IOException"))?;
        } else {
            vm.fs.write(&path, &data).map_err(|_| vm.exception("java/io/IOException"))?;
        }
        vm.obj_mut(o)?.text.clear();
        vm.obj_mut(o)?.bytes.clear();
    }
    Ok(())
}

pub(crate) fn writer_flush(vm: &mut Vm, o: Value) -> Result<()> {
    if let Some(out) = vm.obj(o)?.get("#out") {
        let kind = vm.kind(out)?.to_owned();
        if is_a(&kind, "java/io/OutputStream") {
            return stream_flush(vm, out);
        }
        return writer_flush(vm, out);
    }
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
fn local_ref_default(owner: &str) -> Value {
    match owner.rsplit('/').next().unwrap_or(owner) {
        "LocalBooleanRef" | "LocalByteRef" | "LocalCharRef" | "LocalShortRef" | "LocalIntRef" => I(0),
        "LocalLongRef" => J(0),
        "LocalFloatRef" => F(0.0),
        "LocalDoubleRef" => D(0.0),
        _ => Null,
    }
}

fn local_ref_call(
    vm: &mut Vm,
    m: &Method,
    receiver: Option<Value>,
    args: &[Value],
) -> Result<Option<Value>> {
    if !m.owner.starts_with("com/llamalad7/mixinextras/sugar/ref/") {
        return Ok(None);
    }
    let Some(o) = receiver.filter(|value| *value != Null) else {
        return Ok(None);
    };
    let result = match (m.name.as_str(), args) {
        ("<init>" | "init", [value]) => {
            vm.set(o, "#value", *value)?;
            Void
        }
        ("<init>" | "init", []) => {
            vm.set(o, "#value", local_ref_default(&m.owner))?;
            Void
        }
        ("get", []) => vm
            .obj(o)?
            .get("#value")
            .unwrap_or_else(|| local_ref_default(&m.owner)),
        ("set", [value]) => {
            vm.set(o, "#value", *value)?;
            Void
        }
        ("dispose", []) => vm
            .obj(o)?
            .get("#value")
            .unwrap_or_else(|| local_ref_default(&m.owner)),
        ("toString", []) => {
            let value = vm
                .obj(o)?
                .get("#value")
                .unwrap_or_else(|| local_ref_default(&m.owner));
            let text = if value == Null {
                "null".to_owned()
            } else {
                vm.display(value)?
            };
            vm.string(&format!("{}[value={text}]", m.owner.rsplit('/').next().unwrap_or("LocalRef")))?
        }
        _ => return Ok(None),
    };
    Ok(Some(result))
}

fn future_new(vm: &mut Vm, value: Value, exception: Value, done: bool) -> Result<Value> {
    let future = vm.alloc("java/util/concurrent/CompletableFuture")?;
    vm.set(future, "#value", value)?;
    vm.set(future, "#exception", exception)?;
    vm.set(future, "#done", I(done as i32))?;
    vm.set(future, "#cancelled", I(0))?;
    Ok(future)
}
fn future_completed(vm: &mut Vm, value: Value) -> Result<Value> {
    future_new(vm, value, Null, true)
}
fn future_failed(vm: &mut Vm, exception: Value) -> Result<Value> {
    future_new(vm, Null, exception, true)
}
fn future_value(vm: &mut Vm, o: Value) -> Result<Value> {
    let exception = vm.obj(o)?.get("#exception").unwrap_or(Null);
    if exception != Null {
        return Err(crate::Error::thrown(exception, "java/util/concurrent/ExecutionException"));
    }
    Ok(vm.obj(o)?.get("#value").unwrap_or(Null))
}
fn invoke_sam(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    task: Value,
    name: &str,
    desc: &str,
    args: &[Value],
) -> Result<Value> {
    let kind = vm.kind(task)?.to_owned();
    vm.call(h, task, &Method::new(&kind, name, desc), args)
}
fn future_then(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    o: Value,
    function: Value,
    name: &str,
    desc: &str,
    extra: &[Value],
) -> Result<Value> {
    let exception = vm.obj(o)?.get("#exception").unwrap_or(Null);
    if exception != Null {
        return future_failed(vm, exception);
    }
    let value = vm.obj(o)?.get("#value").unwrap_or(Null);
    let mut args = vec![value];
    args.extend_from_slice(extra);
    let result = invoke_sam(vm, h, function, name, desc, &args)?;
    future_completed(vm, result)
}

pub fn call(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    m: &Method,
    receiver: Option<Value>,
    a: &[Value],
) -> Result<Option<Value>> {
    if let Some(v) = local_ref_call(vm, m, receiver, a)? {
        return Ok(Some(v));
    }
    if let Some(v) = super::nio::call(vm, h, m, receiver, a)? {
        return Ok(Some(v));
    }
    if let Some(v) = super::extras::call(vm, h, m, receiver, a)? {
        return Ok(Some(v));
    }
    if let Some(v) = super::zip::call(vm, h, m, receiver, a)? {
        return Ok(Some(v));
    }
    if let Some(v) = h.call_override(vm, m, receiver, a)? {
        return Ok(Some(v));
    }
    let o = receiver.unwrap_or(Null);
    if o != Null {
        if let Ok(kind) = vm.kind(o).map(str::to_owned) {
            if vm.classes.file(&kind).is_some_and(|file| file.access & 0x2000 != 0) {
                if let Some(value) = vm.obj(o)?.get(m.name.as_str()) {
                    return Ok(Some(value));
                }
                if m.name == "annotationType" {
                    return Ok(Some(vm.intern("java/lang/Class", &kind)?));
                }
            }
        }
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
        Some("java/util/GregorianCalendar")
            if matches!(
                owner,
                "java/util/Calendar"
                    | "java/util/GregorianCalendar"
                    | "java/lang/Comparable"
                    | "java/lang/Cloneable"
                    | "java/io/Serializable"
            ) =>
        {
            "java/util/Calendar"
        }
        Some("java/io/BufferedWriter")
            if matches!(
                owner,
                "java/io/Closeable" | "java/lang/AutoCloseable" | "java/io/Writer" | "java/lang/Appendable" | "java/io/Flushable"
            ) =>
        {
            "java/io/BufferedWriter"
        }
        Some("java/io/ByteArrayInputStream" | "java/io/FileInputStream" | "java/io/BufferedInputStream" | "java/io/DataInputStream")
            if matches!(owner, "java/io/InputStream" | "java/io/Closeable" | "java/lang/AutoCloseable") =>
        {
            "java/io/InputStream"
        }
        Some("java/io/ByteArrayOutputStream" | "java/io/FileOutputStream" | "java/io/BufferedOutputStream" | "java/io/DataOutputStream")
            if matches!(owner, "java/io/OutputStream" | "java/io/Closeable" | "java/lang/AutoCloseable" | "java/io/Flushable") =>
        {
            "java/io/OutputStream"
        }
        Some("java/io/FileReader" | "java/io/InputStreamReader")
            if matches!(owner, "java/io/Reader" | "java/io/Closeable" | "java/lang/AutoCloseable") =>
        {
            "java/io/Reader"
        }
        Some("java/io/FileWriter" | "java/io/OutputStreamWriter")
            if matches!(
                owner,
                "java/io/Writer" | "java/io/Closeable" | "java/lang/AutoCloseable" | "java/io/Flushable" | "java/lang/Appendable"
            ) =>
        {
            "java/io/Writer"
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
        Some("java/util/concurrent/CompletableFuture")
            if matches!(
                owner,
                "java/util/concurrent/Future"
                    | "java/util/concurrent/CompletionStage"
                    | "java/lang/Object"
                    | "java/util/concurrent/CompletableFuture"
            ) =>
        {
            "java/util/concurrent/CompletableFuture"
        }
        Some("java/util/concurrent/ExecutorService")
            if matches!(owner, "java/util/concurrent/Executor" | "java/util/concurrent/ExecutorService") =>
        {
            "java/util/concurrent/ExecutorService"
        }
        Some("java/util/zip/GZIPInputStream")
            if matches!(owner, "java/io/InputStream" | "java/io/Closeable" | "java/lang/AutoCloseable") =>
        {
            "java/util/zip/GZIPInputStream"
        }
        Some("java/util/zip/ZipInputStream")
            if matches!(owner, "java/io/InputStream" | "java/io/Closeable" | "java/lang/AutoCloseable") =>
        {
            "java/util/zip/ZipInputStream"
        }
        Some("java/util/zip/GZIPOutputStream")
            if matches!(owner, "java/io/OutputStream" | "java/io/Closeable" | "java/lang/AutoCloseable" | "java/io/Flushable") =>
        {
            "java/util/zip/GZIPOutputStream"
        }
        Some("java/util/zip/ZipOutputStream")
            if matches!(owner, "java/io/OutputStream" | "java/io/Closeable" | "java/lang/AutoCloseable" | "java/io/Flushable") =>
        {
            "java/util/zip/ZipOutputStream"
        }
        Some("java/util/zip/ZipFile")
            if matches!(owner, "java/io/Closeable" | "java/lang/AutoCloseable") =>
        {
            "java/util/zip/ZipFile"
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
            let elements_len = vm.obj(*buffer)?.elements.len() as i64;
            let end = i64::from(*off) + i64::from(*len);
            if *off < 0 || *len < 0 || i64::from(*off) > elements_len || end > elements_len {
                return Err(vm.exception("java/lang/IndexOutOfBoundsException"));
            }
            if *len == 0 {
                return Ok(Some(I(0)));
            }
            let text = reader_content(vm, o)?;
            let pos = vm.obj(o)?.get("#pos").unwrap_or(I(0)).int()?.max(0) as usize;
            if pos >= text.len() {
                return Ok(Some(I(-1)));
            }
            let chars: Vec<char> = text[pos..].chars().take(*len as usize).collect();
            let start = *off as usize;
            let mut written = 0;
            let mut bytes = 0usize;
            for (i, c) in chars.iter().enumerate() {
                let idx = start + i;
                if let Some(slot) = vm.obj_mut(*buffer)?.elements.get_mut(idx) {
                    *slot = I(*c as i32);
                    written += 1;
                    bytes += c.len_utf8();
                }
            }
            vm.set(o, "#pos", I((pos + bytes) as i32))?;
            I(written as i32)
        }
        ("java/io/StringReader", "read", _, [buffer]) => {
            let len = vm.obj(*buffer)?.elements.len() as i32;
            I(buffered_reader_read(vm, o, Some(*buffer), 0, len)?)
        }
        ("java/io/StringReader", "ready", _, []) => I(1),
        ("java/io/StringReader", "mark", _, [I(_)]) => {
            let pos = vm.obj(o)?.get("#pos").unwrap_or(I(0)).int()?.max(0);
            vm.set(o, "#mark", I(pos))?;
            Void
        }
        ("java/io/StringReader", "reset", _, []) => {
            let mark = vm.obj(o)?.get("#mark").and_then(|v| v.int().ok());
            match mark {
                Some(pos) => {
                    vm.set(o, "#pos", I(pos))?;
                    Void
                }
                None => return Err(vm.exception("java/io/IOException")),
            }
        }
        ("java/io/StringReader", "markSupported", _, []) => I(1),
        ("java/io/StringReader", "skip", _, [J(n)]) => {
            let text = reader_content(vm, o)?;
            let pos = vm.obj(o)?.get("#pos").unwrap_or(I(0)).int()?.max(0) as usize;
            let rest = text.get(pos..).unwrap_or("");
            let mut skipped = 0usize;
            let mut bytes = 0usize;
            for c in rest.chars().take((*n).max(0) as usize) {
                skipped += 1;
                bytes += c.len_utf8();
            }
            vm.set(o, "#pos", I((pos + bytes) as i32))?;
            J(skipped as i64)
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
            let text = if matches!(value, Ref(_))
                && (d.starts_with("(Ljava/lang/Object;") || d.starts_with("(Ljava/lang/CharSequence;"))
            {
                value_to_string(vm, h, *value)?
            } else {
                append_value_text(vm, *value, d)?
            };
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
            let pos = pos.min(text.len());
            if pos >= text.len() {
                Null
            } else {
                let rest = &text[pos..];
                let mut end = rest.len();
                let mut next = text.len();
                for (i, ch) in rest.char_indices() {
                    if ch == '\n' {
                        end = i;
                        next = pos + i + 1;
                        break;
                    }
                    if ch == '\r' {
                        end = i;
                        next = pos + i + 1;
                        if rest.as_bytes().get(i + 1) == Some(&b'\n') {
                            next += 1;
                        }
                        break;
                    }
                }
                let line = rest[..end].to_owned();
                vm.set(o, "#pos", I(next as i32))?;
                vm.string(&line)?
            }
        }
        ("java/io/BufferedReader", "read", _, []) => {
            I(buffered_reader_read(vm, o, None, 0, 0)?)
        }
        ("java/io/BufferedReader", "read", _, [buffer]) => {
            let len = vm.obj(*buffer)?.elements.len() as i32;
            I(buffered_reader_read(vm, o, Some(*buffer), 0, len)?)
        }
        ("java/io/BufferedReader", "read", _, [buffer, I(off), I(len)]) => {
            I(buffered_reader_read(vm, o, Some(*buffer), *off, *len)?)
        }
        ("java/io/BufferedReader", "skip", _, [J(n)]) => {
            let text = reader_text(vm, o)?;
            let pos = vm.obj(o)?.get("#pos").unwrap_or(I(0)).int()?.max(0) as usize;
            let pos = pos.min(text.len());
            let mut skipped = 0usize;
            let mut bytes = 0usize;
            for c in text.get(pos..).unwrap_or("").chars().take((*n).max(0) as usize) {
                skipped += 1;
                bytes += c.len_utf8();
            }
            vm.set(o, "#pos", I((pos + bytes) as i32))?;
            J(skipped as i64)
        }
        ("java/io/BufferedReader", "mark", _, [I(_)]) => {
            let pos = vm.obj(o)?.get("#pos").unwrap_or(I(0)).int()?.max(0);
            vm.set(o, "#mark", I(pos))?;
            Void
        }
        ("java/io/BufferedReader", "reset", _, []) => {
            let mark = vm.obj(o)?.get("#mark").and_then(|v| v.int().ok());
            match mark {
                Some(pos) => {
                    vm.set(o, "#pos", I(pos))?;
                    Void
                }
                None => return Err(vm.exception("java/io/IOException")),
            }
        }
        ("java/io/BufferedReader", "markSupported", _, []) => I(1),
        ("java/io/BufferedReader", "ready", _, []) => {
            let text = reader_text(vm, o)?;
            let pos = vm.obj(o)?.get("#pos").unwrap_or(I(0)).int()?.max(0) as usize;
            if pos < text.len() {
                I(1)
            } else if let Some(source) = vm.obj(o)?.get("#source").filter(|v| *v != Null) {
                let kind = vm.kind(source)?.to_owned();
                let ready = vm.call(h, source, &Method::new(&kind, "ready", "()Z"), &[])?;
                I(ready.boolean().unwrap_or(false) as i32)
            } else {
                I(1)
            }
        }
        ("java/io/BufferedReader", "lines", _, []) => {
            let text = reader_text(vm, o)?;
            let pos = vm.obj(o)?.get("#pos").unwrap_or(I(0)).int()?.max(0) as usize;
            let pos = pos.min(text.len());
            let mut lines = Vec::new();
            let mut index = pos;
            while index < text.len() {
                let start = index;
                let mut end = index;
                while end < text.len() {
                    let c = text[end..].chars().next().unwrap();
                    if c == '\n' || c == '\r' {
                        break;
                    }
                    end += c.len_utf8();
                }
                lines.push(vm.string(&text[start..end])?);
                if end < text.len() {
                    let c = text[end..].chars().next().unwrap();
                    end += c.len_utf8();
                    if c == '\r' && text[end..].starts_with('\n') {
                        end += 1;
                    }
                }
                index = end;
            }
            vm.set(o, "#pos", I(text.len() as i32))?;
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
        ("java/lang/String", "<init>", _, []) => {
            vm.obj_mut(o)?.text.clear();
            Void
        }
        ("java/lang/String", "<init>", _, [value]) => {
            let kind = vm.kind(*value).ok().map(str::to_owned);
            let text = match kind.as_deref() {
                Some("java/lang/String") => vm.text(*value)?.to_owned(),
                Some("[C") => {
                    let mut out = String::new();
                    for item in vm.obj(*value)?.elements.clone() {
                        if let Some(c) = char::from_u32(item.int()? as u32) {
                            out.push(c);
                        }
                    }
                    out
                }
                Some("[B") => {
                    let data = bytes_of(vm, *value)?;
                    String::from_utf8_lossy(&data).into_owned()
                }
                _ => vm.display(*value)?,
            };
            vm.obj_mut(o)?.text = text;
            Void
        }
        ("java/lang/String", "<init>", _, [value, I(off), I(len)]) => {
            let kind = vm.kind(*value).ok().map(str::to_owned);
            let text = match kind.as_deref() {
                Some("[C") => {
                    let mut out = String::new();
                    for item in vm.obj(*value)?.elements.clone() {
                        if let Some(c) = char::from_u32(item.int()? as u32) {
                            out.push(c);
                        }
                    }
                    out
                }
                Some("[B") => {
                    let data = bytes_of(vm, *value)?;
                    let start = (*off).max(0) as usize;
                    let end = start.saturating_add((*len).max(0) as usize).min(data.len());
                    String::from_utf8_lossy(data.get(start..end).unwrap_or(&[])).into_owned()
                }
                _ => vm.display(*value)?,
            };
            let chars: Vec<char> = text.chars().collect();
            let start = (*off).max(0) as usize;
            let end = start.saturating_add((*len).max(0) as usize).min(chars.len());
            let slice: String = chars.get(start..end).unwrap_or(&[]).iter().collect();
            vm.obj_mut(o)?.text = slice;
            Void
        }
        ("java/lang/String", "<init>", _, [value, ..]) => {
            let kind = vm.kind(*value).ok().map(str::to_owned);
            let text = match kind.as_deref() {
                Some("[B") => {
                    let data = bytes_of(vm, *value)?;
                    String::from_utf8_lossy(&data).into_owned()
                }
                Some("[C") => {
                    let mut out = String::new();
                    for item in vm.obj(*value)?.elements.clone() {
                        if let Some(c) = char::from_u32(item.int()? as u32) {
                            out.push(c);
                        }
                    }
                    out
                }
                _ => vm.display(*value)?,
            };
            vm.obj_mut(o)?.text = text;
            Void
        }
        ("java/lang/String", "copyValueOf", _, [chars]) => {
            let mut out = String::new();
            for item in vm.obj(*chars)?.elements.clone() {
                if let Some(c) = char::from_u32(item.int()? as u32) {
                    out.push(c);
                }
            }
            vm.string(&out)?
        }
        ("java/lang/String", "join", _, [delimiter, elements]) => {
            let delimiter = vm.text(*delimiter)?.to_owned();
            let items = if vm.kind(*elements).map(|k| k.starts_with('[')).unwrap_or(false) {
                vm.obj(*elements)?.elements.clone()
            } else {
                vm.obj(*elements)?.elements.clone()
            };
            let mut parts = Vec::new();
            for item in items {
                parts.push(value_to_string(vm, h, item)?);
            }
            vm.string(&parts.join(&delimiter))?
        }
        ("java/lang/String", "format", _, [locale, template, args]) => {
            let _ = locale;
            let template = vm.text(*template)?.to_owned();
            let values = vm.obj(*args)?.elements.clone();
            let out = format_java(vm, h, &template, &values)?;
            vm.string(&out)?
        }
        ("java/lang/String", "format", _, [template, args]) => {
            let template = vm.text(*template)?.to_owned();
            let values = vm.obj(*args)?.elements.clone();
            let out = format_java(vm, h, &template, &values)?;
            vm.string(&out)?
        }
        ("java/lang/String", "formatted", _, [args]) => {
            let template = vm.text(o)?.to_owned();
            let values = vm.obj(*args)?.elements.clone();
            let out = format_java(vm, h, &template, &values)?;
            vm.string(&out)?
        }
        ("java/lang/String", "valueOf", "(Z)Ljava/lang/String;", [v]) => {
            vm.string(if v.boolean()? { "true" } else { "false" })?
        }
        ("java/lang/String", "valueOf", "(C)Ljava/lang/String;", [v]) => {
            let text = char::from_u32(v.int()? as u32)
                .map(|c| c.to_string())
                .unwrap_or_default();
            vm.string(&text)?
        }
        ("java/lang/String", "valueOf", "(I)Ljava/lang/String;", [v]) => {
            vm.string(&v.int()?.to_string())?
        }
        ("java/lang/String", "valueOf", "(J)Ljava/lang/String;", [v]) => {
            vm.string(&v.long()?.to_string())?
        }
        ("java/lang/String", "valueOf", "(F)Ljava/lang/String;", [v]) => {
            vm.string(&super::java_float_string(v.float()?))?
        }
        ("java/lang/String", "valueOf", "(D)Ljava/lang/String;", [v]) => {
            vm.string(&super::java_double_string(v.double()?))?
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
        ("java/lang/System", "getProperty", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;", [key, default]) => {
            let key = vm.text(*key)?.to_owned();
            if let Some(value) = system_property_lookup(vm, &key).or_else(|| system_property(&key)) {
                vm.string(&value)?
            } else if *default == Null {
                Null
            } else {
                *default
            }
        }
        ("java/lang/System", "getProperty", "(Ljava/lang/String;)Ljava/lang/String;", [key]) => {
            let key = vm.text(*key)?.to_owned();
            match system_property_lookup(vm, &key).or_else(|| system_property(&key)) {
                Some(value) => vm.string(&value)?,
                None => Null,
            }
        }
        ("java/lang/System", "setProperty", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;", [key, value]) => {
            let key_text = vm.text(*key)?.to_owned();
            let value_text = vm.text(*value)?.to_owned();
            let props = system_properties_object(vm)?;
            let old = vm
                .obj(props)?
                .elements
                .chunks_exact(2)
                .find(|pair| vm.text(pair[0]).ok() == Some(key_text.as_str()))
                .map(|pair| pair[1])
                .unwrap_or(Null);
            let key_value = vm.string(&key_text)?;
            let value_value = vm.string(&value_text)?;
            let mut elements = vm.obj(props)?.elements.clone();
            if let Some(pos) = elements
                .chunks_exact(2)
                .position(|pair| vm.text(pair[0]).ok() == Some(key_text.as_str()))
            {
                elements[2 * pos + 1] = value_value;
            } else {
                elements.extend([key_value, value_value]);
            }
            vm.obj_mut(props)?.elements = elements;
            old
        }
        ("java/lang/System", "clearProperty", "(Ljava/lang/String;)Ljava/lang/String;", [key]) => {
            let key_text = vm.text(*key)?.to_owned();
            let field = Method::new("java/lang/System", "#properties", "Ljava/util/Properties;");
            let Some(props) = vm.statics.get(&field).copied() else {
                return Ok(Some(Null));
            };
            let mut elements = vm.obj(props)?.elements.clone();
            let mut old = Null;
            if let Some(pos) = elements
                .chunks_exact(2)
                .position(|pair| vm.text(pair[0]).ok() == Some(key_text.as_str()))
            {
                old = elements[2 * pos + 1];
                elements.drain(2 * pos..2 * pos + 2);
            }
            vm.obj_mut(props)?.elements = elements;
            old
        }
        ("java/lang/System", "getProperties", "()Ljava/util/Properties;", []) => {
            system_properties_object(vm)?
        }
        ("java/lang/System", "getenv", "(Ljava/lang/String;)Ljava/lang/String;", [_]) => Null,
        ("java/lang/System", "getenv", "()Ljava/util/Map;", []) => vm.alloc("java/util/HashMap")?,
        ("java/lang/System", "currentTimeMillis", "()J", []) => J(now_millis(h)),
        ("java/lang/System", "identityHashCode", "(Ljava/lang/Object;)I", [value]) => {
            if *value == Null {
                I(0)
            } else {
                I(vm.identity_hash(*value)?)
            }
        }
        ("java/lang/System", "nanoTime", "()J", []) => J(nano_time(h)),
        ("java/lang/System", "lineSeparator", "()Ljava/lang/String;", []) => vm.string("\n")?,
        ("java/lang/System", "arraycopy", _, [source, I(source_pos), target, I(target_pos), I(length)]) => {
            if *source == Null || *target == Null {
                return Err(vm.exception("java/lang/NullPointerException"));
            }
            let source_kind = vm.kind(*source)?.to_owned();
            let target_kind = vm.kind(*target)?.to_owned();
            if !source_kind.starts_with('[') || !target_kind.starts_with('[') {
                return Err(vm.exception("java/lang/ArrayStoreException"));
            }
            let source_component = &source_kind[1..];
            let target_component = &target_kind[1..];
            let compatible = source_component == target_component
                || (source_component.starts_with('L') && target_component.starts_with('L'))
                || (source_component.starts_with('[') && target_component.starts_with('['));
            if !compatible {
                return Err(vm.exception("java/lang/ArrayStoreException"));
            }
            let source_len = vm.obj(*source)?.elements.len() as i64;
            let target_len = vm.obj(*target)?.elements.len() as i64;
            let sp = i64::from(*source_pos);
            let tp = i64::from(*target_pos);
            let len = i64::from(*length);
            if sp < 0 || tp < 0 || len < 0 || sp + len > source_len || tp + len > target_len {
                return Err(vm.exception("java/lang/ArrayIndexOutOfBoundsException"));
            }
            let values: Vec<Value> = vm
                .obj(*source)?
                .elements
                .get(sp as usize..(sp + len) as usize)
                .unwrap_or(&[])
                .to_vec();
            for (offset, value) in values.into_iter().enumerate() {
                if !value.matches(target_component) {
                    return Err(vm.exception("java/lang/ArrayStoreException"));
                }
                if let Some(slot) = vm.obj_mut(*target)?.elements.get_mut(tp as usize + offset) {
                    *slot = value;
                }
            }
            Void
        }
        ("java/lang/System", "gc" | "runFinalization" | "exit" | "load" | "loadLibrary" | "setIn" | "setOut" | "setErr", _, _) => Void,
        ("java/lang/System", "console", _, []) => Null,
        ("java/lang/System", "inheritedChannel", _, []) => Null,
        ("java/lang/System", "mapLibraryName", _, [name]) => {
            let name = vm.text(*name)?.to_owned();
            let mapped = if cfg!(target_os = "windows") {
                format!("{name}.dll")
            } else if cfg!(target_os = "macos") {
                format!("lib{name}.dylib")
            } else {
                format!("lib{name}.so")
            };
            vm.string(&mapped)?
        }
        // Service filters inspect the guest type without loading a host class
        // or running the provider's initializer.
        ("java/lang/Class", "getName", "()Ljava/lang/String;", []) => {
            vm.string(&vm.text(o)?.replace('/', "."))?
        }
        ("java/lang/Class", "forName", _, [name]) => {
            let text = vm.text(*name)?.to_owned();
            class_for_name(vm, h, &text)?
        }
        ("java/lang/Class", "forName", _, [name, ..]) => {
            let text = vm.text(*name)?.to_owned();
            class_for_name(vm, h, &text)?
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
            let thread = vm.alloc("java/lang/Thread")?;
            let name = vm.string("main")?;
            vm.set(thread, "#name", name)?;
            vm.set(thread, "#id", J(1))?;
            vm.set(thread, "#priority", I(5))?;
            vm.set(thread, "#daemon", I(0))?;
            vm.set(thread, "#alive", I(1))?;
            thread
        }
        ("java/lang/Thread", "<init>", _, _) => {
            if vm.obj(o)?.get("#name").is_none() {
                let name = vm.string("Thread-0")?;
                vm.set(o, "#name", name)?;
            }
            if vm.obj(o)?.get("#id").is_none() {
                vm.set(o, "#id", J(1))?;
            }
            if vm.obj(o)?.get("#priority").is_none() {
                vm.set(o, "#priority", I(5))?;
            }
            if vm.obj(o)?.get("#daemon").is_none() {
                vm.set(o, "#daemon", I(0))?;
            }
            if vm.obj(o)?.get("#alive").is_none() {
                vm.set(o, "#alive", I(0))?;
            }
            if let Some(runnable) = a.iter().find(|v| vm.kind(**v).ok() == Some("java/lang/Runnable") || vm.obj(**v).map(|o| o.lambda.is_some()).unwrap_or(false)).copied() {
                vm.set(o, "#runnable", runnable)?;
            }
            if let Some(name) = a.iter().find(|v| vm.kind(**v).ok() == Some("java/lang/String")).copied() {
                vm.set(o, "#name", name)?;
            }
            Void
        }
        ("java/lang/Thread", "getName", _, []) => {
            if let Some(name) = vm.obj(o)?.get("#name") {
                name
            } else {
                let text = vm.obj(o)?.text.clone();
                vm.string(if text.is_empty() { "main" } else { &text })?
            }
        }
        ("java/lang/Thread", "setName", _, [name]) => {
            vm.set(o, "#name", *name)?;
            Void
        }
        ("java/lang/Thread", "getId" | "threadId", _, []) => vm.obj(o)?.get("#id").unwrap_or(J(1)),
        ("java/lang/Thread", "getPriority", _, []) => vm.obj(o)?.get("#priority").unwrap_or(I(5)),
        ("java/lang/Thread", "setPriority", _, [I(priority)]) => {
            vm.set(o, "#priority", I(*priority))?;
            Void
        }
        ("java/lang/Thread", "isDaemon", _, []) => vm.obj(o)?.get("#daemon").unwrap_or(I(0)),
        ("java/lang/Thread", "setDaemon", _, [I(daemon)]) => {
            vm.set(o, "#daemon", I(*daemon))?;
            Void
        }
        ("java/lang/Thread", "isInterrupted" | "interrupted", _, []) => I(0),
        ("java/lang/Thread", "interrupt", _, []) => Void,
        ("java/lang/Thread", "isAlive", _, []) => vm.obj(o)?.get("#alive").unwrap_or(I(0)),
        ("java/lang/Thread", "getState", _, []) => vm.intern("java/lang/Thread$State", "RUNNABLE")?,
        ("java/lang/Thread", "start" | "run", _, []) => {
            if let Some(runnable) = vm.obj(o)?.get("#runnable") {
                vm.set(o, "#alive", I(1))?;
                vm.apply(h, runnable, &[])?;
                vm.set(o, "#alive", I(0))?;
            }
            Void
        }
        ("java/lang/Thread", "join" | "sleep" | "yield" | "onSpinWait" | "setContextClassLoader" | "setUncaughtExceptionHandler", _, _) => Void,
        ("java/lang/Thread", "holdsLock", _, [_]) => I(0),
        ("java/lang/Thread", "activeCount", _, []) => I(1),
        ("java/lang/Thread", "getThreadGroup", _, []) => Null,
        ("java/lang/Thread", "getStackTrace", _, []) => vm.sequence("[Ljava/lang/StackTraceElement;", &[])?,
        ("java/lang/Thread", "getUncaughtExceptionHandler", _, []) => Null,
        ("java/lang/Thread", "getAllStackTraces", _, []) => vm.alloc("java/util/HashMap")?,
        ("java/lang/Thread", "setDefaultUncaughtExceptionHandler", _, _) => Void,
        ("java/lang/Thread", "getDefaultUncaughtExceptionHandler", _, []) => Null,
        ("java/lang/InheritableThreadLocal", "<init>", _, _) => Void,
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
        ("java/lang/ClassValue", "get", _, [class]) => {
            let key = vm.text(*class)?.to_owned();
            if let Some(values) = vm.obj(o)?.get("#values") {
                let items = vm.obj(values)?.elements.clone();
                for pair in items.chunks_exact(2) {
                    if vm.text(pair[0]).ok() == Some(key.as_str()) {
                        return Ok(Some(pair[1]));
                    }
                }
            }
            let kind = vm.kind(o)?.to_owned();
            let method = Method::new(&kind, "computeValue", "(Ljava/lang/Class;)Ljava/lang/Object;");
            let value = vm.call(h, o, &method, &[*class])?;
            let map = if let Some(values) = vm.obj(o)?.get("#values") {
                values
            } else {
                let map = vm.alloc("java/util/HashMap")?;
                vm.set(o, "#values", map)?;
                map
            };
            let key_value = vm.string(&key)?;
            let mut items = vm.obj(map)?.elements.clone();
            items.extend([key_value, value]);
            vm.obj_mut(map)?.elements = items;
            value
        }
        ("java/lang/ClassValue", "remove", _, [class]) => {
            let key = vm.text(*class)?.to_owned();
            if let Some(values) = vm.obj(o)?.get("#values") {
                let mut items = vm.obj(values)?.elements.clone();
                if let Some(pos) = items
                    .chunks_exact(2)
                    .position(|pair| vm.text(pair[0]).ok() == Some(key.as_str()))
                {
                    items.drain(2 * pos..2 * pos + 2);
                    vm.obj_mut(values)?.elements = items;
                }
            }
            Void
        }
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
        ("java/util/regex/Pattern", "compile", _, [regex]) => pattern_compile(vm, *regex, 0)?,
        ("java/util/regex/Pattern", "compile", _, [regex, I(flags)]) => pattern_compile(vm, *regex, *flags)?,
        ("java/util/regex/Pattern", "matcher", _, [input]) => {
            let m = vm.alloc("java/util/regex/Matcher")?;
            vm.set(m, "#pattern", o)?;
            vm.set(m, "#input", *input)?;
            vm.set(m, "#search", I(0))?;
            vm.set(m, "#matched", I(0))?;
            m
        }
        ("java/util/regex/Pattern", "matches", _, [regex, input]) => {
            let text = vm.text(*regex)?.to_owned();
            let compiled = regex_compile(vm, &text, 0)?;
            let input = matcher_input(vm, *input)?;
            I(compiled.matches(&input).is_some() as i32)
        }
        ("java/util/regex/Pattern", "split", _, [input]) => {
            let pattern = vm.obj(o)?.get("#pattern").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let flags = vm.obj(o)?.get("#flags").map(|v| v.int().unwrap_or(0)).unwrap_or(0);
            let compiled = regex_compile(vm, &pattern, flags)?;
            let input = matcher_input(vm, *input)?;
            let parts = regex_split(&compiled, &input, 0);
            let mut values = Vec::new();
            for part in parts {
                values.push(vm.string(&part)?);
            }
            vm.sequence("[Ljava/lang/String;", &values)?
        }
        ("java/util/regex/Pattern", "split", _, [input, I(limit)]) => {
            let pattern = vm.obj(o)?.get("#pattern").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let flags = vm.obj(o)?.get("#flags").map(|v| v.int().unwrap_or(0)).unwrap_or(0);
            let compiled = regex_compile(vm, &pattern, flags)?;
            let input = matcher_input(vm, *input)?;
            let parts = regex_split(&compiled, &input, *limit);
            let mut values = Vec::new();
            for part in parts {
                values.push(vm.string(&part)?);
            }
            vm.sequence("[Ljava/lang/String;", &values)?
        }
        ("java/util/regex/Pattern", "quote", _, [s]) => {
            let text = vm.display(*s)?;
            vm.string(&regex_escape(&text))?
        }
        ("java/util/regex/Pattern", "pattern", _, []) => vm.obj(o)?.get("#pattern").unwrap_or(Null),
        ("java/util/regex/Pattern", "flags", _, []) => vm.obj(o)?.get("#flags").unwrap_or(I(0)),
        ("java/util/regex/Pattern", "toString", _, []) => vm.obj(o)?.get("#pattern").unwrap_or(Null),
        ("java/util/regex/Matcher", "matches" | "find" | "lookingAt", _, []) => {
            I(matcher_match(vm, o, n)? as i32)
        }
        ("java/util/regex/Matcher", "find", _, [I(start)]) => {
            vm.set(o, "#search", I((*start).max(0)))?;
            I(matcher_match(vm, o, "find")? as i32)
        }
        ("java/util/regex/Matcher", "group", _, []) => vm.obj(o)?.get("#group0").unwrap_or(Null),
        ("java/util/regex/Matcher", "group", _, [I(index)]) => {
            let groups = vm.obj(o)?.get("#groups").unwrap_or(Null);
            if groups == Null {
                return Ok(Some(Null));
            }
            let items = vm.obj(groups)?.elements.clone();
            if *index < 0 || *index as usize >= items.len() {
                return Err(vm.exception("java/lang/IndexOutOfBoundsException"));
            }
            items[*index as usize]
        }
        ("java/util/regex/Matcher", "group", _, [_name]) => vm.obj(o)?.get("#group0").unwrap_or(Null),
        ("java/util/regex/Matcher", "groupCount", _, []) => {
            let (pattern, flags) = matcher_pattern(vm, o)?;
            let compiled = regex_compile(vm, &pattern, flags)?;
            I(compiled.group_count() as i32)
        }
        ("java/util/regex/Matcher", "start" | "end", _, []) => {
            if vm.obj(o)?.get("#matched").map(|v| v.int().unwrap_or(0)).unwrap_or(0) == 0 {
                I(-1)
            } else {
                vm.obj(o)?.get(if n == "start" { "#start" } else { "#end" }).unwrap_or(I(-1))
            }
        }
        ("java/util/regex/Matcher", "start" | "end", _, [I(index)]) => {
            let field = if n == "start" { "#group_starts" } else { "#group_ends" };
            let values = vm.obj(o)?.get(field).unwrap_or(Null);
            if values == Null {
                return Ok(Some(I(-1)));
            }
            let items = vm.obj(values)?.elements.clone();
            if *index < 0 || *index as usize >= items.len() {
                return Err(vm.exception("java/lang/IndexOutOfBoundsException"));
            }
            items[*index as usize]
        }
        ("java/util/regex/Matcher", "replaceAll" | "replaceFirst", _, [replacement]) => {
            let (pattern, flags) = matcher_pattern(vm, o)?;
            let compiled = regex_compile(vm, &pattern, flags)?;
            let input_value = vm.obj(o)?.get("#input").unwrap_or(Null);
            let input = matcher_input(vm, input_value)?;
            let replacement = vm.text(*replacement)?.to_owned();
            let output = regex_replace(&compiled, &input, &replacement, n == "replaceFirst");
            vm.set(o, "#search", I(0))?;
            vm.set(o, "#matched", I(0))?;
            vm.string(&output)?
        }
        ("java/util/regex/Matcher", "reset", _, []) => {
            vm.set(o, "#search", I(0))?;
            vm.set(o, "#matched", I(0))?;
            o
        }
        ("java/util/regex/Matcher", "reset", _, [input]) => {
            vm.set(o, "#input", *input)?;
            vm.set(o, "#search", I(0))?;
            vm.set(o, "#matched", I(0))?;
            o
        }
        ("java/util/regex/Matcher", "pattern", _, []) => vm.obj(o)?.get("#pattern").unwrap_or(Null),
        ("java/util/regex/Matcher", "usePattern", _, [pattern]) => {
            vm.set(o, "#pattern", *pattern)?;
            vm.set(o, "#search", I(0))?;
            vm.set(o, "#matched", I(0))?;
            o
        }
        ("java/util/regex/Matcher", "hitEnd" | "requireEnd", _, []) => I(0),
        ("java/util/regex/Matcher", "hasMatch", _, []) => vm.obj(o)?.get("#matched").unwrap_or(I(0)),
        ("java/util/regex/Matcher", "region", _, [I(start), I(end)]) => {
            vm.set(o, "#region_start", I(*start))?;
            vm.set(o, "#region_end", I(*end))?;
            vm.set(o, "#search", I(*start))?;
            vm.set(o, "#matched", I(0))?;
            o
        }
        ("java/util/regex/Matcher", "regionStart", _, []) => vm.obj(o)?.get("#region_start").unwrap_or(I(0)),
        ("java/util/regex/Matcher", "regionEnd", _, []) => {
            let input_value = vm.obj(o)?.get("#input").unwrap_or(Null);
            let input = matcher_input(vm, input_value)?;
            vm.obj(o)?.get("#region_end").unwrap_or(I(input.chars().count() as i32))
        }
        ("java/util/regex/Matcher", "appendReplacement", _, [buffer, replacement]) => {
            let input_value = vm.obj(o)?.get("#input").unwrap_or(Null);
            let input = matcher_input(vm, input_value)?;
            let chars: Vec<char> = input.chars().collect();
            let start = vm.obj(o)?.get("#char_start").map(|v| v.int().unwrap_or(0)).unwrap_or(0).max(0) as usize;
            let end = vm.obj(o)?.get("#char_end").map(|v| v.int().unwrap_or(0)).unwrap_or(0).max(0) as usize;
            let last = vm.obj(o)?.get("#last_append").map(|v| v.int().unwrap_or(0)).unwrap_or(0).max(0) as usize;
            let replacement = vm.text(*replacement)?.to_owned();
            let mut groups = Vec::new();
            if let Some(values) = vm.obj(o)?.get("#groups") {
                for item in vm.obj(values)?.elements.clone() {
                    if item == Null {
                        groups.push(None);
                    } else {
                        let text = vm.text(item)?.to_owned();
                        let start = input.find(&text).map(|byte| input[..byte].chars().count()).unwrap_or(0);
                        groups.push(Some((start, start + text.chars().count())));
                    }
                }
            }
            let found = crate::regex::Match {
                start,
                end,
                groups,
            };
            let mut text = String::new();
            if last <= start && start <= chars.len() {
                text.push_str(&chars[last..start].iter().collect::<String>());
            }
            text.push_str(&expand_replacement(&replacement, &input, &found));
            vm.obj_mut(*buffer)?.text.push_str(&text);
            vm.set(o, "#last_append", I(end as i32))?;
            *buffer
        }
        ("java/util/regex/Matcher", "appendTail", _, [buffer]) => {
            let input_value = vm.obj(o)?.get("#input").unwrap_or(Null);
            let input = matcher_input(vm, input_value)?;
            let chars: Vec<char> = input.chars().collect();
            let last = vm.obj(o)?.get("#last_append").map(|v| v.int().unwrap_or(0)).unwrap_or(0).max(0) as usize;
            if last <= chars.len() {
                vm.obj_mut(*buffer)?.text.push_str(&chars[last..].iter().collect::<String>());
            }
            *buffer
        }
        ("java/util/regex/Matcher", "quoteReplacement", _, [text]) => {
            let text = vm.text(*text)?.to_owned();
            let mut out = String::new();
            for c in text.chars() {
                if c == '\\' || c == '$' {
                    out.push('\\');
                }
                out.push(c);
            }
            vm.string(&out)?
        }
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
            let declared = n == "getDeclaredFields";
            let mut out = Vec::new();
            let mut seen = std::collections::HashSet::new();
            if declared {
                let fields = vm
                    .classes
                    .file(&name)
                    .map(|file| {
                        file.fields
                            .iter()
                            .enumerate()
                            .map(|(index, f)| (index, f.name.clone(), f.access, f.descriptor.clone()))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                for (index, field_name, access, descriptor) in fields {
                    if !seen.insert(field_name.clone()) {
                        continue;
                    }
                    out.push(field_object(vm, &name, index, &field_name, access, &descriptor)?);
                }
            } else {
                let mut current = name.clone();
                let mut visited_interfaces = std::collections::HashSet::new();
                for _ in 0..64 {
                    let Some(file) = vm.classes.file(&current) else { break };
                    let fields: Vec<(usize, String, u16, String)> = file
                        .fields
                        .iter()
                        .enumerate()
                        .map(|(index, f)| (index, f.name.clone(), f.access, f.descriptor.clone()))
                        .collect();
                    let parent = file.super_name.clone();
                    let interfaces = vm.classes.interfaces(&current).map(|v| v.to_vec()).unwrap_or_default();
                    for (index, field_name, access, descriptor) in fields {
                        if access & 0x1 == 0 {
                            continue;
                        }
                        if !seen.insert(field_name.clone()) {
                            continue;
                        }
                        out.push(field_object(vm, &current, index, &field_name, access, &descriptor)?);
                    }
                    let mut stack = interfaces;
                    while let Some(iface) = stack.pop() {
                        if !visited_interfaces.insert(iface.clone()) {
                            continue;
                        }
                        let Some(ifile) = vm.classes.file(&iface) else { continue };
                        let ifields: Vec<(usize, String, u16, String)> = ifile
                            .fields
                            .iter()
                            .enumerate()
                            .map(|(index, f)| (index, f.name.clone(), f.access, f.descriptor.clone()))
                            .collect();
                        if let Some(interfaces) = vm.classes.interfaces(&iface) {
                            stack.extend(interfaces.iter().cloned());
                        }
                        for (index, field_name, access, descriptor) in ifields {
                            if access & 0x1 == 0 {
                                continue;
                            }
                            if !seen.insert(field_name.clone()) {
                                continue;
                            }
                            out.push(field_object(vm, &iface, index, &field_name, access, &descriptor)?);
                        }
                    }
                    if parent.is_empty() || parent == "java/lang/Object" {
                        break;
                    }
                    current = parent;
                }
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
            let name = vm.text(o)?.to_owned();
            let declared = n == "getDeclaredMethods";
            let methods = collect_methods(vm, &name, declared, false, !declared)?;
            vm.sequence("[Ljava/lang/reflect/Method;", &methods)?
        }
        ("java/lang/Class", "getDeclaredConstructors" | "getConstructors", _, []) => {
            let name = vm.text(o)?.to_owned();
            let public_only = n == "getConstructors";
            let methods = collect_methods(vm, &name, true, true, public_only)?;
            vm.sequence("[Ljava/lang/reflect/Constructor;", &methods)?
        }
        ("java/lang/Class", "getDeclaredMethod" | "getMethod", _, args) => {
            let name = vm.text(o)?.to_owned();
            let method_name = vm.text(args[0])?.to_owned();
            let params: Vec<Value> = if args.len() > 1
                && args[1] != Null
                && vm.kind(args[1]).map(|k| k.starts_with('[')).unwrap_or(false)
            {
                vm.obj(args[1])?.elements.clone()
            } else if args.len() > 1 {
                args[1..].to_vec()
            } else {
                Vec::new()
            };
            let mut prefix = String::from("(");
            for param in params {
                prefix.push_str(&class_name_to_descriptor(vm.text(param)?));
            }
            prefix.push(')');
            let declared = n == "getDeclaredMethod";
            let methods = collect_methods(vm, &name, declared, false, !declared)?;
            for method in methods {
                let m_name = vm.obj(method)?.get("#name").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
                let m_desc = vm.obj(method)?.get("#descriptor").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
                if m_name == method_name && m_desc.starts_with(&prefix) {
                    return Ok(Some(method));
                }
            }
            return Err(vm.exception("java/lang/NoSuchMethodException"));
        }
        ("java/lang/Class", "getDeclaredConstructor" | "getConstructor", _, args) => {
            let name = vm.text(o)?.to_owned();
            let params: Vec<Value> = if args.len() == 1
                && args[0] != Null
                && vm.kind(args[0]).map(|k| k.starts_with('[')).unwrap_or(false)
            {
                vm.obj(args[0])?.elements.clone()
            } else {
                args.to_vec()
            };
            let mut prefix = String::from("(");
            for param in params {
                prefix.push_str(&class_name_to_descriptor(vm.text(param)?));
            }
            prefix.push_str(")V");
            let declared = n == "getDeclaredConstructor";
            let methods = collect_methods(vm, &name, true, true, !declared)?;
            for method in methods {
                let m_desc = vm.obj(method)?.get("#descriptor").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
                if m_desc == prefix {
                    return Ok(Some(method));
                }
            }
            return Err(vm.exception("java/lang/NoSuchMethodException"));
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
        ("java/lang/reflect/Method", "getName", _, []) => vm.obj(o)?.get("#name").unwrap_or(Null),
        ("java/lang/reflect/Method", "getModifiers", _, []) => vm.obj(o)?.get("#modifiers").unwrap_or(I(0)),
        ("java/lang/reflect/Method", "getDeclaringClass", _, []) => vm.obj(o)?.get("#declaringClass").unwrap_or(Null),
        ("java/lang/reflect/Method", "getReturnType", _, []) => vm.obj(o)?.get("#returnType").unwrap_or(Null),
        ("java/lang/reflect/Method", "getParameterTypes", _, []) => vm.obj(o)?.get("#parameterTypes").unwrap_or(Null),
        ("java/lang/reflect/Method", "getParameterCount", _, []) => {
            let count = vm.obj(o)?.get("#parameterTypes").map(|v| vm.obj(v).map(|p| p.elements.len()).unwrap_or(0)).unwrap_or(0);
            I(count as i32)
        }
        ("java/lang/reflect/Method", "getExceptionTypes", _, []) => vm.sequence("[Ljava/lang/Class;", &[])?,
        ("java/lang/reflect/Method", "getGenericReturnType", _, []) => vm.obj(o)?.get("#returnType").unwrap_or(Null),
        ("java/lang/reflect/Method", "getGenericParameterTypes", _, []) => vm.obj(o)?.get("#parameterTypes").unwrap_or(Null),
        ("java/lang/reflect/Method", "getParameterAnnotations", _, []) => {
            let count = vm.obj(o)?.get("#parameterTypes").map(|v| vm.obj(v).map(|p| p.elements.len()).unwrap_or(0)).unwrap_or(0);
            let mut out = Vec::new();
            for _ in 0..count {
                out.push(vm.sequence("[Ljava/lang/annotation/Annotation;", &[])?);
            }
            vm.sequence("[[Ljava/lang/annotation/Annotation;", &out)?
        }
        ("java/lang/reflect/Method", "isVarArgs", _, []) => {
            let modifiers = vm.obj(o)?.get("#modifiers").unwrap_or(I(0)).int()?;
            I(((modifiers & 0x80) != 0) as i32)
        }
        ("java/lang/reflect/Method", "isSynthetic", _, []) => {
            let modifiers = vm.obj(o)?.get("#modifiers").unwrap_or(I(0)).int()?;
            I(((modifiers & 0x1000) != 0) as i32)
        }
        ("java/lang/reflect/Method", "isBridge", _, []) => {
            let modifiers = vm.obj(o)?.get("#modifiers").unwrap_or(I(0)).int()?;
            I(((modifiers & 0x40) != 0) as i32)
        }
        ("java/lang/reflect/Method", "isDefault", _, []) => {
            let modifiers = vm.obj(o)?.get("#modifiers").unwrap_or(I(0)).int()?;
            I(((modifiers & 0x1) != 0 && (modifiers & 0x400) == 0) as i32)
        }
        ("java/lang/reflect/Method", "setAccessible", _, [_]) => Void,
        ("java/lang/reflect/Method", "trySetAccessible", _, []) => I(1),
        ("java/lang/reflect/Method", "isAccessible", _, []) => I(1),
        ("java/lang/reflect/Method", "isAnnotationPresent", _, [class]) => {
            let annotations = vm.obj(o)?.get("#annotations").unwrap_or(Null);
            let wanted = vm.text(*class)?.to_owned();
            let present = annotations != Null && find_annotation(vm, annotations, &wanted)? != Null;
            I(present as i32)
        }
        ("java/lang/reflect/Method", "getAnnotation", _, [class]) => {
            let annotations = vm.obj(o)?.get("#annotations").unwrap_or(Null);
            let wanted = vm.text(*class)?.to_owned();
            if annotations == Null {
                Null
            } else {
                find_annotation(vm, annotations, &wanted)?
            }
        }
        ("java/lang/reflect/Method", "getAnnotations" | "getDeclaredAnnotations", _, []) => {
            vm.obj(o)?.get("#annotations").unwrap_or(vm.sequence("[Ljava/lang/annotation/Annotation;", &[])?)
        }
        ("java/lang/reflect/Method", "invoke", _, [receiver, args]) => {
            let owner = vm.obj(o)?.get("#declaringClass").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let name = vm.obj(o)?.get("#name").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let desc = vm.obj(o)?.get("#descriptor").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let modifiers = vm.obj(o)?.get("#modifiers").map(|v| v.int().unwrap_or(0)).unwrap_or(0);
            let is_static = modifiers & 0x8 != 0;
            if !is_static && *receiver == Null {
                return Err(vm.exception("java/lang/NullPointerException"));
            }
            reflection_invoke(
                vm,
                h,
                &owner,
                &name,
                &desc,
                if is_static { Null } else { *receiver },
                *args,
            )?
        }
        ("java/lang/reflect/Method", "toString", _, []) => {
            let owner = vm.obj(o)?.get("#declaringClass").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let name = vm.obj(o)?.get("#name").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            vm.string(&format!("{}.{}", owner.replace('/', "."), name))?
        }
        ("java/lang/reflect/Method", "equals", _, [other]) => {
            let equal = *other != Null
                && vm.kind(*other).ok() == Some("java/lang/reflect/Method")
                && vm.obj(o)?.get("#declaringClass").and_then(|v| vm.text(v).ok()) == vm.obj(*other)?.get("#declaringClass").and_then(|v| vm.text(v).ok())
                && vm.obj(o)?.get("#name").and_then(|v| vm.text(v).ok()) == vm.obj(*other)?.get("#name").and_then(|v| vm.text(v).ok())
                && vm.obj(o)?.get("#descriptor").and_then(|v| vm.text(v).ok()) == vm.obj(*other)?.get("#descriptor").and_then(|v| vm.text(v).ok());
            I(equal as i32)
        }
        ("java/lang/reflect/Method", "hashCode", _, []) => {
            let owner = vm.obj(o)?.get("#declaringClass").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let name = vm.obj(o)?.get("#name").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let desc = vm.obj(o)?.get("#descriptor").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            I(java_string_hash(&format!("{owner}.{name}{desc}")))
        }
        ("java/lang/reflect/Constructor", "getName", _, []) => {
            let owner = vm.obj(o)?.get("#declaringClass").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            vm.string(&owner.replace('/', "."))?
        }
        ("java/lang/reflect/Constructor", "getDeclaringClass", _, []) => vm.obj(o)?.get("#declaringClass").unwrap_or(Null),
        ("java/lang/reflect/Constructor", "getModifiers", _, []) => vm.obj(o)?.get("#modifiers").unwrap_or(I(0)),
        ("java/lang/reflect/Constructor", "getParameterTypes", _, []) => vm.obj(o)?.get("#parameterTypes").unwrap_or(Null),
        ("java/lang/reflect/Constructor", "getParameterCount", _, []) => {
            let count = vm.obj(o)?.get("#parameterTypes").map(|v| vm.obj(v).map(|p| p.elements.len()).unwrap_or(0)).unwrap_or(0);
            I(count as i32)
        }
        ("java/lang/reflect/Constructor", "getExceptionTypes", _, []) => vm.sequence("[Ljava/lang/Class;", &[])?,
        ("java/lang/reflect/Constructor", "getGenericParameterTypes", _, []) => vm.obj(o)?.get("#parameterTypes").unwrap_or(Null),
        ("java/lang/reflect/Constructor", "getParameterAnnotations", _, []) => {
            let count = vm.obj(o)?.get("#parameterTypes").map(|v| vm.obj(v).map(|p| p.elements.len()).unwrap_or(0)).unwrap_or(0);
            let mut out = Vec::new();
            for _ in 0..count {
                out.push(vm.sequence("[Ljava/lang/annotation/Annotation;", &[])?);
            }
            vm.sequence("[[Ljava/lang/annotation/Annotation;", &out)?
        }
        ("java/lang/reflect/Constructor", "isVarArgs", _, []) => {
            let modifiers = vm.obj(o)?.get("#modifiers").unwrap_or(I(0)).int()?;
            I(((modifiers & 0x80) != 0) as i32)
        }
        ("java/lang/reflect/Constructor", "isSynthetic", _, []) => {
            let modifiers = vm.obj(o)?.get("#modifiers").unwrap_or(I(0)).int()?;
            I(((modifiers & 0x1000) != 0) as i32)
        }
        ("java/lang/reflect/Constructor", "setAccessible", _, [_]) => Void,
        ("java/lang/reflect/Constructor", "trySetAccessible", _, []) => I(1),
        ("java/lang/reflect/Constructor", "isAccessible", _, []) => I(1),
        ("java/lang/reflect/Constructor", "isAnnotationPresent", _, [class]) => {
            let annotations = vm.obj(o)?.get("#annotations").unwrap_or(Null);
            let wanted = vm.text(*class)?.to_owned();
            let present = annotations != Null && find_annotation(vm, annotations, &wanted)? != Null;
            I(present as i32)
        }
        ("java/lang/reflect/Constructor", "getAnnotation", _, [class]) => {
            let annotations = vm.obj(o)?.get("#annotations").unwrap_or(Null);
            let wanted = vm.text(*class)?.to_owned();
            if annotations == Null {
                Null
            } else {
                find_annotation(vm, annotations, &wanted)?
            }
        }
        ("java/lang/reflect/Constructor", "getAnnotations" | "getDeclaredAnnotations", _, []) => {
            vm.obj(o)?.get("#annotations").unwrap_or(vm.sequence("[Ljava/lang/annotation/Annotation;", &[])?)
        }
        ("java/lang/reflect/Constructor", "newInstance", _, [args]) => {
            let owner = vm.obj(o)?.get("#declaringClass").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let desc = vm.obj(o)?.get("#descriptor").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            reflection_invoke(vm, h, &owner, "<init>", &desc, Null, *args)?
        }
        ("java/lang/reflect/Constructor", "toString", _, []) => {
            let owner = vm.obj(o)?.get("#declaringClass").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let desc = vm.obj(o)?.get("#descriptor").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            vm.string(&format!("{}.<init>{}", owner.replace('/', "."), desc))?
        }
        ("java/lang/reflect/Constructor", "equals", _, [other]) => {
            let equal = *other != Null
                && vm.kind(*other).ok() == Some("java/lang/reflect/Constructor")
                && vm.obj(o)?.get("#declaringClass").and_then(|v| vm.text(v).ok()) == vm.obj(*other)?.get("#declaringClass").and_then(|v| vm.text(v).ok())
                && vm.obj(o)?.get("#descriptor").and_then(|v| vm.text(v).ok()) == vm.obj(*other)?.get("#descriptor").and_then(|v| vm.text(v).ok());
            I(equal as i32)
        }
        ("java/lang/reflect/Constructor", "hashCode", _, []) => {
            let owner = vm.obj(o)?.get("#declaringClass").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let desc = vm.obj(o)?.get("#descriptor").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            I(java_string_hash(&format!("{owner}.<init>{desc}")))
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
            } else {
                let declaring = vm.obj(o)?.get("#declaringClass").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
                if !value.matches(&desc) {
                    return Err(vm.exception("java/lang/IllegalArgumentException"));
                }
                vm.statics.insert(Method::new(&declaring, &name, &desc), value);
            }
            Void
        }
        ("java/lang/reflect/Field", "getBoolean" | "getInt" | "getLong" | "getFloat" | "getDouble" | "getByte" | "getShort" | "getChar", _, [target]) => {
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
                "getByte" => I(value.int().unwrap_or(0) as i8 as i32),
                "getShort" => I(value.int().unwrap_or(0) as i16 as i32),
                "getChar" => I(value.int().unwrap_or(0) as u16 as i32),
                _ => D(value.double().unwrap_or(0.0)),
            }
        }
        ("java/lang/reflect/Field", "setBoolean" | "setInt" | "setLong" | "setFloat" | "setDouble" | "setByte" | "setShort" | "setChar", _, [target, value]) => {
            let name = vm.obj(o)?.get("#name").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let desc = vm.obj(o)?.get("#descriptor").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
            let value = match n {
                "setBoolean" | "setInt" | "setByte" | "setShort" | "setChar" => I(value.int()?),
                "setLong" => J(value.long()?),
                "setFloat" => F(value.float()?),
                _ => D(value.double()?),
            };
            if *target != Null {
                vm.set(*target, &name, value)?;
            } else {
                let declaring = vm.obj(o)?.get("#declaringClass").map(|v| vm.text(v).unwrap_or("").to_owned()).unwrap_or_default();
                vm.statics.insert(Method::new(&declaring, &name, &desc), value);
            }
            Void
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
        ("java/lang/Class", "getResourceAsStream", _, [name]) => {
            let class_name = vm.text(o)?.to_owned();
            let resource = vm.text(*name)?.to_owned();
            let full = if let Some(stripped) = resource.strip_prefix('/') {
                stripped.to_owned()
            } else {
                let package = class_name.rsplit_once('/').map(|(p, _)| p).unwrap_or("");
                if package.is_empty() {
                    resource
                } else {
                    format!("{package}/{resource}")
                }
            };
            if let Some(bytes) = h.resource(&full) {
                let stream = vm.alloc("java/io/ByteArrayInputStream")?;
                vm.obj_mut(stream)?.bytes = bytes;
                vm.set(stream, "#pos", I(0))?;
                stream
            } else {
                Null
            }
        }
        ("java/lang/Class", "getResource", _, [name]) => {
            let class_name = vm.text(o)?.to_owned();
            let resource = vm.text(*name)?.to_owned();
            let full = if let Some(stripped) = resource.strip_prefix('/') {
                stripped.to_owned()
            } else {
                let package = class_name.rsplit_once('/').map(|(p, _)| p).unwrap_or("");
                if package.is_empty() {
                    resource
                } else {
                    format!("{package}/{resource}")
                }
            };
            if h.resource(&full).is_some() {
                let url = vm.alloc("java/net/URL")?;
                let uri = vm.string(&format!("file:/{full}"))?;
                vm.set(url, "#uri", uri)?;
                url
            } else {
                Null
            }
        }
        ("java/io/OutputStream", "write", _, [I(value)]) => {
            stream_write(vm, o, &[*value as u8])?;
            Void
        }
        ("java/io/OutputStream", "write", _, [bytes]) => {
            let data = bytes_of(vm, *bytes)?;
            stream_write(vm, o, &data)?;
            Void
        }
        ("java/io/OutputStream", "write", _, [bytes, I(off), I(len)]) => {
            let data = bytes_of(vm, *bytes)?;
            let start = (*off).max(0) as usize;
            let end = start.saturating_add((*len).max(0) as usize).min(data.len());
            stream_write(vm, o, data.get(start..end).unwrap_or(&[]))?;
            Void
        }
        ("java/io/OutputStream", "flush" | "close", _, []) => {
            stream_flush(vm, o)?;
            Void
        }
        ("java/io/InputStream", "read", _, []) => I(stream_read(vm, o, None, 0, 0)?),
        ("java/io/InputStream", "read", _, [buffer]) => {
            let len = vm.obj(*buffer)?.elements.len() as i32;
            I(stream_read(vm, o, Some(*buffer), 0, len)?)
        }
        ("java/io/InputStream", "read", _, [buffer, I(off), I(len)]) => {
            I(stream_read(vm, o, Some(*buffer), *off, *len)?)
        }
        ("java/io/InputStream", "readAllBytes", _, []) => stream_read_all(vm, o)?,
        ("java/io/InputStream", "readNBytes", _, [I(len)]) => {
            let data = stream_bytes(vm, o)?;
            let pos = vm.obj(o)?.get("#pos").map(|v| v.int().unwrap_or(0)).unwrap_or(0).max(0) as usize;
            let count = (*len).max(0) as usize;
            let slice = data.get(pos..(pos + count).min(data.len())).unwrap_or(&[]).to_vec();
            vm.set(o, "#pos", I((pos + slice.len()) as i32))?;
            byte_array(vm, &slice)?
        }
        ("java/io/InputStream", "readNBytes", _, [buffer, I(off), I(len)]) => {
            I(stream_read(vm, o, Some(*buffer), *off, *len)?)
        }
        ("java/io/InputStream", "available", _, []) => {
            let data = stream_bytes(vm, o)?;
            let pos = vm.obj(o)?.get("#pos").map(|v| v.int().unwrap_or(0)).unwrap_or(0).max(0) as usize;
            I(data.len().saturating_sub(pos) as i32)
        }
        ("java/io/InputStream", "skip", _, [J(count)]) => {
            let data = stream_bytes(vm, o)?;
            let pos = vm.obj(o)?.get("#pos").map(|v| v.int().unwrap_or(0)).unwrap_or(0).max(0) as usize;
            let next = pos.saturating_add((*count).max(0) as usize).min(data.len());
            vm.set(o, "#pos", I(next as i32))?;
            J((next - pos) as i64)
        }
        ("java/io/InputStream", "close" | "mark" | "reset", _, _) => Void,
        ("java/io/InputStream", "markSupported", _, []) => I(0),
        ("java/io/InputStream", "transferTo", _, [out]) => {
            let data = stream_read_all(vm, o)?;
            let bytes = bytes_of(vm, data)?;
            stream_write(vm, *out, &bytes)?;
            J(bytes.len() as i64)
        }
        ("java/io/ByteArrayInputStream", "<init>", _, [bytes]) => {
            let data = bytes_of(vm, *bytes)?;
            vm.obj_mut(o)?.bytes = data;
            vm.set(o, "#pos", I(0))?;
            Void
        }
        ("java/io/ByteArrayInputStream", "<init>", _, [bytes, I(off), I(len)]) => {
            let data = bytes_of(vm, *bytes)?;
            let start = (*off).max(0) as usize;
            let end = start.saturating_add((*len).max(0) as usize).min(data.len());
            vm.obj_mut(o)?.bytes = data.get(start..end).unwrap_or(&[]).to_vec();
            vm.set(o, "#pos", I(0))?;
            Void
        }
        ("java/io/ByteArrayInputStream", "available", _, []) => {
            let len = vm.obj(o)?.bytes.len();
            let pos = vm.obj(o)?.get("#pos").map(|v| v.int().unwrap_or(0)).unwrap_or(0).max(0) as usize;
            I(len.saturating_sub(pos) as i32)
        }
        ("java/io/ByteArrayInputStream", "markSupported", _, []) => I(1),
        ("java/io/ByteArrayInputStream", "mark", _, [I(_)]) => {
            let pos = vm.obj(o)?.get("#pos").unwrap_or(I(0));
            vm.set(o, "#mark", pos)?;
            Void
        }
        ("java/io/ByteArrayInputStream", "reset", _, []) => {
            if let Some(mark) = vm.obj(o)?.get("#mark") {
                vm.set(o, "#pos", mark)?;
            }
            Void
        }
        ("java/io/ByteArrayOutputStream", "<init>", _, _) => {
            vm.obj_mut(o)?.bytes.clear();
            Void
        }
        ("java/io/ByteArrayOutputStream", "write", _, [I(value)]) => {
            vm.obj_mut(o)?.bytes.push(*value as u8);
            Void
        }
        ("java/io/ByteArrayOutputStream", "write", _, [bytes]) => {
            let data = bytes_of(vm, *bytes)?;
            vm.obj_mut(o)?.bytes.extend_from_slice(&data);
            Void
        }
        ("java/io/ByteArrayOutputStream", "write", _, [bytes, I(off), I(len)]) => {
            let data = bytes_of(vm, *bytes)?;
            let start = (*off).max(0) as usize;
            let end = start.saturating_add((*len).max(0) as usize).min(data.len());
            vm.obj_mut(o)?.bytes.extend_from_slice(data.get(start..end).unwrap_or(&[]));
            Void
        }
        ("java/io/ByteArrayOutputStream", "writeBytes", _, [bytes]) => {
            let data = bytes_of(vm, *bytes)?;
            vm.obj_mut(o)?.bytes.extend_from_slice(&data);
            Void
        }
        ("java/io/ByteArrayOutputStream", "toByteArray", _, []) => {
            let data = vm.obj(o)?.bytes.clone();
            byte_array(vm, &data)?
        }
        ("java/io/ByteArrayOutputStream", "size", _, []) => I(vm.obj(o)?.bytes.len() as i32),
        ("java/io/ByteArrayOutputStream", "toString", _, _) => {
            let data = vm.obj(o)?.bytes.clone();
            let text = String::from_utf8_lossy(&data).into_owned();
            vm.string(&text)?
        }
        ("java/io/ByteArrayOutputStream", "reset", _, []) => {
            vm.obj_mut(o)?.bytes.clear();
            Void
        }
        ("java/io/ByteArrayOutputStream", "flush" | "close", _, []) => Void,
        ("java/io/FileInputStream", "<init>", _, [source]) => {
            let path = file_path_text(vm, *source)?;
            let data = vm
                .fs
                .read(&path)
                .map_err(|_| vm.exception("java/io/IOException"))?
                .ok_or_else(|| vm.exception("java/io/FileNotFoundException"))?;
            vm.obj_mut(o)?.bytes = data;
            vm.set(o, "#pos", I(0))?;
            let path_value = vm.string(&path)?;
            vm.set(o, "#path", path_value)?;
            Void
        }
        ("java/io/FileInputStream", "getChannel", _, []) => Null,
        ("java/io/FileOutputStream", "<init>", _, [source]) => {
            let path = file_path_text(vm, *source)?;
            vm.obj_mut(o)?.bytes.clear();
            let path_value = vm.string(&path)?;
            vm.set(o, "#path", path_value)?;
            vm.set(o, "#append", I(0))?;
            Void
        }
        ("java/io/FileOutputStream", "<init>", _, [source, I(append)]) => {
            let path = file_path_text(vm, *source)?;
            vm.obj_mut(o)?.bytes.clear();
            let path_value = vm.string(&path)?;
            vm.set(o, "#path", path_value)?;
            vm.set(o, "#append", I((*append != 0) as i32))?;
            Void
        }
        ("java/io/FileOutputStream", "write", _, [I(value)]) => {
            vm.obj_mut(o)?.bytes.push(*value as u8);
            Void
        }
        ("java/io/FileOutputStream", "write", _, [bytes]) => {
            let data = bytes_of(vm, *bytes)?;
            vm.obj_mut(o)?.bytes.extend_from_slice(&data);
            Void
        }
        ("java/io/FileOutputStream", "write", _, [bytes, I(off), I(len)]) => {
            let data = bytes_of(vm, *bytes)?;
            let start = (*off).max(0) as usize;
            let end = start.saturating_add((*len).max(0) as usize).min(data.len());
            vm.obj_mut(o)?.bytes.extend_from_slice(data.get(start..end).unwrap_or(&[]));
            Void
        }
        ("java/io/FileOutputStream", "flush" | "close", _, []) => {
            stream_flush(vm, o)?;
            Void
        }
        ("java/io/FileOutputStream", "getChannel", _, []) => Null,
        ("java/io/FileReader", "<init>", _, [source, ..]) => {
            let path = file_path_text(vm, *source)?;
            let data = vm
                .fs
                .read(&path)
                .map_err(|_| vm.exception("java/io/IOException"))?
                .ok_or_else(|| vm.exception("java/io/FileNotFoundException"))?;
            let text = String::from_utf8_lossy(&data).into_owned();
            let content = vm.string(&text)?;
            vm.set(o, "#content", content)?;
            vm.set(o, "#pos", I(0))?;
            let path_value = vm.string(&path)?;
            vm.set(o, "#path", path_value)?;
            Void
        }
        ("java/io/FileReader", "read", _, []) => I(reader_read(vm, o, None, 0, 0)?),
        ("java/io/FileReader", "read", _, [buffer]) => {
            let len = vm.obj(*buffer)?.elements.len() as i32;
            I(reader_read(vm, o, Some(*buffer), 0, len)?)
        }
        ("java/io/FileReader", "read", _, [buffer, I(off), I(len)]) => {
            I(reader_read(vm, o, Some(*buffer), *off, *len)?)
        }
        ("java/io/FileReader", "ready", _, []) => I(1),
        ("java/io/FileReader", "close", _, []) => Void,
        ("java/io/FileReader", "getEncoding", _, []) => vm.string("UTF-8")?,
        ("java/io/FileWriter", "<init>", _, [source]) => {
            let path = file_path_text(vm, *source)?;
            let path_value = vm.string(&path)?;
            vm.set(o, "#path", path_value)?;
            vm.set(o, "#append", I(0))?;
            Void
        }
        ("java/io/FileWriter", "<init>", _, [source, I(append)]) => {
            let path = file_path_text(vm, *source)?;
            let path_value = vm.string(&path)?;
            vm.set(o, "#path", path_value)?;
            vm.set(o, "#append", I((*append != 0) as i32))?;
            Void
        }
        ("java/io/FileWriter", "<init>", _, [source, ..]) => {
            let path = file_path_text(vm, *source)?;
            let path_value = vm.string(&path)?;
            vm.set(o, "#path", path_value)?;
            vm.set(o, "#append", I(0))?;
            Void
        }
        ("java/io/FileWriter", "write", _, [I(value)]) => {
            let text = char::from_u32(*value as u32).map(|c| c.to_string()).unwrap_or_default();
            writer_append(vm, o, &text)?;
            Void
        }
        ("java/io/FileWriter", "write", _, [chars]) if d.starts_with("([C") => {
            let mut text = String::new();
            for item in vm.obj(*chars)?.elements.clone() {
                if let Some(c) = char::from_u32(item.int()? as u32) {
                    text.push(c);
                }
            }
            writer_append(vm, o, &text)?;
            Void
        }
        ("java/io/FileWriter", "write", _, [chars, I(off), I(len)]) if d.starts_with("([C") => {
            let mut text = String::new();
            for item in vm.obj(*chars)?.elements.clone() {
                if let Some(c) = char::from_u32(item.int()? as u32) {
                    text.push(c);
                }
            }
            let chars: Vec<char> = text.chars().collect();
            let start = (*off).max(0) as usize;
            let end = start.saturating_add((*len).max(0) as usize).min(chars.len());
            let slice: String = chars.get(start..end).unwrap_or(&[]).iter().collect();
            writer_append(vm, o, &slice)?;
            Void
        }
        ("java/io/FileWriter", "write", _, [text]) if d.starts_with("(Ljava/lang/String;") => {
            let text = vm.text(*text)?.to_owned();
            writer_append(vm, o, &text)?;
            Void
        }
        ("java/io/FileWriter", "write", _, [text, I(off), I(len)]) if d.starts_with("(Ljava/lang/String;") => {
            let text = vm.text(*text)?.to_owned();
            let chars: Vec<char> = text.chars().collect();
            let start = (*off).max(0) as usize;
            let end = start.saturating_add((*len).max(0) as usize).min(chars.len());
            let slice: String = chars.get(start..end).unwrap_or(&[]).iter().collect();
            writer_append(vm, o, &slice)?;
            Void
        }
        ("java/io/FileWriter", "append", _, [value]) => {
            let text = vm.display(*value)?;
            writer_append(vm, o, &text)?;
            o
        }
        ("java/io/FileWriter", "flush" | "close", _, []) => {
            file_writer_flush(vm, o)?;
            Void
        }
        ("java/io/FileWriter", "getEncoding", _, []) => vm.string("UTF-8")?,
        ("java/io/PrintWriter", "<init>", _, [target]) => {
            let kind = vm.kind(*target).ok().map(str::to_owned);
            if kind.as_deref().is_some_and(|k| k == "java/io/File" || k == "java/lang/String") {
                let path = file_path_text(vm, *target)?;
                let path_value = vm.string(&path)?;
                vm.set(o, "#path", path_value)?;
                vm.set(o, "#append", I(0))?;
            } else {
                vm.set(o, "#out", *target)?;
            }
            Void
        }
        ("java/io/PrintWriter", "<init>", _, [target, I(append)]) => {
            let kind = vm.kind(*target).ok().map(str::to_owned);
            if kind.as_deref().is_some_and(|k| k == "java/io/File" || k == "java/lang/String") {
                let path = file_path_text(vm, *target)?;
                let path_value = vm.string(&path)?;
                vm.set(o, "#path", path_value)?;
                vm.set(o, "#append", I((*append != 0) as i32))?;
            } else {
                vm.set(o, "#out", *target)?;
            }
            Void
        }
        ("java/io/PrintWriter", "<init>", _, [target, ..]) => {
            let kind = vm.kind(*target).ok().map(str::to_owned);
            if kind.as_deref().is_some_and(|k| k == "java/io/File" || k == "java/lang/String") {
                let path = file_path_text(vm, *target)?;
                let path_value = vm.string(&path)?;
                vm.set(o, "#path", path_value)?;
                vm.set(o, "#append", I(0))?;
            } else {
                vm.set(o, "#out", *target)?;
            }
            Void
        }
        ("java/io/PrintWriter" | "java/io/PrintStream", "print", _, [value]) => {
            let text = print_text(vm, h, *value, d)?;
            print_write(vm, h, o, &text)?;
            Void
        }
        ("java/io/PrintWriter" | "java/io/PrintStream", "println", _, []) => {
            print_write(vm, h, o, "\n")?;
            Void
        }
        ("java/io/PrintWriter" | "java/io/PrintStream", "println", _, [value]) => {
            let mut text = print_text(vm, h, *value, d)?;
            text.push('\n');
            print_write(vm, h, o, &text)?;
            Void
        }
        ("java/io/PrintWriter" | "java/io/PrintStream", "printf" | "format", _, [locale, template, args]) => {
            let _ = locale;
            let template = vm.text(*template)?.to_owned();
            let values = vm.obj(*args)?.elements.clone();
            let text = format_java(vm, h, &template, &values)?;
            print_write(vm, h, o, &text)?;
            o
        }
        ("java/io/PrintWriter" | "java/io/PrintStream", "printf" | "format", _, [template, args]) => {
            let template = vm.text(*template)?.to_owned();
            let values = vm.obj(*args)?.elements.clone();
            let text = format_java(vm, h, &template, &values)?;
            print_write(vm, h, o, &text)?;
            o
        }
        ("java/io/PrintWriter", "write", _, [I(value)]) => {
            let text = char::from_u32(*value as u32).map(|c| c.to_string()).unwrap_or_default();
            print_write(vm, h, o, &text)?;
            Void
        }
        ("java/io/PrintWriter", "write", _, [chars]) if d.starts_with("([C") => {
            let mut text = String::new();
            for item in vm.obj(*chars)?.elements.clone() {
                if let Some(c) = char::from_u32(item.int()? as u32) {
                    text.push(c);
                }
            }
            print_write(vm, h, o, &text)?;
            Void
        }
        ("java/io/PrintWriter", "write", _, [chars, I(off), I(len)]) if d.starts_with("([C") => {
            let mut text = String::new();
            for item in vm.obj(*chars)?.elements.clone() {
                if let Some(c) = char::from_u32(item.int()? as u32) {
                    text.push(c);
                }
            }
            let chars: Vec<char> = text.chars().collect();
            let start = (*off).max(0) as usize;
            let end = start.saturating_add((*len).max(0) as usize).min(chars.len());
            let slice: String = chars.get(start..end).unwrap_or(&[]).iter().collect();
            print_write(vm, h, o, &slice)?;
            Void
        }
        ("java/io/PrintWriter", "write", _, [text]) if d.starts_with("(Ljava/lang/String;") => {
            let text = vm.text(*text)?.to_owned();
            print_write(vm, h, o, &text)?;
            Void
        }
        ("java/io/PrintWriter", "write", _, [text, I(off), I(len)]) if d.starts_with("(Ljava/lang/String;") => {
            let text = vm.text(*text)?.to_owned();
            let chars: Vec<char> = text.chars().collect();
            let start = (*off).max(0) as usize;
            let end = start.saturating_add((*len).max(0) as usize).min(chars.len());
            let slice: String = chars.get(start..end).unwrap_or(&[]).iter().collect();
            print_write(vm, h, o, &slice)?;
            Void
        }
        ("java/io/PrintStream", "write", _, [I(value)]) => {
            let data = [*value as u8];
            if let Some(out) = vm.obj(o)?.get("#out") {
                stream_write(vm, out, &data)?;
            } else if let Some(stream) = vm.obj(o)?.get("#stream") {
                let name = vm.text(stream)?.to_owned();
                h.write_stream(&name, &String::from_utf8_lossy(&data));
            } else {
                vm.obj_mut(o)?.bytes.extend_from_slice(&data);
            }
            Void
        }
        ("java/io/PrintStream", "write", _, [bytes]) => {
            let data = bytes_of(vm, *bytes)?;
            if let Some(out) = vm.obj(o)?.get("#out") {
                stream_write(vm, out, &data)?;
            } else if let Some(stream) = vm.obj(o)?.get("#stream") {
                let name = vm.text(stream)?.to_owned();
                h.write_stream(&name, &String::from_utf8_lossy(&data));
            } else {
                vm.obj_mut(o)?.bytes.extend_from_slice(&data);
            }
            Void
        }
        ("java/io/PrintStream", "write", _, [bytes, I(off), I(len)]) => {
            let data = bytes_of(vm, *bytes)?;
            let start = (*off).max(0) as usize;
            let end = start.saturating_add((*len).max(0) as usize).min(data.len());
            let slice = data.get(start..end).unwrap_or(&[]).to_vec();
            if let Some(out) = vm.obj(o)?.get("#out") {
                stream_write(vm, out, &slice)?;
            } else if let Some(stream) = vm.obj(o)?.get("#stream") {
                let name = vm.text(stream)?.to_owned();
                h.write_stream(&name, &String::from_utf8_lossy(&slice));
            } else {
                vm.obj_mut(o)?.bytes.extend_from_slice(&slice);
            }
            Void
        }
        ("java/io/PrintWriter" | "java/io/PrintStream", "append", _, [value]) => {
            let text = if d.starts_with("(C)") {
                char::from_u32(value.int()? as u32).map(|c| c.to_string()).unwrap_or_default()
            } else {
                print_text(vm, h, *value, d)?
            };
            print_write(vm, h, o, &text)?;
            o
        }
        ("java/io/PrintWriter" | "java/io/PrintStream", "append", _, [value, I(start), I(end)]) => {
            let text = if d.starts_with("(C") {
                char::from_u32(value.int()? as u32).map(|c| c.to_string()).unwrap_or_default()
            } else {
                print_text(vm, h, *value, d)?
            };
            let chars: Vec<char> = text.chars().collect();
            let start = (*start).max(0) as usize;
            let end = (*end).max(0) as usize;
            let slice: String = chars.get(start..end.min(chars.len())).unwrap_or(&[]).iter().collect();
            print_write(vm, h, o, &slice)?;
            o
        }
        ("java/io/PrintWriter" | "java/io/PrintStream", "flush" | "close", _, []) => {
            print_flush(vm, h, o)?;
            Void
        }
        ("java/io/PrintWriter" | "java/io/PrintStream", "checkError", _, []) => I(0),
        ("java/io/PrintStream", "<init>", _, [target]) => {
            let kind = vm.kind(*target).ok().map(str::to_owned);
            if kind.as_deref().is_some_and(|k| k == "java/io/File" || k == "java/lang/String") {
                let path = file_path_text(vm, *target)?;
                let path_value = vm.string(&path)?;
                vm.set(o, "#path", path_value)?;
                vm.set(o, "#append", I(0))?;
            } else {
                vm.set(o, "#out", *target)?;
            }
            Void
        }
        ("java/io/PrintStream", "<init>", _, [target, ..]) => {
            let kind = vm.kind(*target).ok().map(str::to_owned);
            if kind.as_deref().is_some_and(|k| k == "java/io/File" || k == "java/lang/String") {
                let path = file_path_text(vm, *target)?;
                let path_value = vm.string(&path)?;
                vm.set(o, "#path", path_value)?;
                vm.set(o, "#append", I(0))?;
            } else {
                vm.set(o, "#out", *target)?;
            }
            Void
        }
        ("java/io/BufferedReader", "<init>", _, [reader]) => {
            let kind = vm.kind(*reader).ok().map(str::to_owned);
            let is_reader = kind.as_deref().is_some_and(|k| is_a(k, "java/io/Reader"));
            let text = reader_remaining_text(vm, h, *reader)?;
            if is_reader {
                vm.set(o, "#source", *reader)?;
            }
            let content = vm.string(&text)?;
            vm.set(o, "#content", content)?;
            vm.set(o, "#pos", I(0))?;
            Void
        }
        ("java/io/BufferedReader", "<init>", _, [reader, _]) => {
            let kind = vm.kind(*reader).ok().map(str::to_owned);
            let is_reader = kind.as_deref().is_some_and(|k| is_a(k, "java/io/Reader"));
            let text = reader_remaining_text(vm, h, *reader)?;
            if is_reader {
                vm.set(o, "#source", *reader)?;
            }
            let content = vm.string(&text)?;
            vm.set(o, "#content", content)?;
            vm.set(o, "#pos", I(0))?;
            Void
        }
        ("java/io/BufferedWriter", "<init>", _, [writer]) => {
            vm.set(o, "#out", *writer)?;
            Void
        }
        ("java/io/BufferedWriter", "<init>", _, [writer, _]) => {
            vm.set(o, "#out", *writer)?;
            Void
        }
        ("java/io/InputStreamReader", "<init>", _, [input]) => {
            let data = stream_bytes(vm, *input)?;
            let text = String::from_utf8_lossy(&data).into_owned();
            let content = vm.string(&text)?;
            vm.set(o, "#content", content)?;
            vm.set(o, "#pos", I(0))?;
            Void
        }
        ("java/io/InputStreamReader", "<init>", _, [input, ..]) => {
            let data = stream_bytes(vm, *input)?;
            let text = String::from_utf8_lossy(&data).into_owned();
            let content = vm.string(&text)?;
            vm.set(o, "#content", content)?;
            vm.set(o, "#pos", I(0))?;
            Void
        }
        ("java/io/InputStreamReader", "read", _, []) => I(reader_read(vm, o, None, 0, 0)?),
        ("java/io/InputStreamReader", "read", _, [buffer]) => {
            let len = vm.obj(*buffer)?.elements.len() as i32;
            I(reader_read(vm, o, Some(*buffer), 0, len)?)
        }
        ("java/io/InputStreamReader", "read", _, [buffer, I(off), I(len)]) => {
            I(reader_read(vm, o, Some(*buffer), *off, *len)?)
        }
        ("java/io/InputStreamReader", "ready", _, []) => I(1),
        ("java/io/InputStreamReader", "close", _, []) => Void,
        ("java/io/InputStreamReader", "getEncoding", _, []) => vm.string("UTF-8")?,
        ("java/io/OutputStreamWriter", "<init>", _, [output]) => {
            vm.set(o, "#out", *output)?;
            Void
        }
        ("java/io/OutputStreamWriter", "<init>", _, [output, ..]) => {
            vm.set(o, "#out", *output)?;
            Void
        }
        ("java/io/OutputStreamWriter", "write", _, [I(value)]) => {
            let text = char::from_u32(*value as u32).map(|c| c.to_string()).unwrap_or_default();
            writer_append(vm, o, &text)?;
            Void
        }
        ("java/io/OutputStreamWriter", "write", _, [chars]) if d.starts_with("([C") => {
            let mut text = String::new();
            for item in vm.obj(*chars)?.elements.clone() {
                if let Some(c) = char::from_u32(item.int()? as u32) {
                    text.push(c);
                }
            }
            writer_append(vm, o, &text)?;
            Void
        }
        ("java/io/OutputStreamWriter", "write", _, [chars, I(off), I(len)]) if d.starts_with("([C") => {
            let mut text = String::new();
            for item in vm.obj(*chars)?.elements.clone() {
                if let Some(c) = char::from_u32(item.int()? as u32) {
                    text.push(c);
                }
            }
            let chars: Vec<char> = text.chars().collect();
            let start = (*off).max(0) as usize;
            let end = start.saturating_add((*len).max(0) as usize).min(chars.len());
            let slice: String = chars.get(start..end).unwrap_or(&[]).iter().collect();
            writer_append(vm, o, &slice)?;
            Void
        }
        ("java/io/OutputStreamWriter", "write", _, [text]) if d.starts_with("(Ljava/lang/String;") => {
            let text = vm.text(*text)?.to_owned();
            writer_append(vm, o, &text)?;
            Void
        }
        ("java/io/OutputStreamWriter", "write", _, [text, I(off), I(len)]) if d.starts_with("(Ljava/lang/String;") => {
            let text = vm.text(*text)?.to_owned();
            let chars: Vec<char> = text.chars().collect();
            let start = (*off).max(0) as usize;
            let end = start.saturating_add((*len).max(0) as usize).min(chars.len());
            let slice: String = chars.get(start..end).unwrap_or(&[]).iter().collect();
            writer_append(vm, o, &slice)?;
            Void
        }
        ("java/io/OutputStreamWriter", "flush" | "close", _, []) => {
            writer_flush(vm, o)?;
            Void
        }
        ("java/io/OutputStreamWriter", "getEncoding", _, []) => vm.string("UTF-8")?,
        ("java/io/BufferedInputStream", "<init>", _, [input]) => {
            vm.set(o, "#in", *input)?;
            Void
        }
        ("java/io/BufferedInputStream", "<init>", _, [input, _]) => {
            vm.set(o, "#in", *input)?;
            Void
        }
        ("java/io/BufferedInputStream", "read", _, []) => I(stream_read(vm, o, None, 0, 0)?),
        ("java/io/BufferedInputStream", "read", _, [buffer]) => {
            let len = vm.obj(*buffer)?.elements.len() as i32;
            I(stream_read(vm, o, Some(*buffer), 0, len)?)
        }
        ("java/io/BufferedInputStream", "read", _, [buffer, I(off), I(len)]) => {
            I(stream_read(vm, o, Some(*buffer), *off, *len)?)
        }
        ("java/io/BufferedInputStream", "available", _, []) => {
            let data = stream_bytes(vm, o)?;
            let pos = vm.obj(o)?.get("#pos").map(|v| v.int().unwrap_or(0)).unwrap_or(0).max(0) as usize;
            I(data.len().saturating_sub(pos) as i32)
        }
        ("java/io/BufferedInputStream", "close", _, []) => Void,
        ("java/io/BufferedInputStream", "markSupported", _, []) => I(1),
        ("java/io/BufferedInputStream", "mark" | "reset", _, _) => Void,
        ("java/io/BufferedOutputStream", "<init>", _, [output]) => {
            vm.set(o, "#out", *output)?;
            Void
        }
        ("java/io/BufferedOutputStream", "<init>", _, [output, _]) => {
            vm.set(o, "#out", *output)?;
            Void
        }
        ("java/io/BufferedOutputStream", "write", _, [I(value)]) => {
            let data = [*value as u8];
            stream_write(vm, o, &data)?;
            Void
        }
        ("java/io/BufferedOutputStream", "write", _, [bytes]) => {
            let data = bytes_of(vm, *bytes)?;
            stream_write(vm, o, &data)?;
            Void
        }
        ("java/io/BufferedOutputStream", "write", _, [bytes, I(off), I(len)]) => {
            let data = bytes_of(vm, *bytes)?;
            let start = (*off).max(0) as usize;
            let end = start.saturating_add((*len).max(0) as usize).min(data.len());
            stream_write(vm, o, data.get(start..end).unwrap_or(&[]))?;
            Void
        }
        ("java/io/BufferedOutputStream", "flush" | "close", _, []) => {
            stream_flush(vm, o)?;
            Void
        }
        ("java/io/DataInputStream", "<init>", _, [input]) => {
            vm.set(o, "#in", *input)?;
            Void
        }
        ("java/io/DataInputStream", "read", _, []) => I(stream_read(vm, o, None, 0, 0)?),
        ("java/io/DataInputStream", "read", _, [buffer]) => {
            let len = vm.obj(*buffer)?.elements.len() as i32;
            I(stream_read(vm, o, Some(*buffer), 0, len)?)
        }
        ("java/io/DataInputStream", "read", _, [buffer, I(off), I(len)]) => {
            I(stream_read(vm, o, Some(*buffer), *off, *len)?)
        }
        ("java/io/DataInputStream", "readByte" | "readUnsignedByte", _, []) => {
            let data = read_exact(vm, o, 1)?;
            I(if n == "readByte" { data[0] as i8 as i32 } else { i32::from(data[0]) })
        }
        ("java/io/DataInputStream", "readShort" | "readUnsignedShort", _, []) => {
            let data = read_exact(vm, o, 2)?;
            let value = i16::from_be_bytes([data[0], data[1]]);
            I(if n == "readShort" { i32::from(value) } else { i32::from(value as u16) })
        }
        ("java/io/DataInputStream", "readInt", _, []) => {
            let data = read_exact(vm, o, 4)?;
            I(i32::from_be_bytes([data[0], data[1], data[2], data[3]]))
        }
        ("java/io/DataInputStream", "readLong", _, []) => {
            let data = read_exact(vm, o, 8)?;
            J(i64::from_be_bytes([data[0], data[1], data[2], data[3], data[4], data[5], data[6], data[7]]))
        }
        ("java/io/DataInputStream", "readFloat", _, []) => {
            let data = read_exact(vm, o, 4)?;
            F(f32::from_be_bytes([data[0], data[1], data[2], data[3]]))
        }
        ("java/io/DataInputStream", "readDouble", _, []) => {
            let data = read_exact(vm, o, 8)?;
            D(f64::from_be_bytes([data[0], data[1], data[2], data[3], data[4], data[5], data[6], data[7]]))
        }
        ("java/io/DataInputStream", "readBoolean", _, []) => {
            let data = read_exact(vm, o, 1)?;
            I((data[0] != 0) as i32)
        }
        ("java/io/DataInputStream", "readChar", _, []) => {
            let data = read_exact(vm, o, 2)?;
            I(i32::from(u16::from_be_bytes([data[0], data[1]])))
        }
        ("java/io/DataInputStream", "readUTF", _, []) => {
            let length = read_exact(vm, o, 2)?;
            let length = usize::from(u16::from_be_bytes([length[0], length[1]]));
            let data = read_exact(vm, o, length)?;
            let text = String::from_utf8_lossy(&data).into_owned();
            vm.string(&text)?
        }
        ("java/io/DataInputStream", "readFully", _, [buffer]) => {
            let len = vm.obj(*buffer)?.elements.len();
            let data = read_exact(vm, o, len)?;
            let mut elements = vm.obj(*buffer)?.elements.clone();
            for (index, byte) in data.into_iter().enumerate() {
                elements[index] = I(i32::from(byte));
            }
            vm.obj_mut(*buffer)?.elements = elements;
            Void
        }
        ("java/io/DataInputStream", "readFully", _, [buffer, I(off), I(len)]) => {
            let data = read_exact(vm, o, (*len).max(0) as usize)?;
            let start = (*off).max(0) as usize;
            let mut elements = vm.obj(*buffer)?.elements.clone();
            for (index, byte) in data.into_iter().enumerate() {
                if let Some(slot) = elements.get_mut(start + index) {
                    *slot = I(i32::from(byte));
                }
            }
            vm.obj_mut(*buffer)?.elements = elements;
            Void
        }
        ("java/io/DataInputStream", "skipBytes", _, [I(count)]) => {
            let data = stream_bytes(vm, o)?;
            let pos = vm.obj(o)?.get("#pos").map(|v| v.int().unwrap_or(0)).unwrap_or(0).max(0) as usize;
            let next = pos.saturating_add((*count).max(0) as usize).min(data.len());
            vm.set(o, "#pos", I(next as i32))?;
            I((next - pos) as i32)
        }
        ("java/io/DataInputStream", "available", _, []) => {
            let data = stream_bytes(vm, o)?;
            let pos = vm.obj(o)?.get("#pos").map(|v| v.int().unwrap_or(0)).unwrap_or(0).max(0) as usize;
            I(data.len().saturating_sub(pos) as i32)
        }
        ("java/io/DataInputStream", "close", _, []) => Void,
        ("java/io/DataOutputStream", "<init>", _, [output]) => {
            vm.set(o, "#out", *output)?;
            vm.set(o, "#written", I(0))?;
            Void
        }
        ("java/io/DataOutputStream", "write", _, [I(value)]) => {
            let data = [*value as u8];
            stream_write(vm, o, &data)?;
            let written = vm.obj(o)?.get("#written").map(|v| v.int().unwrap_or(0)).unwrap_or(0);
            vm.set(o, "#written", I(written + 1))?;
            Void
        }
        ("java/io/DataOutputStream", "write", _, [bytes]) => {
            let data = bytes_of(vm, *bytes)?;
            stream_write(vm, o, &data)?;
            let written = vm.obj(o)?.get("#written").map(|v| v.int().unwrap_or(0)).unwrap_or(0);
            vm.set(o, "#written", I(written + data.len() as i32))?;
            Void
        }
        ("java/io/DataOutputStream", "write", _, [bytes, I(off), I(len)]) => {
            let data = bytes_of(vm, *bytes)?;
            let start = (*off).max(0) as usize;
            let end = start.saturating_add((*len).max(0) as usize).min(data.len());
            let slice = data.get(start..end).unwrap_or(&[]).to_vec();
            stream_write(vm, o, &slice)?;
            let written = vm.obj(o)?.get("#written").map(|v| v.int().unwrap_or(0)).unwrap_or(0);
            vm.set(o, "#written", I(written + slice.len() as i32))?;
            Void
        }
        ("java/io/DataOutputStream", "writeByte" | "writeBoolean", _, [I(value)]) => {
            let data = [if n == "writeBoolean" { (*value != 0) as u8 } else { *value as u8 }];
            stream_write(vm, o, &data)?;
            let written = vm.obj(o)?.get("#written").map(|v| v.int().unwrap_or(0)).unwrap_or(0);
            vm.set(o, "#written", I(written + 1))?;
            Void
        }
        ("java/io/DataOutputStream", "writeShort" | "writeChar", _, [I(value)]) => {
            let data = (*value as u16).to_be_bytes();
            stream_write(vm, o, &data)?;
            let written = vm.obj(o)?.get("#written").map(|v| v.int().unwrap_or(0)).unwrap_or(0);
            vm.set(o, "#written", I(written + 2))?;
            Void
        }
        ("java/io/DataOutputStream", "writeInt", _, [I(value)]) => {
            let data = value.to_be_bytes();
            stream_write(vm, o, &data)?;
            let written = vm.obj(o)?.get("#written").map(|v| v.int().unwrap_or(0)).unwrap_or(0);
            vm.set(o, "#written", I(written + 4))?;
            Void
        }
        ("java/io/DataOutputStream", "writeLong", _, [J(value)]) => {
            let data = value.to_be_bytes();
            stream_write(vm, o, &data)?;
            let written = vm.obj(o)?.get("#written").map(|v| v.int().unwrap_or(0)).unwrap_or(0);
            vm.set(o, "#written", I(written + 8))?;
            Void
        }
        ("java/io/DataOutputStream", "writeFloat", _, [F(value)]) => {
            let data = value.to_be_bytes();
            stream_write(vm, o, &data)?;
            let written = vm.obj(o)?.get("#written").map(|v| v.int().unwrap_or(0)).unwrap_or(0);
            vm.set(o, "#written", I(written + 4))?;
            Void
        }
        ("java/io/DataOutputStream", "writeDouble", _, [D(value)]) => {
            let data = value.to_be_bytes();
            stream_write(vm, o, &data)?;
            let written = vm.obj(o)?.get("#written").map(|v| v.int().unwrap_or(0)).unwrap_or(0);
            vm.set(o, "#written", I(written + 8))?;
            Void
        }
        ("java/io/DataOutputStream", "writeUTF", _, [text]) => {
            let text = vm.text(*text)?.to_owned();
            let bytes = text.as_bytes();
            let length = (bytes.len().min(65535) as u16).to_be_bytes();
            stream_write(vm, o, &length)?;
            stream_write(vm, o, &bytes[..bytes.len().min(65535)])?;
            let written = vm.obj(o)?.get("#written").map(|v| v.int().unwrap_or(0)).unwrap_or(0);
            vm.set(o, "#written", I(written + 2 + bytes.len().min(65535) as i32))?;
            Void
        }
        ("java/io/DataOutputStream", "size", _, []) => vm.obj(o)?.get("#written").unwrap_or(I(0)),
        ("java/io/DataOutputStream", "flush" | "close", _, []) => {
            stream_flush(vm, o)?;
            Void
        }
        ("java/io/Reader", "read", _, []) => I(reader_read(vm, o, None, 0, 0)?),
        ("java/io/Reader", "read", _, [buffer]) => {
            let len = vm.obj(*buffer)?.elements.len() as i32;
            I(reader_read(vm, o, Some(*buffer), 0, len)?)
        }
        ("java/io/Reader", "read", _, [buffer, I(off), I(len)]) => {
            I(reader_read(vm, o, Some(*buffer), *off, *len)?)
        }
        ("java/io/Reader", "ready", _, []) => I(1),
        ("java/io/Reader", "close", _, []) => Void,
        ("java/io/Writer", "write", _, [I(value)]) => {
            let text = char::from_u32(*value as u32).map(|c| c.to_string()).unwrap_or_default();
            writer_append(vm, o, &text)?;
            Void
        }
        ("java/io/Writer", "write", _, [chars]) if d.starts_with("([C") => {
            let mut text = String::new();
            for item in vm.obj(*chars)?.elements.clone() {
                if let Some(c) = char::from_u32(item.int()? as u32) {
                    text.push(c);
                }
            }
            writer_append(vm, o, &text)?;
            Void
        }
        ("java/io/Writer", "write", _, [chars, I(off), I(len)]) if d.starts_with("([C") => {
            let mut text = String::new();
            for item in vm.obj(*chars)?.elements.clone() {
                if let Some(c) = char::from_u32(item.int()? as u32) {
                    text.push(c);
                }
            }
            let chars: Vec<char> = text.chars().collect();
            let start = (*off).max(0) as usize;
            let end = start.saturating_add((*len).max(0) as usize).min(chars.len());
            let slice: String = chars.get(start..end).unwrap_or(&[]).iter().collect();
            writer_append(vm, o, &slice)?;
            Void
        }
        ("java/io/Writer", "write", _, [text]) if d.starts_with("(Ljava/lang/String;") => {
            let text = vm.text(*text)?.to_owned();
            writer_append(vm, o, &text)?;
            Void
        }
        ("java/io/Writer", "write", _, [text, I(off), I(len)]) if d.starts_with("(Ljava/lang/String;") => {
            let text = vm.text(*text)?.to_owned();
            let chars: Vec<char> = text.chars().collect();
            let start = (*off).max(0) as usize;
            let end = start.saturating_add((*len).max(0) as usize).min(chars.len());
            let slice: String = chars.get(start..end).unwrap_or(&[]).iter().collect();
            writer_append(vm, o, &slice)?;
            Void
        }
        ("java/io/Writer", "flush" | "close", _, []) => {
            writer_flush(vm, o)?;
            Void
        }
        (class, "readAllBytes", _, []) if is_a(class, "java/io/InputStream") => stream_read_all(vm, o)?,
        (class, "read", _, []) if is_a(class, "java/io/InputStream") => I(stream_read(vm, o, None, 0, 0)?),
        (class, "read", _, [buffer]) if is_a(class, "java/io/InputStream") => {
            let len = vm.obj(*buffer)?.elements.len() as i32;
            I(stream_read(vm, o, Some(*buffer), 0, len)?)
        }
        (class, "read", _, [buffer, I(off), I(len)]) if is_a(class, "java/io/InputStream") => {
            I(stream_read(vm, o, Some(*buffer), *off, *len)?)
        }
        (class, "skip", _, [J(count)]) if is_a(class, "java/io/InputStream") => {
            let data = stream_bytes(vm, o)?;
            let pos = vm.obj(o)?.get("#pos").map(|v| v.int().unwrap_or(0)).unwrap_or(0).max(0) as usize;
            let next = pos.saturating_add((*count).max(0) as usize).min(data.len());
            vm.set(o, "#pos", I(next as i32))?;
            J((next - pos) as i64)
        }
        (class, "transferTo", _, [out]) if is_a(class, "java/io/InputStream") => {
            let data = stream_read_all(vm, o)?;
            let bytes = bytes_of(vm, data)?;
            stream_write(vm, *out, &bytes)?;
            J(bytes.len() as i64)
        }
        (class, "close", _, []) if is_a(class, "java/io/InputStream") => Void,
        (class, "write", _, [I(value)]) if is_a(class, "java/io/OutputStream") => {
            stream_write(vm, o, &[*value as u8])?;
            Void
        }
        (class, "write", _, [bytes]) if is_a(class, "java/io/OutputStream") => {
            let data = bytes_of(vm, *bytes)?;
            stream_write(vm, o, &data)?;
            Void
        }
        (class, "write", _, [bytes, I(off), I(len)]) if is_a(class, "java/io/OutputStream") => {
            let data = bytes_of(vm, *bytes)?;
            let start = (*off).max(0) as usize;
            let end = start.saturating_add((*len).max(0) as usize).min(data.len());
            stream_write(vm, o, data.get(start..end).unwrap_or(&[]))?;
            Void
        }
        (class, "flush" | "close", _, []) if is_a(class, "java/io/OutputStream") => {
            stream_flush(vm, o)?;
            Void
        }
        (class, "read", _, []) if is_a(class, "java/io/Reader") => I(reader_read(vm, o, None, 0, 0)?),
        (class, "read", _, [buffer]) if is_a(class, "java/io/Reader") => {
            let len = vm.obj(*buffer)?.elements.len() as i32;
            I(reader_read(vm, o, Some(*buffer), 0, len)?)
        }
        (class, "read", _, [buffer, I(off), I(len)]) if is_a(class, "java/io/Reader") => {
            I(reader_read(vm, o, Some(*buffer), *off, *len)?)
        }
        (class, "ready", _, []) if is_a(class, "java/io/Reader") => I(1),
        (class, "close", _, []) if is_a(class, "java/io/Reader") => Void,
        (class, "write", _, [I(value)]) if is_a(class, "java/io/Writer") => {
            let text = char::from_u32(*value as u32).map(|c| c.to_string()).unwrap_or_default();
            writer_append(vm, o, &text)?;
            Void
        }
        (class, "write", _, [chars]) if is_a(class, "java/io/Writer") && d.starts_with("([C") => {
            let mut text = String::new();
            for item in vm.obj(*chars)?.elements.clone() {
                if let Some(c) = char::from_u32(item.int()? as u32) {
                    text.push(c);
                }
            }
            writer_append(vm, o, &text)?;
            Void
        }
        (class, "write", _, [chars, I(off), I(len)]) if is_a(class, "java/io/Writer") && d.starts_with("([C") => {
            let mut text = String::new();
            for item in vm.obj(*chars)?.elements.clone() {
                if let Some(c) = char::from_u32(item.int()? as u32) {
                    text.push(c);
                }
            }
            let chars: Vec<char> = text.chars().collect();
            let start = (*off).max(0) as usize;
            let end = start.saturating_add((*len).max(0) as usize).min(chars.len());
            let slice: String = chars.get(start..end).unwrap_or(&[]).iter().collect();
            writer_append(vm, o, &slice)?;
            Void
        }
        (class, "write", _, [text]) if is_a(class, "java/io/Writer") && d.starts_with("(Ljava/lang/String;") => {
            let text = vm.text(*text)?.to_owned();
            writer_append(vm, o, &text)?;
            Void
        }
        (class, "write", _, [text, I(off), I(len)]) if is_a(class, "java/io/Writer") && d.starts_with("(Ljava/lang/String;") => {
            let text = vm.text(*text)?.to_owned();
            let chars: Vec<char> = text.chars().collect();
            let start = (*off).max(0) as usize;
            let end = start.saturating_add((*len).max(0) as usize).min(chars.len());
            let slice: String = chars.get(start..end).unwrap_or(&[]).iter().collect();
            writer_append(vm, o, &slice)?;
            Void
        }
        (class, "flush" | "close", _, []) if is_a(class, "java/io/Writer") => {
            writer_flush(vm, o)?;
            Void
        }
        ("java/util/Objects", "requireNonNullElse", _, [v, default]) => if *v == Null { *default } else { *v },
        ("java/util/Objects", "requireNonNullElseGet", _, [v, supplier]) => {
            if *v != Null {
                *v
            } else {
                vm.apply(h, *supplier, &[])?
            }
        }
        ("java/util/Objects", "hash", _, values) => {
            let items: Vec<Value> = if values.len() == 1
                && vm.kind(values[0]).map(|k| k.starts_with('[')).unwrap_or(false)
            {
                vm.obj(values[0])?.elements.clone()
            } else {
                values.to_vec()
            };
            let mut result: i32 = 1;
            for item in items {
                result = result.wrapping_mul(31).wrapping_add(hash_value(vm, h, item)?);
            }
            I(result)
        }
        ("java/util/Objects", "hashCode", _, [v]) => I(hash_value(vm, h, *v)?),
        ("java/util/Objects", "toString", _, [v]) => {
            let text = if *v == Null { "null".to_owned() } else { vm.display(*v)? };
            vm.string(&text)?
        }
        ("java/util/Objects", "toString", _, [v, default]) => {
            let text = if *v == Null { vm.display(*default)? } else { vm.display(*v)? };
            vm.string(&text)?
        }
        ("java/util/Objects", "isNull", _, [v]) => I((*v == Null) as i32),
        ("java/util/Objects", "nonNull", _, [v]) => I((*v != Null) as i32),
        ("java/util/Objects", "compare", _, [x, y, comparator]) => {
            I(comparator_compare(vm, h, *comparator, *x, *y)?)
        }
        ("java/util/Objects", "checkIndex", _, [I(index), I(length)]) => {
            if *length < 0 || *index < 0 || *index >= *length {
                return Err(vm.exception("java/lang/IndexOutOfBoundsException"));
            }
            I(*index)
        }
        ("java/util/Objects", "checkFromToIndex", _, [I(from), I(to), I(length)]) => {
            if *length < 0 || *from < 0 || *from > *to || *to > *length {
                return Err(vm.exception("java/lang/IndexOutOfBoundsException"));
            }
            I(*from)
        }
        ("java/util/Objects", "checkFromIndexSize", _, [I(from), I(size), I(length)]) => {
            if *length < 0 || *from < 0 || *size < 0 || (*from as i64) + (*size as i64) > *length as i64 {
                return Err(vm.exception("java/lang/IndexOutOfBoundsException"));
            }
            I(*from)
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
        ("java/lang/Object", "equals", "(Ljava/lang/Object;)Z", [x]) => {
            if o == *x {
                I(1)
            } else {
                let kind = vm.kind(o)?.to_owned();
                if kind != "java/lang/Object" && !vm.classes.contains(&kind) {
                    match vm.call(h, o, &Method::new(&kind, "equals", "(Ljava/lang/Object;)Z"), &[*x]) {
                        Ok(I(value)) => I(value),
                        _ => I(0),
                    }
                } else {
                    I(0)
                }
            }
        }
        ("java/lang/String", "equals", "(Ljava/lang/Object;)Z", [x]) => {
            let equal = *x != Null
                && vm.kind(*x).ok() == Some("java/lang/String")
                && vm.text(o)? == vm.text(*x)?;
            I(equal as i32)
        }
        ("java/lang/String", "contentEquals", _, [x]) => {
            let equal = *x != Null && vm.display(o)? == vm.display(*x)?;
            I(equal as i32)
        }
        ("java/lang/String", "hashCode", "()I", []) => I(java_string_hash(vm.text(o)?)),
        ("java/lang/String", "toString", "()Ljava/lang/String;", []) => {
            vm.string(&vm.display(o)?)?
        }
        ("java/lang/Object", "toString", "()Ljava/lang/String;", []) => {
            let kind = vm.kind(o)?.to_owned();
            let text = if kind.starts_with('[') {
                let class = kind.replace('/', ".");
                let hash = vm.identity_hash(o)?;
                format!("{class}@{hash:x}")
            } else {
                match vm.display(o) {
                    Ok(text) => text,
                    Err(_) => {
                        let class = kind.replace('/', ".");
                        let hash = match vm.call(h, o, &Method::new(&kind, "hashCode", "()I"), &[]) {
                            Ok(I(value)) => value,
                            Ok(_) => vm.identity_hash(o)?,
                            Err(err)
                                if err.exception.is_none()
                                    && err.to_string().starts_with("unbound ") =>
                            {
                                vm.identity_hash(o)?
                            }
                            Err(err) => return Err(err),
                        };
                        format!("{class}@{hash:x}")
                    }
                }
            };
            vm.string(&text)?
        }
        ("java/lang/Object", "hashCode", "()I", []) => I(vm.identity_hash(o)?),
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
                let mut error = vm.exception("java/lang/NullPointerException");
                if let Some(message) = a.get(1).copied()
                    && message != Null
                    && let Some(exception) = error.exception
                {
                    let text = vm.display(message).unwrap_or_default();
                    let text = vm.string(&text)?;
                    let _ = vm.set(exception, "#message", text);
                }
                return Err(error);
            }
        }
        ("java/util/Objects", "equals", _, [x, y]) => I(equals_value(vm, h, *x, *y)? as i32),
        ("java/lang/String", "equalsIgnoreCase", _, [x]) => {
            let equal = *x != Null
                && vm.kind(*x).ok() == Some("java/lang/String")
                && vm.text(o)?.to_lowercase() == vm.text(*x)?.to_lowercase();
            I(equal as i32)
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
            I(java_string_compare(&a, &b))
        }
        ("java/lang/String", "compareToIgnoreCase", _, [x]) => {
            let a = vm.text(o)?.to_lowercase();
            let b = vm.text(*x)?.to_lowercase();
            I(java_string_compare(&a, &b))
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
            let s = if matches!(x, Ref(_))
                && (d.starts_with("(Ljava/lang/Object;") || d.starts_with("(Ljava/lang/CharSequence;"))
            {
                value_to_string(vm, h, *x)?
            } else {
                append_value_text(vm, *x, d)?
            };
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
        ("java/lang/Math", "min", _, [F(x), F(y)]) => F(java_min_f32(*x, *y)),
        ("java/lang/Math", "min", _, [D(x), D(y)]) => D(java_min_f64(*x, *y)),
        ("java/lang/Math", "max", _, [I(x), I(y)]) => I(*x.max(y)),
        ("java/lang/Math", "max", _, [J(x), J(y)]) => J(*x.max(y)),
        ("java/lang/Math", "max", _, [F(x), F(y)]) => F(java_max_f32(*x, *y)),
        ("java/lang/Math", "max", _, [D(x), D(y)]) => D(java_max_f64(*x, *y)),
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
        ("java/lang/Math", "floorMod", _, [I(x), I(y)]) => {
            if *y == 0 {
                return Err(vm.exception("java/lang/ArithmeticException"));
            }
            I(x.rem_euclid(*y))
        }
        ("java/lang/Math", "floorMod", _, [J(x), J(y)]) => {
            if *y == 0 {
                return Err(vm.exception("java/lang/ArithmeticException"));
            }
            J(x.rem_euclid(*y))
        }
        ("java/lang/Math", "floorDiv", _, [I(x), I(y)]) => {
            if *y == 0 {
                return Err(vm.exception("java/lang/ArithmeticException"));
            }
            I(x.div_euclid(*y))
        }
        ("java/lang/Math", "floorDiv", _, [J(x), J(y)]) => {
            if *y == 0 {
                return Err(vm.exception("java/lang/ArithmeticException"));
            }
            J(x.div_euclid(*y))
        }
        ("java/lang/Math", "clamp", _, [I(v), I(lo), I(hi)]) => I((*v).clamp(*lo, *hi)),
        ("java/lang/Math", "clamp", _, [J(v), J(lo), J(hi)]) => J((*v).clamp(*lo, *hi)),
        ("java/lang/Math", "clamp", _, [F(v), F(lo), F(hi)]) => F(v.clamp(*lo, *hi)),
        ("java/lang/Math", "clamp", _, [D(v), D(lo), D(hi)]) => D(v.clamp(*lo, *hi)),
        ("java/lang/Math", "PI", _, []) => D(std::f64::consts::PI),
        ("java/lang/Math", "E", _, []) => D(std::f64::consts::E),
        ("java/lang/Math", "random", _, []) => D(math_random(h)),
        ("java/lang/Math", "hypot", _, [D(x), D(y)]) => D(x.hypot(*y)),
        ("java/lang/Math", "signum", _, [D(x)]) => D(if x.is_nan() { f64::NAN } else if *x == 0.0 { *x } else if *x > 0.0 { 1.0 } else { -1.0 }),
        ("java/lang/Math", "signum", _, [F(x)]) => F(if x.is_nan() { f32::NAN } else if *x == 0.0 { *x } else if *x > 0.0 { 1.0 } else { -1.0 }),
        ("java/lang/Math", "copySign", _, [D(x), D(y)]) => D(x.copysign(*y)),
        ("java/lang/Math", "copySign", _, [F(x), F(y)]) => F(x.copysign(*y)),
        ("java/lang/Math", "nextAfter", _, [D(x), D(y)]) => D(java_next_after_f64(*x, *y)),
        ("java/lang/Math", "nextAfter", _, [F(x), D(y)]) => F(java_next_after_f32(*x, *y as f32)),
        ("java/lang/Math", "nextUp", _, [D(x)]) => D(x.next_up()),
        ("java/lang/Math", "nextUp", _, [F(x)]) => F(x.next_up()),
        ("java/lang/Math", "nextDown", _, [D(x)]) => D(x.next_down()),
        ("java/lang/Math", "nextDown", _, [F(x)]) => F(x.next_down()),
        ("java/lang/Math", "ulp", _, [D(x)]) => D(x.abs().next_up() - x.abs()),
        ("java/lang/Math", "ulp", _, [F(x)]) => F(x.abs().next_up() - x.abs()),
        ("java/lang/Math", "rint", _, [D(x)]) => D(x.round_ties_even()),
        ("java/lang/Math", "cbrt", _, [D(x)]) => D(x.cbrt()),
        ("java/lang/Math", "expm1", _, [D(x)]) => D(x.exp_m1()),
        ("java/lang/Math", "log1p", _, [D(x)]) => D(x.ln_1p()),
        ("java/lang/Math", "sinh", _, [D(x)]) => D(x.sinh()),
        ("java/lang/Math", "cosh", _, [D(x)]) => D(x.cosh()),
        ("java/lang/Math", "tanh", _, [D(x)]) => D(x.tanh()),
        ("java/lang/Math", "IEEEremainder", _, [D(x), D(y)]) => D(x - (x / y).round_ties_even() * y),
        ("java/lang/Math", "getExponent", _, [D(x)]) => I(((x.to_bits() >> 52) & 0x7ff) as i32 - 1023),
        ("java/lang/Math", "getExponent", _, [F(x)]) => I(((x.to_bits() >> 23) & 0xff) as i32 - 127),
        ("java/lang/Math", "scalb", _, [D(x), I(n)]) => D(x * 2f64.powi(*n)),
        ("java/lang/Math", "scalb", _, [F(x), I(n)]) => F(x * 2f32.powi(*n)),
        ("java/lang/Math", "fma", _, [D(x), D(y), D(z)]) => D(x.mul_add(*y, *z)),
        ("java/lang/Math", "fma", _, [F(x), F(y), F(z)]) => F(x.mul_add(*y, *z)),
        ("java/lang/Math", "toIntExact", _, [J(x)]) => {
            let value = i32::try_from(*x).map_err(|_| vm.exception("java/lang/ArithmeticException"))?;
            I(value)
        }
        ("java/lang/Math", "addExact", _, [I(x), I(y)]) => I(x.checked_add(*y).ok_or_else(|| vm.exception("java/lang/ArithmeticException"))?),
        ("java/lang/Math", "addExact", _, [J(x), J(y)]) => J(x.checked_add(*y).ok_or_else(|| vm.exception("java/lang/ArithmeticException"))?),
        ("java/lang/Math", "subtractExact", _, [I(x), I(y)]) => I(x.checked_sub(*y).ok_or_else(|| vm.exception("java/lang/ArithmeticException"))?),
        ("java/lang/Math", "subtractExact", _, [J(x), J(y)]) => J(x.checked_sub(*y).ok_or_else(|| vm.exception("java/lang/ArithmeticException"))?),
        ("java/lang/Math", "multiplyExact", _, [I(x), I(y)]) => I(x.checked_mul(*y).ok_or_else(|| vm.exception("java/lang/ArithmeticException"))?),
        ("java/lang/Math", "multiplyExact", _, [J(x), J(y)]) => J(x.checked_mul(*y).ok_or_else(|| vm.exception("java/lang/ArithmeticException"))?),
        ("java/lang/Math", "negateExact", _, [I(x)]) => I(x.checked_neg().ok_or_else(|| vm.exception("java/lang/ArithmeticException"))?),
        ("java/lang/Math", "negateExact", _, [J(x)]) => J(x.checked_neg().ok_or_else(|| vm.exception("java/lang/ArithmeticException"))?),
        ("java/lang/Math", "incrementExact", _, [I(x)]) => I(x.checked_add(1).ok_or_else(|| vm.exception("java/lang/ArithmeticException"))?),
        ("java/lang/Math", "incrementExact", _, [J(x)]) => J(x.checked_add(1).ok_or_else(|| vm.exception("java/lang/ArithmeticException"))?),
        ("java/lang/Math", "decrementExact", _, [I(x)]) => I(x.checked_sub(1).ok_or_else(|| vm.exception("java/lang/ArithmeticException"))?),
        ("java/lang/Math", "decrementExact", _, [J(x)]) => J(x.checked_sub(1).ok_or_else(|| vm.exception("java/lang/ArithmeticException"))?),
        ("java/lang/Integer", "MAX_VALUE", _, []) => I(i32::MAX),
        ("java/lang/Integer", "MIN_VALUE", _, []) => I(i32::MIN),
        ("java/lang/Integer", "SIZE", _, []) => I(32),
        ("java/lang/Integer", "BYTES", _, []) => I(4),
        ("java/lang/Long", "MAX_VALUE", _, []) => J(i64::MAX),
        ("java/lang/Long", "MIN_VALUE", _, []) => J(i64::MIN),
        ("java/lang/Long", "SIZE", _, []) => I(64),
        ("java/lang/Long", "BYTES", _, []) => I(8),
        ("java/lang/Short", "MAX_VALUE", _, []) => I(i16::MAX as i32),
        ("java/lang/Short", "MIN_VALUE", _, []) => I(i16::MIN as i32),
        ("java/lang/Short", "SIZE", _, []) => I(16),
        ("java/lang/Short", "BYTES", _, []) => I(2),
        ("java/lang/Byte", "MAX_VALUE", _, []) => I(i8::MAX as i32),
        ("java/lang/Byte", "MIN_VALUE", _, []) => I(i8::MIN as i32),
        ("java/lang/Byte", "SIZE", _, []) => I(8),
        ("java/lang/Byte", "BYTES", _, []) => I(1),
        ("java/lang/Character", "MAX_VALUE", _, []) => I(0xFFFF),
        ("java/lang/Character", "MIN_VALUE", _, []) => I(0),
        ("java/lang/Character", "MAX_CODE_POINT", _, []) => I(0x10FFFF),
        ("java/lang/Character", "MIN_CODE_POINT", _, []) => I(0),
        ("java/lang/Character", "MIN_SUPPLEMENTARY_CODE_POINT", _, []) => I(0x10000),
        ("java/lang/Character", "MIN_HIGH_SURROGATE", _, []) => I(0xD800),
        ("java/lang/Character", "MAX_HIGH_SURROGATE", _, []) => I(0xDBFF),
        ("java/lang/Character", "MIN_LOW_SURROGATE", _, []) => I(0xDC00),
        ("java/lang/Character", "MAX_LOW_SURROGATE", _, []) => I(0xDFFF),
        ("java/lang/Character", "MIN_SURROGATE", _, []) => I(0xD800),
        ("java/lang/Character", "MAX_SURROGATE", _, []) => I(0xDFFF),
        ("java/lang/Character", "SURROGATE_MIN", _, []) => I(0xD800),
        ("java/lang/Character", "SURROGATE_MAX", _, []) => I(0xDFFF),
        ("java/lang/Character", "SIZE", _, []) => I(16),
        ("java/lang/Character", "BYTES", _, []) => I(2),
        ("java/lang/Double", "MAX_VALUE", _, []) => D(f64::MAX),
        ("java/lang/Double", "MIN_VALUE", _, []) => D(f64::MIN_POSITIVE),
        ("java/lang/Double", "MIN_NORMAL", _, []) => D(f64::MIN_POSITIVE),
        ("java/lang/Double", "POSITIVE_INFINITY", _, []) => D(f64::INFINITY),
        ("java/lang/Double", "NEGATIVE_INFINITY", _, []) => D(f64::NEG_INFINITY),
        ("java/lang/Double", "NaN", _, []) => D(f64::NAN),
        ("java/lang/Double", "MAX_EXPONENT", _, []) => I(1023),
        ("java/lang/Double", "MIN_EXPONENT", _, []) => I(-1022),
        ("java/lang/Double", "SIZE", _, []) => I(64),
        ("java/lang/Double", "BYTES", _, []) => I(8),
        ("java/lang/Float", "MAX_VALUE", _, []) => F(f32::MAX),
        ("java/lang/Float", "MIN_VALUE", _, []) => F(f32::MIN_POSITIVE),
        ("java/lang/Float", "MIN_NORMAL", _, []) => F(f32::MIN_POSITIVE),
        ("java/lang/Float", "POSITIVE_INFINITY", _, []) => F(f32::INFINITY),
        ("java/lang/Float", "NEGATIVE_INFINITY", _, []) => F(f32::NEG_INFINITY),
        ("java/lang/Float", "NaN", _, []) => F(f32::NAN),
        ("java/lang/Float", "MAX_EXPONENT", _, []) => I(127),
        ("java/lang/Float", "MIN_EXPONENT", _, []) => I(-126),
        ("java/lang/Float", "SIZE", _, []) => I(32),
        ("java/lang/Float", "BYTES", _, []) => I(4),
        ("java/lang/Integer" | "java/lang/Short" | "java/lang/Byte" | "java/lang/Character" | "java/lang/Boolean", "<init>", _, [v]) => {
            let value = if vm.kind(*v).ok() == Some("java/lang/String") {
                let text = vm.text(*v)?.to_owned();
                match c {
                    "java/lang/Integer" => I(parse_int_radix(vm, &text, 10)?),
                    "java/lang/Short" => {
                        let parsed = parse_int_radix(vm, &text, 10)?;
                        I(i16::try_from(parsed).map_err(|_| vm.exception("java/lang/NumberFormatException"))? as i32)
                    }
                    "java/lang/Byte" => {
                        let parsed = parse_int_radix(vm, &text, 10)?;
                        I(i8::try_from(parsed).map_err(|_| vm.exception("java/lang/NumberFormatException"))? as i32)
                    }
                    "java/lang/Boolean" => I(text.eq_ignore_ascii_case("true") as i32),
                    _ => return Err(vm.exception("java/lang/NumberFormatException")),
                }
            } else {
                *v
            };
            vm.set(o, "#value", value)?;
            Void
        }
        ("java/lang/Long", "<init>", _, [v]) => {
            let value = if vm.kind(*v).ok() == Some("java/lang/String") {
                let text = vm.text(*v)?.to_owned();
                J(parse_long_radix(vm, &text, 10)?)
            } else {
                J(v.long()?)
            };
            vm.set(o, "#value", value)?;
            Void
        }
        ("java/lang/Float", "<init>", _, [v]) => {
            let value = if vm.kind(*v).ok() == Some("java/lang/String") {
                let text = vm.text(*v)?.to_owned();
                F(text.parse().map_err(|_| vm.exception("java/lang/NumberFormatException"))?)
            } else {
                F(v.float()?)
            };
            vm.set(o, "#value", value)?;
            Void
        }
        ("java/lang/Double", "<init>", _, [v]) => {
            let value = if vm.kind(*v).ok() == Some("java/lang/String") {
                let text = vm.text(*v)?.to_owned();
                D(text.parse().map_err(|_| vm.exception("java/lang/NumberFormatException"))?)
            } else {
                D(v.double()?)
            };
            vm.set(o, "#value", value)?;
            Void
        }
        ("java/lang/Integer", "valueOf", _, [v]) if vm.kind(*v).ok() == Some("java/lang/String") => {
            let text = vm.text(*v)?.to_owned();
            let value = parse_int_radix(vm, &text, 10)?;
            box_primitive(vm, c, I(value))?
        }
        ("java/lang/Integer", "valueOf", _, [v, I(radix)]) if vm.kind(*v).ok() == Some("java/lang/String") => {
            let text = vm.text(*v)?.to_owned();
            let value = parse_int_radix(vm, &text, *radix as u32)?;
            box_primitive(vm, c, I(value))?
        }
        ("java/lang/Long", "valueOf", _, [v]) if vm.kind(*v).ok() == Some("java/lang/String") => {
            let text = vm.text(*v)?.to_owned();
            let value = parse_long_radix(vm, &text, 10)?;
            box_primitive(vm, c, J(value))?
        }
        ("java/lang/Long", "valueOf", _, [v, I(radix)]) if vm.kind(*v).ok() == Some("java/lang/String") => {
            let text = vm.text(*v)?.to_owned();
            let value = parse_long_radix(vm, &text, *radix as u32)?;
            box_primitive(vm, c, J(value))?
        }
        ("java/lang/Short", "valueOf", _, [v]) if vm.kind(*v).ok() == Some("java/lang/String") => {
            let text = vm.text(*v)?.to_owned();
            let parsed = parse_int_radix(vm, &text, 10)?;
            let value = i16::try_from(parsed).map_err(|_| vm.exception("java/lang/NumberFormatException"))?;
            box_primitive(vm, c, I(value as i32))?
        }
        ("java/lang/Byte", "valueOf", _, [v]) if vm.kind(*v).ok() == Some("java/lang/String") => {
            let text = vm.text(*v)?.to_owned();
            let parsed = parse_int_radix(vm, &text, 10)?;
            let value = i8::try_from(parsed).map_err(|_| vm.exception("java/lang/NumberFormatException"))?;
            box_primitive(vm, c, I(value as i32))?
        }
        ("java/lang/Double", "valueOf", _, [v]) if vm.kind(*v).ok() == Some("java/lang/String") => {
            let text = vm.text(*v)?.to_owned();
            let value = text.parse().map_err(|_| vm.exception("java/lang/NumberFormatException"))?;
            box_primitive(vm, c, D(value))?
        }
        ("java/lang/Float", "valueOf", _, [v]) if vm.kind(*v).ok() == Some("java/lang/String") => {
            let text = vm.text(*v)?.to_owned();
            let value = text.parse().map_err(|_| vm.exception("java/lang/NumberFormatException"))?;
            box_primitive(vm, c, F(value))?
        }
        ("java/lang/Boolean", "valueOf", _, [v]) if vm.kind(*v).ok() == Some("java/lang/String") => {
            let text = vm.text(*v)?.to_owned();
            box_primitive(vm, c, I(text.eq_ignore_ascii_case("true") as i32))?
        }
        ("java/lang/Integer", "parseInt", _, [v]) => {
            let text = vm.text(*v)?.to_owned();
            I(parse_int_radix(vm, &text, 10)?)
        }
        ("java/lang/Integer", "parseInt", _, [v, I(radix)]) => {
            let text = vm.text(*v)?.to_owned();
            I(parse_int_radix(vm, &text, *radix as u32)?)
        }
        ("java/lang/Integer", "parseUnsignedInt", _, [v]) => {
            let text = vm.text(*v)?.to_owned();
            I(parse_unsigned_int(vm, &text, 10)?)
        }
        ("java/lang/Integer", "parseUnsignedInt", _, [v, I(radix)]) => {
            let text = vm.text(*v)?.to_owned();
            I(parse_unsigned_int(vm, &text, *radix as u32)?)
        }
        ("java/lang/Long", "parseLong", _, [v]) => {
            let text = vm.text(*v)?.to_owned();
            J(parse_long_radix(vm, &text, 10)?)
        }
        ("java/lang/Long", "parseLong", _, [v, I(radix)]) => {
            let text = vm.text(*v)?.to_owned();
            J(parse_long_radix(vm, &text, *radix as u32)?)
        }
        ("java/lang/Long", "parseUnsignedLong", _, [v]) => {
            let text = vm.text(*v)?.to_owned();
            J(parse_unsigned_long(vm, &text, 10)?)
        }
        ("java/lang/Long", "parseUnsignedLong", _, [v, I(radix)]) => {
            let text = vm.text(*v)?.to_owned();
            J(parse_unsigned_long(vm, &text, *radix as u32)?)
        }
        ("java/lang/Short", "parseShort", _, [v]) => {
            let text = vm.text(*v)?.to_owned();
            let parsed = parse_int_radix(vm, &text, 10)?;
            I(i16::try_from(parsed).map_err(|_| vm.exception("java/lang/NumberFormatException"))? as i32)
        }
        ("java/lang/Byte", "parseByte", _, [v]) => {
            let text = vm.text(*v)?.to_owned();
            let parsed = parse_int_radix(vm, &text, 10)?;
            I(i8::try_from(parsed).map_err(|_| vm.exception("java/lang/NumberFormatException"))? as i32)
        }
        ("java/lang/Double", "parseDouble", _, [v]) => D(vm.text(*v)?.parse().map_err(|_| vm.exception("java/lang/NumberFormatException"))?),
        ("java/lang/Float", "parseFloat", _, [v]) => F(vm.text(*v)?.parse().map_err(|_| vm.exception("java/lang/NumberFormatException"))?),
        ("java/lang/Boolean", "parseBoolean", _, [v]) => I(vm.text(*v)?.eq_ignore_ascii_case("true") as i32),
        ("java/lang/Integer", "toString", _, [I(v)]) => vm.string(&v.to_string())?,
        ("java/lang/Integer", "toString", _, [I(v), I(radix)]) => vm.string(&radix_string(i64::from(*v), *radix as u32))?,
        ("java/lang/Long", "toString", _, [J(v)]) => vm.string(&v.to_string())?,
        ("java/lang/Long", "toString", _, [J(v), I(radix)]) => vm.string(&radix_string(*v, *radix as u32))?,
        ("java/lang/Short", "toString", _, [I(v)]) => vm.string(&(*v as i16).to_string())?,
        ("java/lang/Byte", "toString", _, [I(v)]) => vm.string(&(*v as i8).to_string())?,
        ("java/lang/Character", "toString", _, [I(v)]) => vm.string(&char::from_u32(*v as u32).map(|c| c.to_string()).unwrap_or_default())?,
        ("java/lang/Boolean", "toString", _, [I(v)]) => vm.string(if *v != 0 { "true" } else { "false" })?,
        ("java/lang/Double", "toString", _, [D(v)]) => vm.string(&super::java_double_string(*v))?,
        ("java/lang/Float", "toString", _, [F(v)]) => vm.string(&super::java_float_string(*v))?,
        ("java/lang/Integer" | "java/lang/Short" | "java/lang/Byte" | "java/lang/Character" | "java/lang/Boolean", "toString", _, []) => {
            let value = vm.obj(o)?.get("#value").unwrap_or(I(0));
            let text = match c {
                "java/lang/Character" => char::from_u32(value.int()? as u32).map(|c| c.to_string()).unwrap_or_default(),
                "java/lang/Boolean" => if value.boolean()? { "true".into() } else { "false".into() },
                "java/lang/Short" => (value.int()? as i16).to_string(),
                "java/lang/Byte" => (value.int()? as i8).to_string(),
                _ => value.int()?.to_string(),
            };
            vm.string(&text)?
        }
        ("java/lang/Long", "toString", _, []) => vm.string(&vm.obj(o)?.get("#value").unwrap_or(J(0)).long()?.to_string())?,
        ("java/lang/Double", "toString", _, []) => vm.string(&super::java_double_string(vm.obj(o)?.get("#value").unwrap_or(D(0.0)).double()?))?,
        ("java/lang/Float", "toString", _, []) => vm.string(&super::java_float_string(vm.obj(o)?.get("#value").unwrap_or(F(0.0)).float()?))?,
        ("java/lang/Integer" | "java/lang/Short" | "java/lang/Byte" | "java/lang/Character", "equals", _, [other]) => {
            let equal = *other != Null && vm.kind(*other).ok() == Some(c) && vm.obj(o)?.get("#value") == vm.obj(*other)?.get("#value");
            I(equal as i32)
        }
        ("java/lang/Boolean", "equals", _, [other]) => {
            let equal = *other != Null && vm.kind(*other).ok() == Some(c)
                && vm.obj(o)?.get("#value").map(|v| v.boolean().unwrap_or(false)).unwrap_or(false)
                    == vm.obj(*other)?.get("#value").map(|v| v.boolean().unwrap_or(false)).unwrap_or(false);
            I(equal as i32)
        }
        ("java/lang/Long", "equals", _, [other]) => {
            let equal = *other != Null && vm.kind(*other).ok() == Some(c)
                && vm.obj(o)?.get("#value").map(|v| v.long().unwrap_or(0)).unwrap_or(0)
                    == vm.obj(*other)?.get("#value").map(|v| v.long().unwrap_or(0)).unwrap_or(0);
            I(equal as i32)
        }
        ("java/lang/Float", "equals", _, [other]) => {
            let equal = *other != Null && vm.kind(*other).ok() == Some(c)
                && java_float_bits(vm.obj(o)?.get("#value").map(|v| v.float().unwrap_or(0.0)).unwrap_or(0.0))
                    == java_float_bits(vm.obj(*other)?.get("#value").map(|v| v.float().unwrap_or(0.0)).unwrap_or(0.0));
            I(equal as i32)
        }
        ("java/lang/Double", "equals", _, [other]) => {
            let equal = *other != Null && vm.kind(*other).ok() == Some(c)
                && java_double_bits(vm.obj(o)?.get("#value").map(|v| v.double().unwrap_or(0.0)).unwrap_or(0.0))
                    == java_double_bits(vm.obj(*other)?.get("#value").map(|v| v.double().unwrap_or(0.0)).unwrap_or(0.0));
            I(equal as i32)
        }
        ("java/lang/Integer" | "java/lang/Short" | "java/lang/Byte" | "java/lang/Character", "hashCode", _, []) => {
            let value = vm.obj(o)?.get("#value").unwrap_or(I(0)).int()?;
            I(match c { "java/lang/Short" => i32::from(value as i16), "java/lang/Byte" => i32::from(value as i8), _ => value })
        }
        ("java/lang/Boolean", "hashCode", _, []) => I(if vm.obj(o)?.get("#value").map(|v| v.boolean().unwrap_or(false)).unwrap_or(false) { 1231 } else { 1237 }),
        ("java/lang/Long", "hashCode", _, []) => { let v = vm.obj(o)?.get("#value").unwrap_or(J(0)).long()?; I((v ^ (v >> 32)) as i32) }
        ("java/lang/Float", "hashCode", _, []) => I(java_float_bits(vm.obj(o)?.get("#value").unwrap_or(F(0.0)).float()?) as i32),
        ("java/lang/Double", "hashCode", _, []) => { let bits = java_double_bits(vm.obj(o)?.get("#value").unwrap_or(D(0.0)).double()?); I((bits ^ (bits >> 32)) as i32) }
        ("java/lang/Integer" | "java/lang/Short" | "java/lang/Byte" | "java/lang/Character", "compareTo", _, [other]) => {
            let left = vm.obj(o)?.get("#value").unwrap_or(I(0)).int()?;
            let right = vm.obj(*other)?.get("#value").unwrap_or(I(0)).int()?;
            I(left.cmp(&right) as i32)
        }
        ("java/lang/Boolean", "compareTo", _, [other]) => {
            let left = vm.obj(o)?.get("#value").map(|v| v.boolean().unwrap_or(false)).unwrap_or(false);
            let right = vm.obj(*other)?.get("#value").map(|v| v.boolean().unwrap_or(false)).unwrap_or(false);
            I(left.cmp(&right) as i32)
        }
        ("java/lang/Long", "compareTo", _, [other]) => {
            let left = vm.obj(o)?.get("#value").unwrap_or(J(0)).long()?;
            let right = vm.obj(*other)?.get("#value").unwrap_or(J(0)).long()?;
            I(left.cmp(&right) as i32)
        }
        ("java/lang/Float", "compareTo", _, [other]) => {
            let left = vm.obj(o)?.get("#value").unwrap_or(F(0.0)).float()?;
            let right = vm.obj(*other)?.get("#value").unwrap_or(F(0.0)).float()?;
            I(java_float_compare(left, right))
        }
        ("java/lang/Double", "compareTo", _, [other]) => {
            let left = vm.obj(o)?.get("#value").unwrap_or(D(0.0)).double()?;
            let right = vm.obj(*other)?.get("#value").unwrap_or(D(0.0)).double()?;
            I(java_double_compare(left, right))
        }
        ("java/lang/Integer", "compare", _, [I(a), I(b)]) => I(a.cmp(b) as i32),
        ("java/lang/Long", "compare", _, [J(a), J(b)]) => I(a.cmp(b) as i32),
        ("java/lang/Short", "compare", _, [I(a), I(b)]) => I((*a as i16).cmp(&(*b as i16)) as i32),
        ("java/lang/Byte", "compare", _, [I(a), I(b)]) => I((*a as i8).cmp(&(*b as i8)) as i32),
        ("java/lang/Character", "compare", _, [I(a), I(b)]) => I(a.cmp(b) as i32),
        ("java/lang/Boolean", "compare", _, [I(a), I(b)]) => I((*a != 0).cmp(&(*b != 0)) as i32),
        ("java/lang/Double", "compare", _, [D(a), D(b)]) => I(java_double_compare(*a, *b)),
        ("java/lang/Float", "compare", _, [F(a), F(b)]) => I(java_float_compare(*a, *b)),
        ("java/lang/Integer", "hashCode", _, [I(v)]) => I(*v),
        ("java/lang/Long", "hashCode", _, [J(v)]) => I((*v ^ (*v >> 32)) as i32),
        ("java/lang/Short", "hashCode", _, [I(v)]) => I(i32::from(*v as i16)),
        ("java/lang/Byte", "hashCode", _, [I(v)]) => I(i32::from(*v as i8)),
        ("java/lang/Character", "hashCode", _, [I(v)]) => I(*v),
        ("java/lang/Boolean", "hashCode", _, [I(v)]) => I(if *v != 0 { 1231 } else { 1237 }),
        ("java/lang/Float", "hashCode", _, [F(v)]) => I(java_float_bits(*v) as i32),
        ("java/lang/Double", "hashCode", _, [D(v)]) => { let bits = java_double_bits(*v); I((bits ^ (bits >> 32)) as i32) }
        ("java/lang/Integer", "toHexString", _, [I(v)]) => vm.string(&format!("{:x}", *v as u32))?,
        ("java/lang/Integer", "toOctalString", _, [I(v)]) => vm.string(&format!("{:o}", *v as u32))?,
        ("java/lang/Integer", "toBinaryString", _, [I(v)]) => vm.string(&format!("{:b}", *v as u32))?,
        ("java/lang/Integer", "toUnsignedString", _, [I(v)]) => vm.string(&(*v as u32).to_string())?,
        ("java/lang/Integer", "toUnsignedString", _, [I(v), I(radix)]) => vm.string(&radix_string_unsigned(*v as u32 as u64, *radix as u32))?,
        ("java/lang/Long", "toHexString", _, [J(v)]) => vm.string(&format!("{:x}", *v as u64))?,
        ("java/lang/Long", "toOctalString", _, [J(v)]) => vm.string(&format!("{:o}", *v as u64))?,
        ("java/lang/Long", "toBinaryString", _, [J(v)]) => vm.string(&format!("{:b}", *v as u64))?,
        ("java/lang/Long", "toUnsignedString", _, [J(v)]) => vm.string(&(*v as u64).to_string())?,
        ("java/lang/Long", "toUnsignedString", _, [J(v), I(radix)]) => vm.string(&radix_string_unsigned(*v as u64, *radix as u32))?,
        ("java/lang/Integer", "bitCount", _, [I(v)]) => I(v.count_ones() as i32),
        ("java/lang/Integer", "numberOfLeadingZeros", _, [I(v)]) => I(v.leading_zeros() as i32),
        ("java/lang/Integer", "numberOfTrailingZeros", _, [I(v)]) => I(v.trailing_zeros() as i32),
        ("java/lang/Integer", "highestOneBit", _, [I(v)]) => I(if *v == 0 { 0 } else { 1i32 << (31 - v.leading_zeros()) }),
        ("java/lang/Integer", "lowestOneBit", _, [I(v)]) => I(v & v.wrapping_neg()),
        ("java/lang/Integer", "rotateLeft", _, [I(v), I(d)]) => I(v.rotate_left((*d as u32) & 31)),
        ("java/lang/Integer", "rotateRight", _, [I(v), I(d)]) => I(v.rotate_right((*d as u32) & 31)),
        ("java/lang/Integer", "reverse", _, [I(v)]) => I(v.reverse_bits()),
        ("java/lang/Integer", "reverseBytes", _, [I(v)]) => I(v.swap_bytes()),
        ("java/lang/Integer", "signum", _, [I(v)]) => I(v.signum()),
        ("java/lang/Integer", "max", _, [I(a), I(b)]) => I((*a).max(*b)),
        ("java/lang/Integer", "min", _, [I(a), I(b)]) => I((*a).min(*b)),
        ("java/lang/Integer", "sum", _, [I(a), I(b)]) => I(a.wrapping_add(*b)),
        ("java/lang/Integer", "compareUnsigned", _, [I(a), I(b)]) => I((*a as u32).cmp(&(*b as u32)) as i32),
        ("java/lang/Integer", "divideUnsigned", _, [I(a), I(b)]) => { if *b == 0 { return Err(vm.exception("java/lang/ArithmeticException")); } I(((*a as u32) / (*b as u32)) as i32) },
        ("java/lang/Integer", "remainderUnsigned", _, [I(a), I(b)]) => { if *b == 0 { return Err(vm.exception("java/lang/ArithmeticException")); } I(((*a as u32) % (*b as u32)) as i32) },
        ("java/lang/Long", "bitCount", _, [J(v)]) => I(v.count_ones() as i32),
        ("java/lang/Long", "numberOfLeadingZeros", _, [J(v)]) => I(v.leading_zeros() as i32),
        ("java/lang/Long", "numberOfTrailingZeros", _, [J(v)]) => I(v.trailing_zeros() as i32),
        ("java/lang/Long", "highestOneBit", _, [J(v)]) => J(if *v == 0 { 0 } else { 1i64 << (63 - v.leading_zeros()) }),
        ("java/lang/Long", "lowestOneBit", _, [J(v)]) => J(v & v.wrapping_neg()),
        ("java/lang/Long", "rotateLeft", _, [J(v), I(d)]) => J(v.rotate_left((*d as u32) & 63)),
        ("java/lang/Long", "rotateRight", _, [J(v), I(d)]) => J(v.rotate_right((*d as u32) & 63)),
        ("java/lang/Long", "reverse", _, [J(v)]) => J(v.reverse_bits()),
        ("java/lang/Long", "reverseBytes", _, [J(v)]) => J(v.swap_bytes()),
        ("java/lang/Long", "signum", _, [J(v)]) => I(v.signum() as i32),
        ("java/lang/Long", "max", _, [J(a), J(b)]) => J((*a).max(*b)),
        ("java/lang/Long", "min", _, [J(a), J(b)]) => J((*a).min(*b)),
        ("java/lang/Long", "sum", _, [J(a), J(b)]) => J(a.wrapping_add(*b)),
        ("java/lang/Long", "compareUnsigned", _, [J(a), J(b)]) => I((*a as u64).cmp(&(*b as u64)) as i32),
        ("java/lang/Long", "divideUnsigned", _, [J(a), J(b)]) => { if *b == 0 { return Err(vm.exception("java/lang/ArithmeticException")); } J(((*a as u64) / (*b as u64)) as i64) },
        ("java/lang/Long", "remainderUnsigned", _, [J(a), J(b)]) => { if *b == 0 { return Err(vm.exception("java/lang/ArithmeticException")); } J(((*a as u64) % (*b as u64)) as i64) },
        ("java/lang/Double", "isFinite" | "isNaN" | "isInfinite", _, [D(v)]) => I(match n { "isFinite" => v.is_finite(), "isNaN" => v.is_nan(), _ => v.is_infinite() } as i32),
        ("java/lang/Float", "isFinite" | "isNaN" | "isInfinite", _, [F(v)]) => I(match n { "isFinite" => v.is_finite(), "isNaN" => v.is_nan(), _ => v.is_infinite() } as i32),
        ("java/lang/Double", "doubleToLongBits" | "doubleToRawLongBits", _, [D(v)]) => J(if n == "doubleToLongBits" { java_double_bits(*v) as i64 } else { v.to_bits() as i64 }),
        ("java/lang/Double", "longBitsToDouble", _, [J(v)]) => D(f64::from_bits(*v as u64)),
        ("java/lang/Float", "floatToIntBits" | "floatToRawIntBits", _, [F(v)]) => I(if n == "floatToIntBits" { java_float_bits(*v) as i32 } else { v.to_bits() as i32 }),
        ("java/lang/Float", "intBitsToFloat", _, [I(v)]) => F(f32::from_bits(*v as u32)),
        ("java/lang/Double", "sum", _, [D(a), D(b)]) => D(a + b),
        ("java/lang/Double", "max", _, [D(a), D(b)]) => D(java_max_f64(*a, *b)),
        ("java/lang/Double", "min", _, [D(a), D(b)]) => D(java_min_f64(*a, *b)),
        ("java/lang/Float", "sum", _, [F(a), F(b)]) => F(a + b),
        ("java/lang/Float", "max", _, [F(a), F(b)]) => F(java_max_f32(*a, *b)),
        ("java/lang/Float", "min", _, [F(a), F(b)]) => F(java_min_f32(*a, *b)),
        ("java/lang/Boolean", "logicalAnd", _, [I(a), I(b)]) => I((*a != 0 && *b != 0) as i32),
        ("java/lang/Boolean", "logicalOr", _, [I(a), I(b)]) => I((*a != 0 || *b != 0) as i32),
        ("java/lang/Boolean", "logicalXor", _, [I(a), I(b)]) => I(((*a != 0) ^ (*b != 0)) as i32),
        ("java/lang/Character", "isDigit" | "isLetter" | "isLetterOrDigit" | "isWhitespace" | "isSpaceChar" | "isUpperCase" | "isLowerCase" | "isAlphabetic" | "isDefined" | "isJavaIdentifierStart" | "isJavaIdentifierPart" | "isSurrogate" | "isHighSurrogate" | "isLowSurrogate" | "isTitleCase", _, [I(v)]) => {
            let c = char::from_u32(*v as u32);
            let result = match n {
                "isDigit" => c.is_some_and(|c| c.is_ascii_digit()),
                "isLetter" => c.is_some_and(|c| c.is_alphabetic()),
                "isLetterOrDigit" => c.is_some_and(|c| c.is_alphanumeric()),
                "isWhitespace" | "isSpaceChar" => c.is_some_and(|c| c.is_whitespace()),
                "isUpperCase" => c.is_some_and(|c| c.is_uppercase()),
                "isLowerCase" => c.is_some_and(|c| c.is_lowercase()),
                "isAlphabetic" => c.is_some_and(|c| c.is_alphabetic()),
                "isDefined" => c.is_some(),
                "isJavaIdentifierStart" => c.is_some_and(|c| c == '_' || c == '$' || c.is_alphabetic()),
                "isJavaIdentifierPart" => c.is_some_and(|c| c == '_' || c == '$' || c.is_alphanumeric()),
                "isSurrogate" => (0xD800..=0xDFFF).contains(v),
                "isHighSurrogate" => (0xD800..=0xDBFF).contains(v),
                "isLowSurrogate" => (0xDC00..=0xDFFF).contains(v),
                "isTitleCase" => c.is_some_and(|c| c.is_uppercase()),
                _ => false,
            };
            I(result as i32)
        }
        ("java/lang/Character", "toUpperCase" | "toLowerCase" | "toTitleCase", _, [I(v)]) => {
            let c = char::from_u32(*v as u32);
            let out = match n {
                "toUpperCase" | "toTitleCase" => c.and_then(|c| c.to_uppercase().next()).map(|c| c as i32).unwrap_or(*v),
                _ => c.and_then(|c| c.to_lowercase().next()).map(|c| c as i32).unwrap_or(*v),
            };
            I(out)
        }
        ("java/lang/Character", "getNumericValue", _, [I(v)]) => {
            let c = char::from_u32(*v as u32);
            I(c.and_then(|c| c.to_digit(36)).map(|d| d as i32).unwrap_or(-1))
        }
        ("java/lang/Character", "digit", _, [I(v), I(radix)]) => {
            let c = char::from_u32(*v as u32);
            I(c.and_then(|c| c.to_digit(*radix as u32)).map(|d| d as i32).unwrap_or(-1))
        }
        ("java/lang/Character", "forDigit", _, [I(digit), I(radix)]) => {
            if *radix < 2 || *radix > 36 || *digit < 0 || *digit >= *radix {
                I(0)
            } else {
                let c = if *digit < 10 { b'0' + *digit as u8 } else { b'a' + (*digit - 10) as u8 };
                I(i32::from(c))
            }
        }
        ("java/lang/Character", "charCount", _, [I(v)]) => I(if *v >= 0x10000 { 2 } else { 1 }),
        ("java/lang/Character", "toChars", _, [I(v)]) => {
            let mut out = Vec::new();
            if let Some(c) = char::from_u32(*v as u32) {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) {
                    out.push(I(i32::from(*unit)));
                }
            }
            vm.sequence("[C", &out)?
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
        (class, "<init>", _, args) if is_a(class, "java/lang/Throwable") => {
            match args {
                [] => {}
                [message] => {
                    let kind = vm.kind(*message).ok().map(str::to_owned);
                    if kind.as_deref().is_some_and(|k| is_a(k, "java/lang/Throwable")) {
                        vm.set(o, "#cause", *message)?;
                    } else {
                        vm.set(o, "#message", *message)?;
                    }
                }
                [message, cause, ..] => {
                    let kind = vm.kind(*message).ok().map(str::to_owned);
                    if kind.as_deref().is_some_and(|k| is_a(k, "java/lang/Throwable")) && *cause == Null {
                        vm.set(o, "#cause", *message)?;
                    } else {
                        vm.set(o, "#message", *message)?;
                        if *cause != Null {
                            vm.set(o, "#cause", *cause)?;
                        }
                    }
                }
            }
            Void
        }
        (class, "getMessage" | "getLocalizedMessage", _, []) if is_a(class, "java/lang/Throwable") => {
            if let Some(message) = vm.obj(o)?.get("#message")
                && message != Null
            {
                return Ok(Some(message));
            }
            if let Some(cause) = vm.obj(o)?.get("#cause")
                && cause != Null
            {
                let cause_class = vm.kind(cause)?.to_owned();
                let method = Method::new(&cause_class, "toString", "()Ljava/lang/String;");
                if let Ok(value) = vm.call(h, cause, &method, &[]) {
                    return Ok(Some(value));
                }
                let text = vm.display(cause).unwrap_or_default();
                return Ok(Some(vm.string(&text)?));
            }
            Null
        }
        (class, "getCause", _, []) if is_a(class, "java/lang/Throwable") => {
            vm.obj(o)?.get("#cause").unwrap_or(Null)
        }
        (class, "initCause", _, [cause]) if is_a(class, "java/lang/Throwable") => {
            vm.set(o, "#cause", *cause)?;
            o
        }
        (class, "toString", _, []) if is_a(class, "java/lang/Throwable") => {
            let class_name = vm.kind(o)?.replace('/', ".");
            let message = vm.obj(o)?.get("#message").unwrap_or(Null);
            let text = if message == Null {
                class_name
            } else {
                format!("{}: {}", class_name, vm.display(message)?)
            };
            vm.string(&text)?
        }
        (class, "printStackTrace", _, _) if is_a(class, "java/lang/Throwable") => Void,
        (class, "fillInStackTrace", _, []) if is_a(class, "java/lang/Throwable") => o,
        (class, "getStackTrace", _, []) if is_a(class, "java/lang/Throwable") => {
            vm.sequence("[Ljava/lang/StackTraceElement;", &[])?
        }
        (class, "setStackTrace", _, [_]) if is_a(class, "java/lang/Throwable") => Void,
        (class, "addSuppressed", _, [_]) if is_a(class, "java/lang/Throwable") => Void,
        (class, "getSuppressed", _, []) if is_a(class, "java/lang/Throwable") => {
            vm.sequence("[Ljava/lang/Throwable;", &[])?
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
                let mut duplicate = false;
                for y in &values {
                    if equals_value(vm, h, *y, x)? {
                        duplicate = true;
                        break;
                    }
                }
                if !duplicate {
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
                let mut unique = Vec::new();
                for value in values {
                    let mut duplicate = false;
                    for existing in &unique {
                        if equals_value(vm, h, *existing, value)? {
                            duplicate = true;
                            break;
                        }
                    }
                    if !duplicate {
                        unique.push(value);
                    }
                }
                let set = vm.sequence("java/util/Set", &unique)?;
                vm.set(set, "#immutable", I(1))?;
                set
            } else {
                let list = vm.sequence("java/util/List", &values)?;
                if kind == "toUnmodifiableList" {
                    vm.set(list, "#immutable", I(1))?;
                }
                list
            }
        }
        ("java/util/stream/Stream", "sorted", _, []) => {
            let mut values = vm.obj(o)?.elements.clone();
            sort_values(vm, h, &mut values, Null)?;
            vm.sequence("java/util/stream/Stream", &values)?
        }
        ("java/util/stream/Stream", "sorted", _, [comparator]) => {
            let mut values = vm.obj(o)?.elements.clone();
            sort_values(vm, h, &mut values, *comparator)?;
            vm.sequence("java/util/stream/Stream", &values)?
        }
        ("java/util/stream/Stream", "toList", _, []) => {
            let list = vm.sequence("java/util/List", &vm.obj(o)?.elements.clone())?;
            vm.set(list, "#immutable", I(1))?;
            list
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
        ("java/util/OptionalInt", "empty", _, []) => vm.alloc(c)?,
        ("java/util/OptionalInt", "of", _, [I(value)]) => {
            let v = vm.alloc(c)?;
            vm.set(v, "#value", I(*value))?;
            v
        }
        ("java/util/OptionalInt", "isPresent" | "isEmpty", _, []) => {
            I((vm.obj(o)?.get("#value").is_some() == (n == "isPresent")) as i32)
        }
        ("java/util/OptionalInt", "getAsInt" | "orElseThrow", _, []) => match vm.obj(o)?.get("#value") {
            Some(value) => value,
            None => return Err(vm.exception("java/util/NoSuchElementException")),
        },
        ("java/util/OptionalInt", "orElse", _, [x]) => vm.obj(o)?.get("#value").unwrap_or(*x),
        ("java/util/OptionalInt", "orElseGet", _, [supplier]) => {
            if let Some(value) = vm.obj(o)?.get("#value") {
                value
            } else {
                vm.apply(h, *supplier, &[])?
            }
        }
        ("java/util/OptionalInt", "ifPresent", _, [fun]) => {
            if let Some(value) = vm.obj(o)?.get("#value") {
                vm.apply(h, *fun, &[value])?;
            }
            Void
        }
        ("java/util/Collections", "emptyList", _, []) => {
            let list = vm.alloc("java/util/List")?;
            vm.set(list, "#immutable", I(1))?;
            list
        }
        ("java/util/Collections", "emptySet", _, []) => {
            let set = vm.alloc("java/util/Set")?;
            vm.set(set, "#immutable", I(1))?;
            set
        }
        ("java/util/Collections", "singletonList", _, [value]) => {
            let list = vm.sequence("java/util/List", &[*value])?;
            vm.set(list, "#immutable", I(1))?;
            list
        }
        ("java/util/Collections", "singleton", _, [value]) => {
            let set = vm.sequence("java/util/Set", &[*value])?;
            vm.set(set, "#immutable", I(1))?;
            set
        }
        ("java/util/Collections", "singletonMap", _, [key, value]) => {
            let map = vm.sequence("java/util/Map", &[*key, *value])?;
            vm.set(map, "#immutable", I(1))?;
            map
        }
        ("java/util/Collections", "nCopies", _, [I(count), value]) => {
            if *count < 0 {
                return Err(vm.exception("java/lang/IllegalArgumentException"));
            }
            let items = vec![*value; *count as usize];
            let list = vm.sequence("java/util/List", &items)?;
            vm.set(list, "#immutable", I(1))?;
            list
        }
        ("java/util/Map", "of", _, values) => {
            if values.len() % 2 != 0 {
                return Err(vm.exception("java/lang/IllegalArgumentException"));
            }
            for pair in values.chunks_exact(2) {
                if pair[0] == Null || pair[1] == Null {
                    return Err(vm.exception("java/lang/NullPointerException"));
                }
            }
            for (index, pair) in values.chunks_exact(2).enumerate() {
                for earlier in values.chunks_exact(2).take(index) {
                    if equals_value(vm, h, earlier[0], pair[0])? {
                        return Err(vm.exception("java/lang/IllegalArgumentException"));
                    }
                }
            }
            let map = vm.sequence(c, values)?;
            vm.set(map, "#immutable", I(1))?;
            map
        }
        ("java/util/Map", "entry", _, [key, value]) => {
            if *key == Null || *value == Null {
                return Err(vm.exception("java/lang/NullPointerException"));
            }
            let entry = vm.sequence("java/util/Map$Entry", &[*key, *value])?;
            vm.set(entry, "#immutable", I(1))?;
            entry
        }
        ("java/util/Map", "ofEntries", _, [entries]) => {
            let mut values = Vec::new();
            for entry in vm.obj(*entries)?.elements.clone() {
                let pair = vm.obj(entry)?.elements.clone();
                values.push(pair.first().copied().unwrap_or(Null));
                values.push(pair.get(1).copied().unwrap_or(Null));
            }
            if values.iter().any(|v| *v == Null) {
                return Err(vm.exception("java/lang/NullPointerException"));
            }
            for (index, pair) in values.chunks_exact(2).enumerate() {
                for earlier in values.chunks_exact(2).take(index) {
                    if equals_value(vm, h, earlier[0], pair[0])? {
                        return Err(vm.exception("java/lang/IllegalArgumentException"));
                    }
                }
            }
            let map = vm.sequence("java/util/Map", &values)?;
            vm.set(map, "#immutable", I(1))?;
            map
        }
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
            let list = if vm.kind(*v).map(|k| k.starts_with('[')).unwrap_or(false) {
                vm.sequence("java/util/List", &vm.obj(*v)?.elements.clone())?
            } else {
                vm.sequence("java/util/List", a)?
            };
            vm.set(list, "#fixed", I(1))?;
            list
        }
        ("java/util/Arrays", "asList", _, _) => {
            let list = vm.sequence("java/util/List", a)?;
            vm.set(list, "#fixed", I(1))?;
            list
        }
        ("java/util/Arrays", "stream", _, [array]) => {
            vm.sequence("java/util/stream/Stream", &vm.obj(*array)?.elements.clone())?
        }
        ("java/util/Arrays", "sort" | "parallelSort", _, [array]) => {
            let len = vm.obj(*array)?.elements.len() as i32;
            sort_array_range(vm, h, *array, 0, len, Null)?;
            Void
        }
        ("java/util/Arrays", "sort" | "parallelSort", _, [array, comparator]) => {
            let len = vm.obj(*array)?.elements.len() as i32;
            sort_array_range(vm, h, *array, 0, len, *comparator)?;
            Void
        }
        ("java/util/Arrays", "sort" | "parallelSort", _, [array, I(from), I(to)]) => {
            sort_array_range(vm, h, *array, *from, *to, Null)?;
            Void
        }
        ("java/util/Arrays", "sort" | "parallelSort", _, [array, I(from), I(to), comparator]) => {
            sort_array_range(vm, h, *array, *from, *to, *comparator)?;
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
        ("java/util/Map$Entry", "comparingByKey" | "comparingByValue", _, args) => {
            let delegate = args.first().copied().unwrap_or(Null);
            let delegate = if delegate == Null {
                natural_comparator(vm)?
            } else {
                delegate
            };
            new_comparator(
                vm,
                if n == "comparingByKey" { "entryKey" } else { "entryValue" },
                delegate,
                Null,
                Null,
                Null,
            )?
        }
        ("java/util/Comparator", "naturalOrder", _, []) => natural_comparator(vm)?,
        ("java/util/Comparator", "reverseOrder", _, []) => {
            let natural = natural_comparator(vm)?;
            new_comparator(vm, "reverse", natural, Null, Null, Null)?
        }
        ("java/util/Comparator", "comparing" | "comparingInt" | "comparingLong" | "comparingDouble", _, args) => {
            let key = args.first().copied().unwrap_or(Null);
            let delegate = args.get(1).copied().unwrap_or(Null);
            let delegate = if delegate == Null {
                natural_comparator(vm)?
            } else {
                delegate
            };
            new_comparator(vm, "comparing", delegate, key, Null, Null)?
        }
        ("java/util/Comparator", "reversed", _, []) => {
            new_comparator(vm, "reverse", o, Null, Null, Null)?
        }
        ("java/util/Comparator", "thenComparing" | "thenComparingInt" | "thenComparingLong" | "thenComparingDouble", _, args) => {
            let other = args.first().copied().unwrap_or(Null);
            let second = if n == "thenComparing" && is_comparator_object(vm, other) {
                other
            } else {
                let natural = natural_comparator(vm)?;
                new_comparator(vm, "comparing", natural, other, Null, Null)?
            };
            new_comparator(vm, "then", Null, Null, o, second)?
        }
        ("java/util/Comparator", "nullsFirst" | "nullsLast", _, args) => {
            let delegate = args.first().copied().unwrap_or(Null);
            let delegate = if delegate == Null {
                natural_comparator(vm)?
            } else {
                delegate
            };
            new_comparator(
                vm,
                if n == "nullsFirst" { "nullsFirst" } else { "nullsLast" },
                delegate,
                Null,
                Null,
                Null,
            )?
        }
        ("java/util/Comparator", "compare", _, [left, right]) => {
            I(comparator_compare(vm, h, o, *left, *right)?)
        }
        ("java/util/Comparator", "equals", _, [other]) => I((o == *other) as i32),
        ("java/util/Comparator", "hashCode", _, []) => I(vm.identity_hash(o)?),
        ("java/util/Map$Entry", "getKey", _, []) => vm.obj(o)?.elements.first().copied().unwrap_or(Null),
        ("java/util/Map$Entry", "getValue", _, []) => vm.obj(o)?.elements.get(1).copied().unwrap_or(Null),
        ("java/util/Map$Entry", "setValue", _, [v]) => {
            if vm.obj(o)?.get("#immutable").is_some() {
                return Err(vm.exception("java/lang/UnsupportedOperationException"));
            }
            let old = vm.obj(o)?.elements.get(1).copied().unwrap_or(Null);
            if let Some(map) = vm.obj(o)?.get("#map") {
                let key = vm.obj(o)?.get("#key").unwrap_or(Null);
                if let Some(index) = map_position(vm, h, map, key)? {
                    vm.obj_mut(map)?.elements[2 * index + 1] = *v;
                }
            }
            if let Some(slot) = vm.obj_mut(o)?.elements.get_mut(1) {
                *slot = *v;
            }
            old
        }
        ("java/util/Map$Entry", "equals", _, [other]) => {
            if *other == Null {
                I(0)
            } else {
                let kind = vm.kind(*other)?.to_owned();
                if !is_a(&kind, "java/util/Map$Entry") {
                    I(0)
                } else {
                    let left_key = vm.obj(o)?.elements.first().copied().unwrap_or(Null);
                    let left_value = vm.obj(o)?.elements.get(1).copied().unwrap_or(Null);
                    let right_key = vm.obj(*other)?.elements.first().copied().unwrap_or(Null);
                    let right_value = vm.obj(*other)?.elements.get(1).copied().unwrap_or(Null);
                    let equal = equals_value(vm, h, left_key, right_key)?
                        && equals_value(vm, h, left_value, right_value)?;
                    I(equal as i32)
                }
            }
        }
        ("java/util/Map$Entry", "hashCode", _, []) => {
            let key = vm.obj(o)?.elements.first().copied().unwrap_or(Null);
            let value = vm.obj(o)?.elements.get(1).copied().unwrap_or(Null);
            I(hash_value(vm, h, key)? ^ hash_value(vm, h, value)?)
        }
        ("java/util/Map$Entry", "toString", _, []) => {
            let key = vm.obj(o)?.elements.first().copied().unwrap_or(Null);
            let value = vm.obj(o)?.elements.get(1).copied().unwrap_or(Null);
            let text = format!("{}={}", vm.display(key)?, vm.display(value)?);
            vm.string(&text)?
        }
        ("java/util/Collections", "emptyMap", _, []) => {
            let map = vm.alloc("java/util/Map")?;
            vm.set(map, "#immutable", I(1))?;
            map
        }
        ("java/util/Collections", "emptyNavigableSet" | "emptySortedSet", _, []) => {
            let set = vm.alloc("java/util/Set")?;
            vm.set(set, "#immutable", I(1))?;
            set
        }
        ("java/util/Collections", "emptyNavigableMap" | "emptySortedMap", _, []) => {
            let map = vm.alloc("java/util/Map")?;
            vm.set(map, "#immutable", I(1))?;
            map
        }
        ("java/util/Collections", "sort", _, [list]) => {
            if vm.obj(*list)?.get("#immutable").is_some() || vm.obj(*list)?.get("#fixed").is_some() {
                return Err(vm.exception("java/lang/UnsupportedOperationException"));
            }
            let mut values = vm.obj(*list)?.elements.clone();
            sort_values(vm, h, &mut values, Null)?;
            vm.obj_mut(*list)?.elements = values;
            Void
        }
        ("java/util/Collections", "sort", _, [list, comparator]) => {
            if vm.obj(*list)?.get("#immutable").is_some() || vm.obj(*list)?.get("#fixed").is_some() {
                return Err(vm.exception("java/lang/UnsupportedOperationException"));
            }
            let mut values = vm.obj(*list)?.elements.clone();
            sort_values(vm, h, &mut values, *comparator)?;
            vm.obj_mut(*list)?.elements = values;
            Void
        }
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
        ("java/util/Collections", "synchronizedMap" | "synchronizedSet" | "synchronizedList", _, [v]) => *v,
        ("java/util/Collections", "unmodifiableMap" | "unmodifiableSet" | "unmodifiableList", _, [v]) => {
            let kind = vm.kind(*v)?.to_owned();
            let copy = vm.sequence(&kind, &vm.obj(*v)?.elements.clone())?;
            vm.set(copy, "#immutable", I(1))?;
            copy
        }
        ("java/util/concurrent/ConcurrentHashMap", "newKeySet", _, []) => {
            vm.alloc("java/util/concurrent/ConcurrentHashMap$KeySetView")?
        }
        ("java/util/concurrent/Executors", "newSingleThreadExecutor" | "newFixedThreadPool" | "newCachedThreadPool" | "newWorkStealingPool" | "newSingleThreadScheduledExecutor" | "newScheduledThreadPool", _, _) => {
            vm.alloc("java/util/concurrent/ExecutorService")?
        }
        ("java/util/concurrent/ExecutorService", "shutdown", _, []) => Void,
        ("java/util/concurrent/ExecutorService", "shutdownNow", _, []) => {
            vm.sequence("java/util/List", &[])?
        }
        ("java/util/concurrent/ExecutorService", "execute", _, [task]) => {
            invoke_sam(vm, h, *task, "run", "()V", &[])?;
            Void
        }
        ("java/util/concurrent/ExecutorService", "isShutdown" | "isTerminated", _, []) => I(1),
        ("java/util/concurrent/ExecutorService", "awaitTermination", _, _) => I(1),
        ("java/util/concurrent/ExecutorService", "submit", _, [task]) => {
            if d.starts_with("(Ljava/lang/Runnable;") {
                invoke_sam(vm, h, *task, "run", "()V", &[])?;
                future_completed(vm, Null)?
            } else {
                let result = invoke_sam(vm, h, *task, "call", "()Ljava/lang/Object;", &[])?;
                future_completed(vm, result)?
            }
        }
        ("java/util/concurrent/ExecutorService", "submit", _, [task, result]) => {
            if d.starts_with("(Ljava/lang/Runnable;") {
                invoke_sam(vm, h, *task, "run", "()V", &[])?;
                future_completed(vm, *result)?
            } else {
                let value = invoke_sam(vm, h, *task, "call", "()Ljava/lang/Object;", &[])?;
                future_completed(vm, value)?
            }
        }
        ("java/util/concurrent/ExecutorService", "invokeAll", _, [tasks]) => {
            let mut futures = Vec::new();
            for task in vm.obj(*tasks)?.elements.clone() {
                let result = invoke_sam(vm, h, task, "call", "()Ljava/lang/Object;", &[])?;
                futures.push(future_completed(vm, result)?);
            }
            vm.sequence("java/util/List", &futures)?
        }
        ("java/util/concurrent/ExecutorService", "invokeAny", _, [tasks]) => {
            let first = vm.obj(*tasks)?.elements.first().copied().unwrap_or(Null);
            if first == Null {
                Null
            } else {
                invoke_sam(vm, h, first, "call", "()Ljava/lang/Object;", &[])?
            }
        }
        ("java/util/concurrent/CompletableFuture", "completedFuture", _, [value]) => {
            future_completed(vm, *value)?
        }
        ("java/util/concurrent/CompletableFuture", "failedFuture", _, [exception]) => {
            future_failed(vm, *exception)?
        }
        ("java/util/concurrent/CompletableFuture", "supplyAsync", _, [supplier, ..]) => {
            let value = invoke_sam(vm, h, *supplier, "get", "()Ljava/lang/Object;", &[])?;
            future_completed(vm, value)?
        }
        ("java/util/concurrent/CompletableFuture", "runAsync", _, [task, ..]) => {
            invoke_sam(vm, h, *task, "run", "()V", &[])?;
            future_completed(vm, Null)?
        }
        ("java/util/concurrent/CompletableFuture", "allOf", _, [futures]) => {
            for future in vm.obj(*futures)?.elements.clone() {
                let _ = future_value(vm, future)?;
            }
            future_completed(vm, Null)?
        }
        ("java/util/concurrent/CompletableFuture", "anyOf", _, [futures]) => {
            let first = vm.obj(*futures)?.elements.first().copied().unwrap_or(Null);
            if first == Null {
                future_completed(vm, Null)?
            } else {
                let value = future_value(vm, first)?;
                future_completed(vm, value)?
            }
        }
        ("java/util/concurrent/CompletableFuture", "get" | "join", _, []) => future_value(vm, o)?,
        ("java/util/concurrent/CompletableFuture", "get", _, [_, _]) => future_value(vm, o)?,
        ("java/util/concurrent/CompletableFuture", "isDone", _, []) => {
            vm.obj(o)?.get("#done").unwrap_or(I(0))
        }
        ("java/util/concurrent/CompletableFuture", "isCompletedExceptionally", _, []) => {
            I((vm.obj(o)?.get("#exception").unwrap_or(Null) != Null) as i32)
        }
        ("java/util/concurrent/CompletableFuture", "isCancelled", _, []) => {
            vm.obj(o)?.get("#cancelled").unwrap_or(I(0))
        }
        ("java/util/concurrent/CompletableFuture", "complete", _, [value]) => {
            if vm.obj(o)?.get("#done").unwrap_or(I(0)).int()? != 0 {
                I(0)
            } else {
                vm.set(o, "#value", *value)?;
                vm.set(o, "#done", I(1))?;
                I(1)
            }
        }
        ("java/util/concurrent/CompletableFuture", "completeExceptionally", _, [exception]) => {
            if vm.obj(o)?.get("#done").unwrap_or(I(0)).int()? != 0 {
                I(0)
            } else {
                vm.set(o, "#exception", *exception)?;
                vm.set(o, "#done", I(1))?;
                I(1)
            }
        }
        ("java/util/concurrent/CompletableFuture", "cancel", _, [_]) => {
            vm.set(o, "#cancelled", I(1))?;
            vm.set(o, "#done", I(1))?;
            I(1)
        }
        ("java/util/concurrent/CompletableFuture", "thenApply" | "thenApplyAsync", _, [function, ..]) => {
            future_then(vm, h, o, *function, "apply", "(Ljava/lang/Object;)Ljava/lang/Object;", &[])?
        }
        ("java/util/concurrent/CompletableFuture", "thenAccept" | "thenAcceptAsync", _, [consumer, ..]) => {
            let exception = vm.obj(o)?.get("#exception").unwrap_or(Null);
            if exception != Null {
                future_failed(vm, exception)?
            } else {
                let value = vm.obj(o)?.get("#value").unwrap_or(Null);
                invoke_sam(vm, h, *consumer, "accept", "(Ljava/lang/Object;)V", &[value])?;
                future_completed(vm, Null)?
            }
        }
        ("java/util/concurrent/CompletableFuture", "thenRun" | "thenRunAsync", _, [task, ..]) => {
            let exception = vm.obj(o)?.get("#exception").unwrap_or(Null);
            if exception != Null {
                future_failed(vm, exception)?
            } else {
                invoke_sam(vm, h, *task, "run", "()V", &[])?;
                future_completed(vm, Null)?
            }
        }
        ("java/util/concurrent/CompletableFuture", "thenCompose" | "thenComposeAsync", _, [function, ..]) => {
            let exception = vm.obj(o)?.get("#exception").unwrap_or(Null);
            if exception != Null {
                future_failed(vm, exception)?
            } else {
                let value = vm.obj(o)?.get("#value").unwrap_or(Null);
                invoke_sam(vm, h, *function, "apply", "(Ljava/lang/Object;)Ljava/lang/Object;", &[value])?
            }
        }
        ("java/util/concurrent/CompletableFuture", "thenCombine" | "thenCombineAsync", _, [other, function, ..]) => {
            let exception = vm.obj(o)?.get("#exception").unwrap_or(Null);
            if exception != Null {
                future_failed(vm, exception)?
            } else {
                let left = vm.obj(o)?.get("#value").unwrap_or(Null);
                let right = future_value(vm, *other)?;
                let result = invoke_sam(vm, h, *function, "apply", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", &[left, right])?;
                future_completed(vm, result)?
            }
        }
        ("java/util/concurrent/CompletableFuture", "exceptionally" | "exceptionallyAsync", _, [function, ..]) => {
            let exception = vm.obj(o)?.get("#exception").unwrap_or(Null);
            if exception != Null {
                let result = invoke_sam(vm, h, *function, "apply", "(Ljava/lang/Object;)Ljava/lang/Object;", &[exception])?;
                future_completed(vm, result)?
            } else {
                future_completed(vm, vm.obj(o)?.get("#value").unwrap_or(Null))?
            }
        }
        ("java/util/concurrent/CompletableFuture", "handle" | "handleAsync", _, [function, ..]) => {
            let exception = vm.obj(o)?.get("#exception").unwrap_or(Null);
            let value = vm.obj(o)?.get("#value").unwrap_or(Null);
            let result = invoke_sam(vm, h, *function, "apply", "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;", &[value, exception])?;
            future_completed(vm, result)?
        }
        ("java/util/concurrent/CompletableFuture", "whenComplete" | "whenCompleteAsync", _, [consumer, ..]) => {
            let exception = vm.obj(o)?.get("#exception").unwrap_or(Null);
            let value = vm.obj(o)?.get("#value").unwrap_or(Null);
            invoke_sam(vm, h, *consumer, "accept", "(Ljava/lang/Object;Ljava/lang/Object;)V", &[value, exception])?;
            o
        }
        ("java/util/concurrent/CompletableFuture", "getNow", _, [default]) => {
            if vm.obj(o)?.get("#done").unwrap_or(I(0)).int()? != 0 {
                future_value(vm, o)?
            } else {
                *default
            }
        }
        ("java/util/concurrent/CompletableFuture", "orTimeout" | "completeOnTimeout", _, _) => o,
        ("java/util/concurrent/CompletableFuture", "newIncompleteFuture", _, []) => {
            future_new(vm, Null, Null, false)?
        }
        ("java/util/concurrent/CompletableFuture", "toCompletableFuture" | "minimalCompletionStage", _, []) => o,
        ("java/util/concurrent/CompletableFuture", "obtrudeValue", _, [value]) => {
            vm.set(o, "#value", *value)?;
            vm.set(o, "#exception", Null)?;
            vm.set(o, "#done", I(1))?;
            Void
        }
        ("java/util/concurrent/CompletableFuture", "obtrudeException", _, [exception]) => {
            vm.set(o, "#exception", *exception)?;
            vm.set(o, "#done", I(1))?;
            Void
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
        ("java/lang/String", "split", _, [regex]) => {
            let pattern = vm.text(*regex)?.to_owned();
            let input = vm.text(o)?.to_owned();
            let compiled = regex_compile(vm, &pattern, 0)?;
            let parts = regex_split(&compiled, &input, 0);
            let mut values = Vec::new();
            for part in parts {
                values.push(vm.string(&part)?);
            }
            vm.sequence("[Ljava/lang/String;", &values)?
        }
        ("java/lang/String", "split", _, [regex, I(limit)]) => {
            let pattern = vm.text(*regex)?.to_owned();
            let input = vm.text(o)?.to_owned();
            let compiled = regex_compile(vm, &pattern, 0)?;
            let parts = regex_split(&compiled, &input, *limit);
            let mut values = Vec::new();
            for part in parts {
                values.push(vm.string(&part)?);
            }
            vm.sequence("[Ljava/lang/String;", &values)?
        }
        ("java/lang/String", "matches", _, [regex]) => {
            let pattern = vm.text(*regex)?.to_owned();
            let input = vm.text(o)?.to_owned();
            let compiled = regex_compile(vm, &pattern, 0)?;
            I(compiled.matches(&input).is_some() as i32)
        }
        ("java/lang/String", "replaceAll" | "replaceFirst", _, [regex, replacement]) => {
            let pattern = vm.text(*regex)?.to_owned();
            let input = vm.text(o)?.to_owned();
            let replacement = vm.text(*replacement)?.to_owned();
            let compiled = regex_compile(vm, &pattern, 0)?;
            let output = regex_replace(&compiled, &input, &replacement, n == "replaceFirst");
            vm.string(&output)?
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
            if vm.obj(o)?.get("#immutable").is_some() || vm.obj(o)?.get("#fixed").is_some() {
                return Err(vm.exception("java/lang/UnsupportedOperationException"));
            }
            let mut values = vm.obj(o)?.elements.clone();
            sort_values(vm, h, &mut values, *comparator)?;
            vm.obj_mut(o)?.elements = values;
            Void
        }
        ("java/util/Random", "<init>", _, []) => {
            let seed = seed_uniquifier() ^ nano_time(h);
            vm.set(o, "#seed", J(seed & ((1i64 << 48) - 1)))?;
            Void
        }
        ("java/util/Random", "<init>", _, [J(seed)]) => {
            vm.set(o, "#seed", J((*seed ^ 0x5DEE_CE66_D) & ((1i64 << 48) - 1)))?;
            Void
        }
        ("java/util/Random", "setSeed", _, [J(seed)]) => {
            vm.set(o, "#seed", J((*seed ^ 0x5DEE_CE66_D) & ((1i64 << 48) - 1)))?;
            vm.obj_mut(o)?.fields.remove("#gaussian");
            Void
        }
        ("java/util/Random", "nextInt", _, []) => I(random_next(vm, o, 32)?),
        ("java/util/Random", "nextInt", _, [I(bound)]) => {
            if *bound <= 0 {
                return Err(vm.exception("java/lang/IllegalArgumentException"));
            }
            let r = random_next(vm, o, 31)?;
            let m = *bound - 1;
            if (*bound & m) == 0 {
                I(((i64::from(*bound) * i64::from(r)) >> 31) as i32)
            } else {
                let mut u = r;
                loop {
                    let value = u % *bound;
                    if i64::from(u) - i64::from(value) + i64::from(m) >= 0 {
                        break I(value);
                    }
                    u = random_next(vm, o, 31)?;
                }
            }
        }
        ("java/util/Random", "nextLong", _, []) => {
            let high = i64::from(random_next(vm, o, 32)?);
            let low = i64::from(random_next(vm, o, 32)?);
            J((high << 32).wrapping_add(low))
        }
        ("java/util/Random", "nextDouble", _, []) => D(random_next_double(vm, o)?),
        ("java/util/Random", "nextFloat", _, []) => F(random_next_float(vm, o)?),
        ("java/util/Random", "nextBoolean", _, []) => I((random_next(vm, o, 1)? != 0) as i32),
        ("java/util/Random", "nextGaussian", _, []) => {
            if let Some(cached) = vm.obj(o)?.get("#gaussian") {
                vm.obj_mut(o)?.fields.remove("#gaussian");
                return Ok(Some(D(cached.double()?)));
            }
            loop {
                let v1 = 2.0 * random_next_double(vm, o)? - 1.0;
                let v2 = 2.0 * random_next_double(vm, o)? - 1.0;
                let s = v1 * v1 + v2 * v2;
                if s < 1.0 && s != 0.0 {
                    let multiplier = (-2.0 * s.ln() / s).sqrt();
                    let g1 = v1 * multiplier;
                    let g2 = v2 * multiplier;
                    vm.set(o, "#gaussian", D(g2))?;
                    break D(g1);
                }
            }
        }
        ("java/util/Random", "nextBytes", _, [bytes]) => {
            let len = vm.obj(*bytes)?.elements.len();
            let mut values = vm.obj(*bytes)?.elements.clone();
            let mut i = 0usize;
            while i < len {
                let mut rnd = random_next(vm, o, 32)?;
                for _ in 0..4 {
                    if i >= len {
                        break;
                    }
                    values[i] = I((rnd & 0xff) as i8 as i32);
                    rnd >>= 8;
                    i += 1;
                }
            }
            vm.obj_mut(*bytes)?.elements = values;
            Void
        }
        ("java/util/List" | "java/util/Set" | "java/util/Map", "copyOf", _, [v]) => {
            let items = vm.obj(*v)?.elements.clone();
            if items.iter().any(|item| *item == Null) {
                return Err(vm.exception("java/lang/NullPointerException"));
            }
            if c == "java/util/Set" {
                for (index, item) in items.iter().enumerate() {
                    for earlier in items.iter().take(index) {
                        if equals_value(vm, h, *earlier, *item)? {
                            return Err(vm.exception("java/lang/IllegalArgumentException"));
                        }
                    }
                }
            }
            if c == "java/util/Map" {
                for (index, pair) in items.chunks_exact(2).enumerate() {
                    for earlier in items.chunks_exact(2).take(index) {
                        if equals_value(vm, h, earlier[0], pair[0])? {
                            return Err(vm.exception("java/lang/IllegalArgumentException"));
                        }
                    }
                }
            }
            let copy = vm.sequence(c, &items)?;
            vm.set(copy, "#immutable", I(1))?;
            copy
        }
        ("java/util/List" | "java/util/Set", "of", _, values) => {
            let items = if d.starts_with("([L") && values.len() == 1 {
                vm.obj(values[0])?.elements.clone()
            } else {
                values.to_vec()
            };
            if items.iter().any(|item| *item == Null) {
                return Err(vm.exception("java/lang/NullPointerException"));
            }
            if c == "java/util/Set" {
                for (index, item) in items.iter().enumerate() {
                    for earlier in items.iter().take(index) {
                        if equals_value(vm, h, *earlier, *item)? {
                            return Err(vm.exception("java/lang/IllegalArgumentException"));
                        }
                    }
                }
            }
            let list = vm.sequence(c, &items)?;
            vm.set(list, "#immutable", I(1))?;
            list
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
        ("java/util/Iterator" | "java/util/ListIterator", "next", _, []) => {
            let (list, idx) = iterator(vm, o)?;
            let v = if vm.kind(list)? == "java/util/ServiceLoader" {
                service_instance(vm, h, list, idx)?
            } else {
                let value = vm.obj(list)?.elements.get(idx).copied();
                match value {
                    Some(value) => value,
                    None => return Err(vm.exception("java/util/NoSuchElementException")),
                }
            };
            vm.set(o, "#index", I(idx as i32 + 1))?;
            vm.set(o, "#last", I(idx as i32))?;
            v
        }
        ("java/util/Iterator" | "java/util/ListIterator", "hasNext", _, []) => {
            let (list, idx) = iterator(vm, o)?;
            I((idx < vm.obj(list)?.elements.len()) as i32)
        }
        ("java/util/Iterator" | "java/util/ListIterator", "remove", _, []) => {
            let (list, idx) = iterator(vm, o)?;
            ensure_mutable(vm, list)?;
            let last = vm.obj(o)?.get("#last").map(|v| v.int().unwrap_or(-1)).unwrap_or(-1);
            if last < 0 || last as usize >= vm.obj(list)?.elements.len() {
                return Err(vm.exception("java/lang/IllegalStateException"));
            }
            vm.obj_mut(list)?.elements.remove(last as usize);
            vm.set(o, "#index", I(if idx > last as usize { idx as i32 - 1 } else { idx as i32 }))?;
            vm.obj_mut(o)?.fields.remove("#last");
            Void
        }
        ("java/util/Iterator" | "java/util/ListIterator", "forEachRemaining", _, [consumer]) => {
            loop {
                let (list, idx) = iterator(vm, o)?;
                if idx >= vm.obj(list)?.elements.len() {
                    break;
                }
                let value = vm.obj(list)?.elements[idx];
                vm.set(o, "#index", I(idx as i32 + 1))?;
                vm.apply(h, *consumer, &[value])?;
            }
            Void
        }
        ("java/util/ListIterator", "hasPrevious", _, []) => {
            let (_, idx) = iterator(vm, o)?;
            I((idx > 0) as i32)
        }
        ("java/util/ListIterator", "previous", _, []) => {
            let (list, idx) = iterator(vm, o)?;
            if idx == 0 {
                return Err(vm.exception("java/util/NoSuchElementException"));
            }
            let value = vm.obj(list)?.elements[idx - 1];
            vm.set(o, "#index", I(idx as i32 - 1))?;
            value
        }
        ("java/util/ListIterator", "nextIndex", _, []) => {
            let (_, idx) = iterator(vm, o)?;
            I(idx as i32)
        }
        ("java/util/ListIterator", "previousIndex", _, []) => {
            let (_, idx) = iterator(vm, o)?;
            I(idx as i32 - 1)
        }
        ("java/util/ListIterator", "set", _, [value]) => {
            let (list, idx) = iterator(vm, o)?;
            ensure_settable(vm, list)?;
            if idx == 0 {
                return Err(vm.exception("java/lang/IllegalStateException"));
            }
            if let Some(slot) = vm.obj_mut(list)?.elements.get_mut(idx - 1) {
                *slot = *value;
            }
            Void
        }
        ("java/util/ListIterator", "add", _, [value]) => {
            let (list, idx) = iterator(vm, o)?;
            ensure_mutable(vm, list)?;
            vm.obj_mut(list)?.elements.insert(idx, *value);
            vm.set(o, "#index", I(idx as i32 + 1))?;
            Void
        }
        ("java/util/Date", "<init>", _, []) => {
            vm.set(o, "#millis", J(now_millis(h)))?;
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
            let tz = vm.timezone();
            vm.string(&crate::timezone::format_date_java(millis, &tz))?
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
        ("java/util/Calendar", "<init>", _, [I(year), I(month), I(day)]) => {
            calendar_init(vm, o, i64::from(*year), i64::from(*month), i64::from(*day), 0, 0, 0)?;
            Void
        }
        ("java/util/Calendar", "<init>", _, [I(year), I(month), I(day), I(hour), I(minute)]) => {
            calendar_init(vm, o, i64::from(*year), i64::from(*month), i64::from(*day), i64::from(*hour), i64::from(*minute), 0)?;
            Void
        }
        ("java/util/Calendar", "<init>", _, [I(year), I(month), I(day), I(hour), I(minute), I(second)]) => {
            calendar_init(vm, o, i64::from(*year), i64::from(*month), i64::from(*day), i64::from(*hour), i64::from(*minute), i64::from(*second))?;
            Void
        }
        ("java/util/Calendar", "isLeapYear", _, [I(year)]) => {
            let year = i64::from(*year);
            I(((year % 4 == 0 && year % 100 != 0) || year % 400 == 0) as i32)
        }
        ("java/util/Calendar", "<init>", _, _) => {
            if vm.obj(o)?.get("#millis").is_none() {
                vm.set(o, "#millis", J(now_millis(h)))?;
            }
            if vm.obj(o)?.get("#timezone").is_none_or(|tz| tz == Null) {
                let tz = default_timezone_object(vm)?;
                vm.set(o, "#timezone", tz)?;
            }
            Void
        }
        ("java/util/Calendar", "getInstance", _, []) => {
            let cal = vm.alloc("java/util/Calendar")?;
            vm.set(cal, "#millis", J(now_millis(h)))?;
            let tz = default_timezone_object(vm)?;
            vm.set(cal, "#timezone", tz)?;
            cal
        }
        ("java/util/Calendar", "getInstance", _, [tz]) => {
            let cal = vm.alloc("java/util/Calendar")?;
            vm.set(cal, "#millis", J(now_millis(h)))?;
            vm.set(cal, "#timezone", *tz)?;
            cal
        }
        ("java/util/Calendar", "getInstance", _, [tz, _]) => {
            let cal = vm.alloc("java/util/Calendar")?;
            vm.set(cal, "#millis", J(now_millis(h)))?;
            vm.set(cal, "#timezone", *tz)?;
            cal
        }
        ("java/util/Calendar", "getTimeZone", _, []) => {
            if let Some(tz) = vm.obj(o)?.get("#timezone") {
                if tz != Null {
                    return Ok(Some(tz));
                }
            }
            default_timezone_object(vm)?
        }
        ("java/util/Calendar", "setTimeZone", _, [tz]) => {
            vm.set(o, "#timezone", *tz)?;
            Void
        }
        ("java/util/Calendar", "get", _, [I(field)]) => {
            let millis = vm.obj(o)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
            let tz = calendar_timezone(vm, o);
            let fields = calendar_fields(millis, &tz);
            let value = match *field {
                0 => i64::from(fields.year > 0),
                1 => fields.year,
                2 => fields.month - 1,
                3 => (fields.day_of_year - 1) / 7 + 1,
                4 => (fields.day - 1) / 7 + 1,
                5 => fields.day,
                6 => fields.day_of_year,
                7 => fields.weekday + 1,
                8 => (fields.day - 1) / 7 + 1,
                9 => i64::from(fields.hour >= 12),
                10 => fields.hour % 12,
                11 => fields.hour,
                12 => fields.minute,
                13 => fields.second,
                14 => fields.millis,
                15 => fields.zone_offset,
                16 => fields.dst_offset,
                _ => 0,
            };
            I(value as i32)
        }
        ("java/util/Calendar", "set", _, [I(field), I(value)]) => {
            let millis = vm.obj(o)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
            let tz = calendar_timezone(vm, o);
            let mut fields = calendar_fields(millis, &tz);
            calendar_set_field(&mut fields, *field, i64::from(*value));
            let new_millis = calendar_to_millis(&fields, &tz);
            vm.set(o, "#millis", J(new_millis))?;
            Void
        }
        ("java/util/Calendar", "set", _, [I(year), I(month), I(day)]) => {
            let millis = vm.obj(o)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
            let tz = calendar_timezone(vm, o);
            let mut fields = calendar_fields(millis, &tz);
            fields.year = i64::from(*year);
            fields.month = i64::from(*month) + 1;
            fields.day = i64::from(*day);
            let new_millis = calendar_to_millis(&fields, &tz);
            vm.set(o, "#millis", J(new_millis))?;
            Void
        }
        ("java/util/Calendar", "set", _, [I(year), I(month), I(day), I(hour), I(minute)]) => {
            let millis = vm.obj(o)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
            let tz = calendar_timezone(vm, o);
            let mut fields = calendar_fields(millis, &tz);
            fields.year = i64::from(*year);
            fields.month = i64::from(*month) + 1;
            fields.day = i64::from(*day);
            fields.hour = i64::from(*hour);
            fields.minute = i64::from(*minute);
            let new_millis = calendar_to_millis(&fields, &tz);
            vm.set(o, "#millis", J(new_millis))?;
            Void
        }
        ("java/util/Calendar", "set", _, [I(year), I(month), I(day), I(hour), I(minute), I(second)]) => {
            let millis = vm.obj(o)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
            let tz = calendar_timezone(vm, o);
            let mut fields = calendar_fields(millis, &tz);
            fields.year = i64::from(*year);
            fields.month = i64::from(*month) + 1;
            fields.day = i64::from(*day);
            fields.hour = i64::from(*hour);
            fields.minute = i64::from(*minute);
            fields.second = i64::from(*second);
            let new_millis = calendar_to_millis(&fields, &tz);
            vm.set(o, "#millis", J(new_millis))?;
            Void
        }
        ("java/util/Calendar", "add", _, [I(field), I(amount)]) => {
            let millis = vm.obj(o)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
            let tz = calendar_timezone(vm, o);
            let mut fields = calendar_fields(millis, &tz);
            calendar_add(&mut fields, *field, i64::from(*amount));
            let new_millis = calendar_to_millis(&fields, &tz);
            vm.set(o, "#millis", J(new_millis))?;
            Void
        }
        ("java/util/Calendar", "getActualMaximum" | "getMaximum", _, [I(field)]) => {
            let millis = vm.obj(o)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
            let tz = calendar_timezone(vm, o);
            let fields = calendar_fields(millis, &tz);
            let value = match *field {
                1 => 292_278_993,
                2 => 11,
                5 => days_in_month(fields.year, fields.month),
                6 => {
                    if days_in_month(fields.year, 2) == 29 { 366 } else { 365 }
                }
                7 => 7,
                11 => 23,
                12 | 13 => 59,
                14 => 999,
                15 => 18 * 3_600_000,
                16 => i64::from(tz.dst_savings()) * 1000,
                _ => 0,
            };
            I(value as i32)
        }
        ("java/util/Calendar", "getActualMinimum" | "getMinimum", _, [I(field)]) => {
            let value = match *field {
                1 => 1,
                2 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12 | 13 | 14 => 0,
                _ => 0,
            };
            I(value)
        }
        ("java/util/Calendar", "getFirstDayOfWeek", _, []) => {
            I(vm.obj(o)?.get("#firstDayOfWeek").map_or(1, |v| v.int().unwrap_or(1)))
        }
        ("java/util/Calendar", "setFirstDayOfWeek", _, [I(value)]) => {
            vm.set(o, "#firstDayOfWeek", I(*value))?;
            Void
        }
        ("java/util/Calendar", "getMinimalDaysInFirstWeek", _, []) => {
            I(vm.obj(o)?.get("#minimalDays").map_or(1, |v| v.int().unwrap_or(1)))
        }
        ("java/util/Calendar", "setMinimalDaysInFirstWeek", _, [I(value)]) => {
            vm.set(o, "#minimalDays", I(*value))?;
            Void
        }
        ("java/util/Calendar", "isLenient", _, []) => {
            I(vm.obj(o)?.get("#lenient").map_or(1, |v| v.int().unwrap_or(1)))
        }
        ("java/util/Calendar", "setLenient", _, [I(value)]) => {
            vm.set(o, "#lenient", I(*value))?;
            Void
        }
        ("java/util/Calendar", "clear", _, []) => {
            vm.set(o, "#millis", J(0))?;
            Void
        }
        ("java/util/Calendar", "clear", _, [I(_)]) => Void,
        ("java/util/Calendar", "equals", _, [other]) => {
            let left = vm.obj(o)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
            let right = if *other == Null { i64::MIN } else { vm.obj(*other)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0)) };
            I((*other != Null && left == right) as i32)
        }
        ("java/util/Calendar", "compareTo", _, [other]) => {
            let left = vm.obj(o)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
            let right = vm.obj(*other)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
            I(left.cmp(&right) as i32)
        }
        ("java/util/Calendar", "hashCode", _, []) => {
            let millis = vm.obj(o)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0));
            I((millis ^ (millis >> 32)) as i32)
        }
        ("java/util/TimeZone", "getTimeZone", _, [id]) => {
            let id = vm.text(*id)?.to_owned();
            timezone_object(vm, &id)?
        }
        ("java/util/TimeZone", "getDefault", _, []) => default_timezone_object(vm)?,
        ("java/util/TimeZone", "setDefault", _, [tz]) => {
            if *tz == Null {
                let data = crate::timezone::local();
                vm.set_timezone(data);
            } else {
                let data = timezone_for_object(vm, *tz);
                vm.set_timezone(data);
            }
            Void
        }
        ("java/util/TimeZone", "getID", _, []) => {
            if let Some(id) = vm.obj(o)?.get("#id") {
                if id != Null {
                    return Ok(Some(id));
                }
            }
            vm.string("UTC")?
        }
        ("java/util/TimeZone", "setID", _, [id]) => {
            let text = vm.text(*id)?.to_owned();
            let value = vm.string(&text)?;
            vm.set(o, "#id", value)?;
            Void
        }
        ("java/util/TimeZone", "getRawOffset", _, []) => {
            let tz = timezone_for_object(vm, o);
            I(tz.raw_offset() * 1000)
        }
        ("java/util/TimeZone", "getOffset", _, [J(date)]) => {
            let tz = timezone_for_object(vm, o);
            I(tz.offset_at_millis(*date) * 1000)
        }
        ("java/util/TimeZone", "getOffset", _, [I(_era), I(year), I(month), I(day), I(_dow), I(ms)]) => {
            let tz = timezone_for_object(vm, o);
            let naive = days_from_civil(i64::from(*year), i64::from(*month) + 1, i64::from(*day)) * 86_400_000
                + i64::from(*ms);
            I(tz.offset_at_millis(naive) * 1000)
        }
        ("java/util/TimeZone", "getDSTSavings", _, []) => {
            let tz = timezone_for_object(vm, o);
            I(tz.dst_savings() * 1000)
        }
        ("java/util/TimeZone", "useDaylightTime" | "observesDaylightTime", _, []) => {
            let tz = timezone_for_object(vm, o);
            I(tz.use_daylight() as i32)
        }
        ("java/util/TimeZone", "inDaylightTime", _, [date]) => {
            let millis = if *date == Null { 0 } else { vm.obj(*date)?.get("#millis").map_or(0, |v| v.long().unwrap_or(0)) };
            let tz = timezone_for_object(vm, o);
            I(tz.type_at_seconds(millis.div_euclid(1000)).is_some_and(|t| t.is_dst) as i32)
        }
        ("java/util/TimeZone", "getDisplayName", _, []) => {
            let tz = timezone_for_object(vm, o);
            let locale = crate::timezone::default_locale();
            vm.string(&tz.display_name_for_locale(false, 1, &locale))?
        }
        ("java/util/TimeZone", "getDisplayName", _, [I(daylight)]) => {
            let tz = timezone_for_object(vm, o);
            let locale = crate::timezone::default_locale();
            vm.string(&tz.display_name_for_locale(*daylight != 0, 1, &locale))?
        }
        ("java/util/TimeZone", "getDisplayName", _, [I(daylight), I(style)]) => {
            let tz = timezone_for_object(vm, o);
            let locale = crate::timezone::default_locale();
            vm.string(&tz.display_name_for_locale(*daylight != 0, *style, &locale))?
        }
        ("java/util/TimeZone", "getDisplayName", _, [I(daylight), I(style), locale]) => {
            let locale = if *locale == Null {
                crate::timezone::default_locale()
            } else {
                vm.text(*locale)?.to_owned()
            };
            let tz = timezone_for_object(vm, o);
            vm.string(&tz.display_name_for_locale(*daylight != 0, *style, &locale))?
        }
        ("java/util/TimeZone", "toString", _, []) => {
            let tz = timezone_for_object(vm, o);
            vm.string(&tz.to_zone_info_string())?
        }
        ("java/util/TimeZone", "equals", _, [other]) => {
            let left = timezone_for_object(vm, o).id().to_owned();
            let right = if *other == Null { String::new() } else { timezone_for_object(vm, *other).id().to_owned() };
            I((*other != Null && left == right) as i32)
        }
        ("java/util/TimeZone", "hashCode", _, []) => {
            let id = timezone_for_object(vm, o).id().to_owned();
            let mut hash = 0i32;
            for c in id.encode_utf16() {
                hash = hash.wrapping_mul(31).wrapping_add(c as i32);
            }
            I(hash)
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
            let msb = *msb as u64;
            let lsb = *lsb as u64;
            let text = format!(
                "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
                (msb >> 32) as u32,
                (msb >> 16) as u16,
                msb as u16,
                (lsb >> 48) as u16,
                lsb & 0xffff_ffff_ffff
            );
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
        ("java/util/Locale", "<init>", _, [language]) => {
            let language = vm.text(*language)?.to_ascii_lowercase();
            vm.reserve(language.len())?;
            vm.obj_mut(o)?.text = language;
            Void
        }
        ("java/util/Locale", "<init>", _, [language, country]) => {
            let language = vm.text(*language)?.to_ascii_lowercase();
            let country = vm.text(*country)?.to_ascii_uppercase();
            let text = if country.is_empty() {
                language
            } else {
                format!("{language}_{country}")
            };
            vm.reserve(text.len())?;
            vm.obj_mut(o)?.text = text;
            Void
        }
        ("java/util/Locale", "<init>", _, [language, country, variant]) => {
            let language = vm.text(*language)?.to_ascii_lowercase();
            let country = vm.text(*country)?.to_ascii_uppercase();
            let variant = vm.text(*variant)?.to_owned();
            let mut text = language;
            if !country.is_empty() || !variant.is_empty() {
                text.push('_');
                text.push_str(&country);
            }
            if !variant.is_empty() {
                text.push('_');
                text.push_str(&variant);
            }
            vm.reserve(text.len())?;
            vm.obj_mut(o)?.text = text;
            Void
        }
        ("java/util/Locale", "toString", _, []) => vm.string(&vm.text(o)?.to_owned())?,
        ("java/util/Locale", "getLanguage", _, []) => {
            let text = vm.text(o)?.to_owned();
            vm.string(crate::locale_names::language(&text))?
        }
        ("java/util/Locale", "getCountry", _, []) => {
            let text = vm.text(o)?.to_owned();
            vm.string(crate::locale_names::country(&text))?
        }
        ("java/util/Locale", "getScript", _, []) => {
            let text = vm.text(o)?.to_owned();
            vm.string(crate::locale_names::script(&text))?
        }
        ("java/util/Locale", "getVariant", _, []) => {
            let text = vm.text(o)?.to_owned();
            vm.string(crate::locale_names::variant(&text))?
        }
        ("java/util/Locale", "toLanguageTag", _, []) => {
            let text = vm.text(o)?.to_owned();
            vm.string(&crate::locale_names::to_language_tag(&text))?
        }
        ("java/util/Locale", "forLanguageTag", _, [tag]) => {
            let text = crate::locale_names::from_language_tag(vm.text(*tag)?);
            vm.intern("java/util/Locale", &text)?
        }
        ("java/util/Locale", "getAvailableLocales", _, []) => {
            let mut locales = Vec::new();
            for locale in crate::locale_names::locales() {
                locales.push(vm.intern("java/util/Locale", locale)?);
            }
            vm.sequence("[Ljava/util/Locale;", &locales)?
        }
        ("java/util/Locale", "of", _, [language]) => {
            let language = vm.text(*language)?.to_ascii_lowercase();
            vm.intern("java/util/Locale", &language)?
        }
        ("java/util/Locale", "of", _, [language, country]) => {
            let language = vm.text(*language)?.to_ascii_lowercase();
            let country = vm.text(*country)?.to_ascii_uppercase();
            let text = if country.is_empty() {
                language
            } else {
                format!("{language}_{country}")
            };
            vm.intern("java/util/Locale", &text)?
        }
        ("java/util/Locale", "of", _, [language, country, variant]) => {
            let language = vm.text(*language)?.to_ascii_lowercase();
            let country = vm.text(*country)?.to_ascii_uppercase();
            let variant = vm.text(*variant)?.to_owned();
            let mut text = language;
            if !country.is_empty() || !variant.is_empty() {
                text.push('_');
                text.push_str(&country);
            }
            if !variant.is_empty() {
                text.push('_');
                text.push_str(&variant);
            }
            vm.intern("java/util/Locale", &text)?
        }
        ("java/util/Locale", "getDefault", _, []) => {
            let locale = crate::timezone::default_locale();
            vm.intern("java/util/Locale", &locale)?
        }
        ("java/util/Locale", "getDefault", _, [_]) => {
            let locale = crate::timezone::default_locale();
            vm.intern("java/util/Locale", &locale)?
        }
        ("java/util/Locale", "setDefault", _, [locale]) => {
            let locale = if *locale == Null {
                "en_US".to_owned()
            } else {
                vm.text(*locale)?.to_owned()
            };
            crate::timezone::set_default_locale(&locale);
            Void
        }
        ("java/util/Locale", "setDefault", _, [_, locale]) => {
            let locale = if *locale == Null {
                "en_US".to_owned()
            } else {
                vm.text(*locale)?.to_owned()
            };
            crate::timezone::set_default_locale(&locale);
            Void
        }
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

fn collection_immutable(vm: &Vm, o: Value) -> bool {
    vm.obj(o)
        .map(|obj| obj.get("#immutable").is_some())
        .unwrap_or(false)
}

fn collection_fixed(vm: &Vm, o: Value) -> bool {
    vm.obj(o)
        .map(|obj| obj.get("#fixed").is_some())
        .unwrap_or(false)
}

fn ensure_mutable(vm: &mut Vm, o: Value) -> Result<()> {
    if collection_immutable(vm, o) || collection_fixed(vm, o) {
        Err(vm.exception("java/lang/UnsupportedOperationException"))
    } else {
        Ok(())
    }
}

fn ensure_settable(vm: &mut Vm, o: Value) -> Result<()> {
    if collection_immutable(vm, o) {
        Err(vm.exception("java/lang/UnsupportedOperationException"))
    } else {
        Ok(())
    }
}

fn list_position(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    o: Value,
    needle: Value,
) -> Result<Option<usize>> {
    let items = vm.obj(o)?.elements.clone();
    for (index, item) in items.iter().enumerate() {
        if equals_value(vm, h, *item, needle)? {
            return Ok(Some(index));
        }
    }
    Ok(None)
}

fn map_position(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    o: Value,
    key: Value,
) -> Result<Option<usize>> {
    let items = vm.obj(o)?.elements.clone();
    for (index, pair) in items.chunks_exact(2).enumerate() {
        if equals_value(vm, h, pair[0], key)? {
            return Ok(Some(index));
        }
    }
    Ok(None)
}

fn collection_hash(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    o: Value,
    map: bool,
    set: bool,
) -> Result<i32> {
    let items = vm.obj(o)?.elements.clone();
    if map {
        let mut hash: i32 = 0;
        for pair in items.chunks_exact(2) {
            hash = hash.wrapping_add(hash_value(vm, h, pair[0])? ^ hash_value(vm, h, pair[1])?);
        }
        Ok(hash)
    } else if set {
        let mut hash: i32 = 0;
        for item in items {
            hash = hash.wrapping_add(hash_value(vm, h, item)?);
        }
        Ok(hash)
    } else {
        let mut hash: i32 = 1;
        for item in items {
            hash = hash.wrapping_mul(31).wrapping_add(hash_value(vm, h, item)?);
        }
        Ok(hash)
    }
}

fn collection_equals(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    o: Value,
    other: Value,
    map: bool,
    set: bool,
) -> Result<bool> {
    if other == Null {
        return Ok(false);
    }
    let other_class = vm.kind(other)?.to_owned();
    if map {
        if !is_a(&other_class, "java/util/Map") {
            return Ok(false);
        }
        let left = vm.obj(o)?.elements.clone();
        let right = vm.obj(other)?.elements.clone();
        if left.len() != right.len() {
            return Ok(false);
        }
        for pair in left.chunks_exact(2) {
            let Some(pos) = map_position(vm, h, other, pair[0])? else {
                return Ok(false);
            };
            if !equals_value(vm, h, pair[1], right[2 * pos + 1])? {
                return Ok(false);
            }
        }
        Ok(true)
    } else if set {
        if !is_a(&other_class, "java/util/Set") {
            return Ok(false);
        }
        let left = vm.obj(o)?.elements.clone();
        let right = vm.obj(other)?.elements.clone();
        if left.len() != right.len() {
            return Ok(false);
        }
        for item in left {
            if list_position(vm, h, other, item)?.is_none() {
                return Ok(false);
            }
        }
        Ok(true)
    } else {
        if !is_a(&other_class, "java/util/List") {
            return Ok(false);
        }
        let left = vm.obj(o)?.elements.clone();
        let right = vm.obj(other)?.elements.clone();
        if left.len() != right.len() {
            return Ok(false);
        }
        for (a, b) in left.iter().zip(right.iter()) {
            if !equals_value(vm, h, *a, *b)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

fn collection_to_array(vm: &mut Vm, o: Value, target: Option<Value>) -> Result<Value> {
    let items = vm.obj(o)?.elements.clone();
    if let Some(target) = target {
        if target == Null {
            return Err(vm.exception("java/lang/NullPointerException"));
        }
        let kind = vm.kind(target)?.to_owned();
        if !kind.starts_with('[') {
            return Err(vm.exception("java/lang/ArrayStoreException"));
        }
        let component = kind[1..].to_owned();
        if items.len() <= vm.obj(target)?.elements.len() {
            let mut elements = vm.obj(target)?.elements.clone();
            for (index, item) in items.iter().enumerate() {
                if !item.matches(&component) {
                    return Err(vm.exception("java/lang/ArrayStoreException"));
                }
                elements[index] = *item;
            }
            if items.len() < elements.len() {
                elements[items.len()] = Null;
            }
            vm.obj_mut(target)?.elements = elements;
            Ok(target)
        } else {
            vm.sequence(&kind, &items)
        }
    } else {
        vm.sequence("[Ljava/lang/Object;", &items)
    }
}

fn collection_add_all(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    o: Value,
    other: Value,
    set: bool,
) -> Result<bool> {
    let items = vm.obj(other)?.elements.clone();
    let mut changed = false;
    for item in items {
        if set {
            if list_position(vm, h, o, item)?.is_none() {
                vm.reserve(32)?;
                vm.obj_mut(o)?.elements.push(item);
                changed = true;
            }
        } else {
            vm.reserve(32)?;
            vm.obj_mut(o)?.elements.push(item);
            changed = true;
        }
    }
    Ok(changed)
}

fn map_put(
    vm: &mut Vm,
    h: &mut dyn Bindings,
    o: Value,
    key: Value,
    value: Value,
) -> Result<Value> {
    let pos = map_position(vm, h, o, key)?;
    if let Some(index) = pos {
        let old = vm.obj(o)?.elements[2 * index + 1];
        vm.obj_mut(o)?.elements[2 * index + 1] = value;
        Ok(old)
    } else {
        vm.reserve(64)?;
        vm.obj_mut(o)?.elements.extend([key, value]);
        Ok(Null)
    }
}

fn map_remove_at(vm: &mut Vm, o: Value, index: usize) -> Result<Value> {
    let old = vm.obj(o)?.elements[2 * index + 1];
    vm.obj_mut(o)?.elements.drain(2 * index..2 * index + 2);
    Ok(old)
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
    let set = is_a(c, "java/util/Set");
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
            let kind = vm.kind(*x).ok().map(str::to_owned);
            if kind.as_deref().is_some_and(|k| is_a(k, "java/util/Map") || is_a(k, "java/util/Collection")) {
                let members = vm.obj(*x)?.elements.clone();
                vm.reserve(members.len() * 16)?;
                vm.obj_mut(o)?.elements = members;
            }
            Void
        }
        ("isEmpty", []) => I(vm.obj(o)?.elements.is_empty() as i32),
        ("size", []) => I((vm.obj(o)?.elements.len() / if map { 2 } else { 1 }) as i32),
        ("clear", []) => {
            ensure_mutable(vm, o)?;
            vm.obj_mut(o)?.elements.clear();
            Void
        }
        ("stream" | "parallelStream", []) if !map => {
            vm.sequence("java/util/stream/Stream", &vm.obj(o)?.elements.clone())?
        }
        ("iterator", []) if !map => {
            let i = vm.alloc("java/util/Iterator")?;
            vm.set(i, "#list", o)?;
            vm.set(i, "#index", I(0))?;
            i
        }
        ("listIterator", []) if !map => {
            let i = vm.alloc("java/util/ListIterator")?;
            vm.set(i, "#list", o)?;
            vm.set(i, "#index", I(0))?;
            i
        }
        ("add", [I(index), value]) if !map => {
            ensure_mutable(vm, o)?;
            let len = vm.obj(o)?.elements.len();
            if *index < 0 || *index as usize > len {
                return Err(vm.exception("java/lang/IndexOutOfBoundsException"));
            }
            vm.reserve(32)?;
            vm.obj_mut(o)?.elements.insert(*index as usize, *value);
            Void
        }
        ("add", [x]) if !map => {
            ensure_mutable(vm, o)?;
            if set && list_position(vm, h, o, *x)?.is_some() {
                I(0)
            } else {
                vm.reserve(32)?;
                vm.obj_mut(o)?.elements.push(*x);
                I(1)
            }
        }
        ("addAll", [I(index), other]) if !map => {
            ensure_mutable(vm, o)?;
            let len = vm.obj(o)?.elements.len();
            if *index < 0 || *index as usize > len {
                return Err(vm.exception("java/lang/IndexOutOfBoundsException"));
            }
            let items = vm.obj(*other)?.elements.clone();
            if items.is_empty() {
                I(0)
            } else {
                vm.reserve(items.len() * 16)?;
                let mut elements = vm.obj(o)?.elements.clone();
                elements.splice(*index as usize..*index as usize, items);
                vm.obj_mut(o)?.elements = elements;
                I(1)
            }
        }
        ("addAll", [other]) if !map => {
            ensure_mutable(vm, o)?;
            I(collection_add_all(vm, h, o, *other, set)? as i32)
        }
        ("addAll", [other]) if map => {
            ensure_mutable(vm, o)?;
            let entries = vm.obj(*other)?.elements.clone();
            let mut changed = false;
            for pair in entries.chunks_exact(2) {
                if map_position(vm, h, o, pair[0])?.is_none() {
                    changed = true;
                }
                map_put(vm, h, o, pair[0], pair[1])?;
            }
            I(changed as i32)
        }
        ("get", [I(index)]) if !map => {
            if *index < 0 {
                return Err(vm.exception("java/lang/IndexOutOfBoundsException"));
            }
            match vm.obj(o)?.elements.get(*index as usize) {
                Some(x) => *x,
                None => return Err(vm.exception("java/lang/IndexOutOfBoundsException")),
            }
        }
        ("set", [I(index), value]) if !map => {
            ensure_settable(vm, o)?;
            let len = vm.obj(o)?.elements.len();
            if *index < 0 || *index as usize >= len {
                return Err(vm.exception("java/lang/IndexOutOfBoundsException"));
            }
            let old = &mut vm.obj_mut(o)?.elements[*index as usize];
            std::mem::replace(old, *value)
        }
        ("remove", [I(index)]) if !map => {
            ensure_mutable(vm, o)?;
            if *index < 0 || *index as usize >= vm.obj(o)?.elements.len() {
                return Err(vm.exception("java/lang/IndexOutOfBoundsException"));
            }
            vm.obj_mut(o)?.elements.remove(*index as usize)
        }
        ("remove", [key]) if !map => {
            ensure_mutable(vm, o)?;
            if let Some(index) = list_position(vm, h, o, *key)? {
                vm.obj_mut(o)?.elements.remove(index);
                I(1)
            } else {
                I(0)
            }
        }
        ("remove", [key, value]) if map => {
            ensure_mutable(vm, o)?;
            if let Some(index) = map_position(vm, h, o, *key)? {
                let current = vm.obj(o)?.elements[2 * index + 1];
                if equals_value(vm, h, current, *value)? {
                    map_remove_at(vm, o, index)?;
                    I(1)
                } else {
                    I(0)
                }
            } else {
                I(0)
            }
        }
        ("remove", [key]) if map => {
            ensure_mutable(vm, o)?;
            if let Some(index) = map_position(vm, h, o, *key)? {
                map_remove_at(vm, o, index)?
            } else {
                Null
            }
        }
        ("contains", [k]) if !map => I(list_position(vm, h, o, *k)?.is_some() as i32),
        ("containsKey", [k]) if map => I(map_position(vm, h, o, *k)?.is_some() as i32),
        ("containsValue", [x]) if map => {
            vm.charge(vm.obj(o)?.elements.len() as u64)?;
            let items = vm.obj(o)?.elements.clone();
            let mut found = false;
            for pair in items.chunks_exact(2) {
                if equals_value(vm, h, pair[1], *x)? {
                    found = true;
                    break;
                }
            }
            I(found as i32)
        }
        ("containsAll", [other]) if !map => {
            let items = vm.obj(*other)?.elements.clone();
            let mut all = true;
            for item in items {
                if list_position(vm, h, o, item)?.is_none() {
                    all = false;
                    break;
                }
            }
            I(all as i32)
        }
        ("removeAll", [other]) if !map => {
            ensure_mutable(vm, o)?;
            let items = vm.obj(*other)?.elements.clone();
            let mut changed = false;
            for item in items {
                while let Some(index) = list_position(vm, h, o, item)? {
                    vm.obj_mut(o)?.elements.remove(index);
                    changed = true;
                }
            }
            I(changed as i32)
        }
        ("retainAll", [other]) if !map => {
            ensure_mutable(vm, o)?;
            let items = vm.obj(o)?.elements.clone();
            let mut kept = Vec::new();
            let mut changed = false;
            for item in items {
                if list_position(vm, h, *other, item)?.is_some() {
                    kept.push(item);
                } else {
                    changed = true;
                }
            }
            vm.obj_mut(o)?.elements = kept;
            I(changed as i32)
        }
        ("removeIf", [predicate]) if !map => {
            ensure_mutable(vm, o)?;
            let items = vm.obj(o)?.elements.clone();
            let mut kept = Vec::new();
            let mut changed = false;
            for item in items {
                let result = vm.apply(h, *predicate, &[item])?;
                if value_bool(vm, result)? {
                    changed = true;
                } else {
                    kept.push(item);
                }
            }
            vm.obj_mut(o)?.elements = kept;
            I(changed as i32)
        }
        ("indexOf", [key]) if !map => {
            I(list_position(vm, h, o, *key)?.map_or(-1, |i| i as i32))
        }
        ("lastIndexOf", [key]) if !map => {
            let items = vm.obj(o)?.elements.clone();
            let mut found = -1;
            for (index, item) in items.iter().enumerate().rev() {
                if equals_value(vm, h, *item, *key)? {
                    found = index as i32;
                    break;
                }
            }
            I(found)
        }
        ("toArray", []) => collection_to_array(vm, o, None)?,
        ("toArray", [target]) => collection_to_array(vm, o, Some(*target))?,
        ("equals", [other]) => I(collection_equals(vm, h, o, *other, map, set)? as i32),
        ("hashCode", []) => I(collection_hash(vm, h, o, map, set)?),
        ("subList", [I(from), I(to)]) if !map => {
            let len = vm.obj(o)?.elements.len() as i64;
            let from = i64::from(*from);
            let to = i64::from(*to);
            if from < 0 || to < 0 || from > to || to > len {
                return Err(vm.exception("java/lang/IndexOutOfBoundsException"));
            }
            let items = vm.obj(o)?.elements[from as usize..to as usize].to_vec();
            vm.sequence("java/util/List", &items)?
        }
        ("replaceAll", [function]) if !map => {
            ensure_mutable(vm, o)?;
            let items = vm.obj(o)?.elements.clone();
            let mut replaced = Vec::with_capacity(items.len());
            for item in items {
                replaced.push(vm.apply(h, *function, &[item])?);
            }
            vm.obj_mut(o)?.elements = replaced;
            Void
        }
        ("getFirst", []) if !map => {
            vm.obj(o)?
                .elements
                .first()
                .copied()
                .ok_or_else(|| vm.exception("java/util/NoSuchElementException"))?
        }
        ("getLast", []) if !map => {
            vm.obj(o)?
                .elements
                .last()
                .copied()
                .ok_or_else(|| vm.exception("java/util/NoSuchElementException"))?
        }
        ("addFirst" | "push", [value]) if !map => {
            ensure_mutable(vm, o)?;
            vm.reserve(32)?;
            vm.obj_mut(o)?.elements.insert(0, *value);
            Void
        }
        ("addLast", [value]) if !map => {
            ensure_mutable(vm, o)?;
            vm.reserve(32)?;
            vm.obj_mut(o)?.elements.push(*value);
            Void
        }
        ("offer" | "offerLast", [value]) if !map => {
            ensure_mutable(vm, o)?;
            vm.reserve(32)?;
            vm.obj_mut(o)?.elements.push(*value);
            I(1)
        }
        ("offerFirst", [value]) if !map => {
            ensure_mutable(vm, o)?;
            vm.reserve(32)?;
            vm.obj_mut(o)?.elements.insert(0, *value);
            I(1)
        }
        ("removeFirst" | "pop", []) if !map => {
            ensure_mutable(vm, o)?;
            if vm.obj(o)?.elements.is_empty() {
                return Err(vm.exception("java/util/NoSuchElementException"));
            }
            vm.obj_mut(o)?.elements.remove(0)
        }
        ("removeLast", []) if !map => {
            ensure_mutable(vm, o)?;
            vm.obj_mut(o)?
                .elements
                .pop()
                .ok_or_else(|| vm.exception("java/util/NoSuchElementException"))?
        }
        ("poll" | "pollFirst", []) if !map => {
            ensure_mutable(vm, o)?;
            if vm.obj(o)?.elements.is_empty() {
                Null
            } else {
                vm.obj_mut(o)?.elements.remove(0)
            }
        }
        ("pollLast", []) if !map => {
            ensure_mutable(vm, o)?;
            vm.obj_mut(o)?.elements.pop().unwrap_or(Null)
        }
        ("peek" | "peekFirst", []) if !map => {
            vm.obj(o)?.elements.first().copied().unwrap_or(Null)
        }
        ("peekLast", []) if !map => {
            vm.obj(o)?.elements.last().copied().unwrap_or(Null)
        }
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
                let entry = vm.sequence("java/util/Map$Entry", &[pair[0], pair[1]])?;
                vm.set(entry, "#map", o)?;
                vm.set(entry, "#key", pair[0])?;
                out.push(entry);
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
        ("putAll", [other]) if map => {
            ensure_mutable(vm, o)?;
            let entries = vm.obj(*other)?.elements.clone();
            for pair in entries.chunks_exact(2) {
                map_put(vm, h, o, pair[0], pair[1])?;
            }
            Void
        }
        ("putIfAbsent", [k, v]) if map => {
            ensure_mutable(vm, o)?;
            if let Some(index) = map_position(vm, h, o, *k)? {
                let current = vm.obj(o)?.elements[2 * index + 1];
                if current != Null {
                    current
                } else {
                    vm.obj_mut(o)?.elements[2 * index + 1] = *v;
                    Null
                }
            } else {
                map_put(vm, h, o, *k, *v)?;
                Null
            }
        }
        ("get" | "put" | "getOrDefault", [k, ..]) if map => {
            vm.charge(vm.obj(o)?.elements.len() as u64)?;
            let pos = map_position(vm, h, o, *k)?;
            let old = pos.map(|i| vm.obj(o).unwrap().elements[2 * i + 1]);
            if n == "getOrDefault" {
                old.unwrap_or(*a.get(1).ok_or("missing default")?)
            } else if n == "put" {
                ensure_mutable(vm, o)?;
                let value = *a.get(1).ok_or("missing value")?;
                if c.ends_with("BiMap") {
                    let items = vm.obj(o)?.elements.clone();
                    for (index, pair) in items.chunks_exact(2).enumerate() {
                        if pos != Some(index) && equals_value(vm, h, pair[1], value)? {
                            return Err(vm.exception("java/lang/IllegalArgumentException"));
                        }
                    }
                }
                if let Some(index) = pos {
                    let old = vm.obj(o)?.elements[2 * index + 1];
                    vm.obj_mut(o)?.elements[2 * index + 1] = value;
                    old
                } else {
                    vm.reserve(64)?;
                    vm.obj_mut(o)?.elements.extend([*k, value]);
                    Null
                }
            } else {
                old.unwrap_or(Null)
            }
        }
        ("replace", [k, v]) if map => {
            ensure_mutable(vm, o)?;
            if let Some(index) = map_position(vm, h, o, *k)? {
                let old = vm.obj(o)?.elements[2 * index + 1];
                vm.obj_mut(o)?.elements[2 * index + 1] = *v;
                old
            } else {
                Null
            }
        }
        ("replace", [k, old_value, new_value]) if map => {
            ensure_mutable(vm, o)?;
            if let Some(index) = map_position(vm, h, o, *k)? {
                let current = vm.obj(o)?.elements[2 * index + 1];
                if equals_value(vm, h, current, *old_value)? {
                    vm.obj_mut(o)?.elements[2 * index + 1] = *new_value;
                    I(1)
                } else {
                    I(0)
                }
            } else {
                I(0)
            }
        }
        ("replaceAll", [function]) if map => {
            ensure_mutable(vm, o)?;
            let entries = vm.obj(o)?.elements.clone();
            let mut replaced = Vec::with_capacity(entries.len());
            for pair in entries.chunks_exact(2) {
                let value = vm.apply(h, *function, &[pair[0], pair[1]])?;
                replaced.push(pair[0]);
                replaced.push(value);
            }
            vm.obj_mut(o)?.elements = replaced;
            Void
        }
        ("computeIfAbsent", [key, function]) if map => {
            ensure_mutable(vm, o)?;
            if let Some(index) = map_position(vm, h, o, *key)? {
                let current = vm.obj(o)?.elements[2 * index + 1];
                if current != Null {
                    return Ok(Some(current));
                }
            }
            let value = vm.apply(h, *function, &[*key])?;
            if value != Null {
                map_put(vm, h, o, *key, value)?;
            }
            value
        }
        ("computeIfPresent", [key, function]) if map => {
            ensure_mutable(vm, o)?;
            let Some(index) = map_position(vm, h, o, *key)? else {
                return Ok(Some(Null));
            };
            let current = vm.obj(o)?.elements[2 * index + 1];
            if current == Null {
                return Ok(Some(Null));
            }
            let value = vm.apply(h, *function, &[*key, current])?;
            if value == Null {
                map_remove_at(vm, o, index)?;
            } else {
                vm.obj_mut(o)?.elements[2 * index + 1] = value;
            }
            value
        }
        ("compute", [key, function]) if map => {
            ensure_mutable(vm, o)?;
            let pos = map_position(vm, h, o, *key)?;
            let current = pos.map(|i| vm.obj(o).unwrap().elements[2 * i + 1]).unwrap_or(Null);
            let value = vm.apply(h, *function, &[*key, current])?;
            if value == Null {
                if let Some(index) = pos {
                    map_remove_at(vm, o, index)?;
                }
            } else if let Some(index) = pos {
                vm.obj_mut(o)?.elements[2 * index + 1] = value;
            } else {
                map_put(vm, h, o, *key, value)?;
            }
            value
        }
        ("merge", [key, value, function]) if map => {
            ensure_mutable(vm, o)?;
            let pos = map_position(vm, h, o, *key)?;
            let current = pos.map(|i| vm.obj(o).unwrap().elements[2 * i + 1]).unwrap_or(Null);
            let result = if current == Null {
                *value
            } else {
                vm.apply(h, *function, &[current, *value])?
            };
            if result == Null {
                if let Some(index) = pos {
                    map_remove_at(vm, o, index)?;
                }
            } else if let Some(index) = pos {
                vm.obj_mut(o)?.elements[2 * index + 1] = result;
            } else {
                map_put(vm, h, o, *key, result)?;
            }
            result
        }
        ("toString", []) => {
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
