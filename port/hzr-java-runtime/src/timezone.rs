//! Bounded local timezone discovery and TZif parsing.
//!
//! Discovery checks `TZ`, then the platform source: the Windows registry,
//! Foundation `NSTimeZone` on Apple platforms, or the TZif database on Unix.
//! Reads are size-limited and never execute guest code.
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use crate::timezone_names;

static DEFAULT_LOCALE: OnceLock<Mutex<Option<String>>> = OnceLock::new();

pub fn set_default_locale(locale: &str) {
    let normalized = timezone_names::normalize_locale(locale);
    let value = if normalized.is_empty() {
        locale.to_owned()
    } else {
        normalized
    };
    if let Ok(mut guard) = DEFAULT_LOCALE.get_or_init(|| Mutex::new(None)).lock() {
        *guard = Some(value);
    }
}

const MAX_TZIF: usize = 1024 * 1024;
const MAX_TRANSITIONS: usize = 100_000;
const MAX_TYPES: usize = 256;
const MAX_CHARS: usize = 65_536;
const CURRENT_DST_REFERENCE: i64 = 1_577_836_800;

#[derive(Clone, Debug)]
pub struct ZoneType {
    pub offset: i32,
    pub is_dst: bool,
    pub abbrev: String,
}

#[derive(Clone, Debug)]
pub struct TimeZoneData {
    id: String,
    transitions: Vec<i64>,
    transition_types: Vec<u8>,
    types: Vec<ZoneType>,
    fixed_offset: Option<i32>,
}

impl TimeZoneData {
    pub fn utc() -> Self {
        Self::fixed("UTC", 0)
    }

    pub fn fixed(id: &str, offset_seconds: i32) -> Self {
        Self {
            id: id.to_owned(),
            transitions: Vec::new(),
            transition_types: Vec::new(),
            types: vec![ZoneType {
                offset: offset_seconds,
                is_dst: false,
                abbrev: fixed_abbrev(id, offset_seconds),
            }],
            fixed_offset: Some(offset_seconds),
        }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn raw_offset(&self) -> i32 {
        if let Some(offset) = self.fixed_offset {
            return offset;
        }
        if self.transitions.is_empty() {
            return self.types.first().map_or(0, |t| t.offset);
        }
        for index in (0..self.transitions.len()).rev() {
            let ty = self.transition_types.get(index).copied().unwrap_or(0) as usize;
            if let Some(t) = self.types.get(ty) {
                if !t.is_dst {
                    return t.offset;
                }
            }
        }
        self.types
            .iter()
            .find(|t| !t.is_dst)
            .or_else(|| self.types.first())
            .map_or(0, |t| t.offset)
    }

    pub fn offset_at_seconds(&self, epoch_seconds: i64) -> i32 {
        if let Some(offset) = self.fixed_offset {
            return offset;
        }
        let Some(index) = self.transition_index(epoch_seconds) else {
            return self.types.first().map_or(0, |t| t.offset);
        };
        self.types
            .get(index)
            .map_or(0, |t| t.offset)
    }

    pub fn offset_at_millis(&self, epoch_millis: i64) -> i32 {
        self.offset_at_seconds(epoch_millis.div_euclid(1000))
    }

    fn transition_index(&self, epoch_seconds: i64) -> Option<usize> {
        if self.transitions.is_empty() {
            return Some(0);
        }
        let position = self.transitions.partition_point(|&t| t <= epoch_seconds);
        if position == 0 {
            return Some(0);
        }
        Some(
            self.transition_types
                .get(position - 1)
                .copied()
                .unwrap_or(0) as usize,
        )
    }

    pub fn type_at_seconds(&self, epoch_seconds: i64) -> Option<&ZoneType> {
        let index = self.transition_index(epoch_seconds)?;
        self.types.get(index)
    }

    pub fn abbreviation_at(&self, epoch_seconds: i64) -> String {
        self.type_at_seconds(epoch_seconds)
            .map(|t| t.abbrev.clone())
            .unwrap_or_else(|| fixed_abbrev(&self.id, self.offset_at_seconds(epoch_seconds)))
    }

    pub fn abbreviations(&self) -> Vec<(String, i32)> {
        let mut out = Vec::new();
        for t in &self.types {
            if !t.abbrev.is_empty() && !out.iter().any(|(name, _)| name == &t.abbrev) {
                out.push((t.abbrev.clone(), t.offset));
            }
        }
        out
    }

    pub fn use_daylight(&self) -> bool {
        if self.fixed_offset.is_some() || self.transitions.is_empty() {
            return false;
        }
        if self
            .type_at_seconds(CURRENT_DST_REFERENCE)
            .is_some_and(|t| t.is_dst)
        {
            return true;
        }
        self.transitions
            .iter()
            .zip(&self.transition_types)
            .any(|(&time, &ty)| {
                time >= CURRENT_DST_REFERENCE
                    && self.types.get(ty as usize).is_some_and(|t| t.is_dst)
            })
    }

    pub fn dst_savings(&self) -> i32 {
        if !self.use_daylight() {
            return 0;
        }
        let raw = self.raw_offset();
        let mut savings = 0;
        for (&time, &ty) in self.transitions.iter().zip(&self.transition_types) {
            if time >= CURRENT_DST_REFERENCE {
                if let Some(t) = self.types.get(ty as usize) {
                    if t.is_dst {
                        savings = savings.max(t.offset - raw);
                    }
                }
            }
        }
        if savings == 0 {
            if let Some(t) = self.type_at_seconds(CURRENT_DST_REFERENCE) {
                if t.is_dst {
                    savings = (t.offset - raw).max(0);
                }
            }
        }
        savings
    }

    pub fn transitions_count(&self) -> usize {
        self.transitions.len()
    }

    pub fn display_name(&self, daylight: bool, style: i32) -> String {
        self.display_name_for_locale(daylight, style, "en_US")
    }

    pub fn display_name_for_locale(&self, daylight: bool, style: i32, locale: &str) -> String {
        if let Some(name) = timezone_names::lookup(locale, &self.id, daylight, style) {
            return name.to_owned();
        }
        let long = style == 1;
        if self.fixed_offset.is_some() {
            if self.id == "UTC" {
                return if long {
                    "Coordinated Universal Time".into()
                } else {
                    "UTC".into()
                };
            }
            if self.id == "GMT" {
                return if long {
                    "Greenwich Mean Time".into()
                } else {
                    "GMT".into()
                };
            }
            return self.id.clone();
        }
        if long {
            if let Some(name) = long_zone_name(&self.id, daylight) {
                return name.to_owned();
            }
        }
        let target_dst = daylight && self.types.iter().any(|t| t.is_dst);
        let dst_offset = self.raw_offset() + self.dst_savings();
        if let Some(t) = self
            .types
            .iter()
            .find(|t| t.is_dst == target_dst && (target_dst && t.offset == dst_offset || !target_dst && t.offset == self.raw_offset()))
            .or_else(|| self.types.iter().find(|t| t.is_dst == target_dst))
        {
            if !t.abbrev.is_empty() && !t.abbrev.starts_with('+') && !t.abbrev.starts_with('-') {
                return t.abbrev.clone();
            }
        }
        let offset = if target_dst {
            self.raw_offset() + self.dst_savings()
        } else {
            self.raw_offset()
        };
        format_gmt_offset(offset)
    }

    pub fn to_zone_info_string(&self) -> String {
        let offset = self.raw_offset() * 1000;
        let dst = self.dst_savings() * 1000;
        let use_daylight = self.use_daylight();
        format!(
            "sun.util.calendar.ZoneInfo[id=\"{}\",offset={offset},dstSavings={dst},useDaylight={use_daylight},transitions={},lastRule=null]",
            self.id,
            self.transitions_count()
        )
    }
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

pub fn format_date_java(millis: i64, tz: &TimeZoneData) -> String {
    const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let offset = tz.offset_at_millis(millis);
    let local = millis + i64::from(offset) * 1000;
    let days = local.div_euclid(86_400_000);
    let rem = local.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    let weekday = (days + 4).rem_euclid(7) as usize;
    let seconds = millis.div_euclid(1000);
    let daylight = tz.type_at_seconds(seconds).is_some_and(|t| t.is_dst);
    let zone = tz.display_name_for_locale(daylight, 0, "en_US");
    let zone = if zone.is_empty() {
        tz.abbreviation_at(seconds)
    } else {
        zone
    };
    format!(
        "{} {} {:02} {:02}:{:02}:{:02} {} {year}",
        WEEKDAYS[weekday % 7],
        MONTHS[(month - 1).rem_euclid(12) as usize],
        day,
        rem / 3_600_000,
        (rem % 3_600_000) / 60_000,
        (rem % 60_000) / 1000,
        zone
    )
}

fn fixed_abbrev(id: &str, offset: i32) -> String {
    if id == "UTC" || id == "GMT" {
        id.to_owned()
    } else if id.starts_with("GMT") || id.starts_with("UTC") {
        id.to_owned()
    } else if offset == 0 {
        "UTC".into()
    } else {
        format_gmt_offset(offset)
    }
}

fn format_gmt_offset(offset_seconds: i32) -> String {
    let sign = if offset_seconds < 0 { '-' } else { '+' };
    let abs = offset_seconds.unsigned_abs();
    let hours = abs / 3600;
    let minutes = (abs % 3600) / 60;
    let seconds = abs % 60;
    if seconds != 0 {
        format!("GMT{sign}{hours:02}:{minutes:02}:{seconds:02}")
    } else {
        format!("GMT{sign}{hours:02}:{minutes:02}")
    }
}

fn long_zone_name(id: &str, daylight: bool) -> Option<&'static str> {
    let pair = match id {
        "Asia/Shanghai" | "Asia/Chongqing" | "Asia/Harbin" | "Asia/Beijing" => {
            ("China Standard Time", "China Daylight Time")
        }
        "Asia/Hong_Kong" => ("Hong Kong Standard Time", "Hong Kong Summer Time"),
        "Asia/Taipei" => ("Taiwan Standard Time", "Taiwan Daylight Time"),
        "Asia/Tokyo" => ("Japan Standard Time", "Japan Daylight Time"),
        "Asia/Seoul" => ("Korean Standard Time", "Korean Daylight Time"),
        "Asia/Singapore" => ("Singapore Standard Time", "Singapore Daylight Time"),
        "Asia/Kolkata" | "Asia/Calcutta" => ("India Standard Time", "Kolkata Daylight Time"),
        "America/New_York" => ("Eastern Standard Time", "Eastern Daylight Time"),
        "America/Chicago" => ("Central Standard Time", "Central Daylight Time"),
        "America/Denver" => ("Mountain Standard Time", "Mountain Daylight Time"),
        "America/Los_Angeles" => ("Pacific Standard Time", "Pacific Daylight Time"),
        "Europe/London" => ("Greenwich Mean Time", "British Summer Time"),
        "Europe/Paris" | "Europe/Berlin" | "Europe/Rome" | "Europe/Madrid"
        | "Europe/Amsterdam" | "Europe/Brussels" | "Europe/Vienna" | "Europe/Prague"
        | "Europe/Stockholm" | "Europe/Oslo" | "Europe/Copenhagen" | "Europe/Warsaw"
        | "Europe/Budapest" => (
            "Central European Standard Time",
            "Central European Summer Time",
        ),
        "Europe/Athens" | "Europe/Helsinki" | "Europe/Kiev" | "Europe/Bucharest" => (
            "Eastern European Standard Time",
            "Eastern European Summer Time",
        ),
        "Europe/Moscow" => ("Moscow Standard Time", "Moscow Summer Time"),
        "Australia/Sydney" | "Australia/Melbourne" => (
            "Australian Eastern Standard Time",
            "Australian Eastern Daylight Time",
        ),
        "Pacific/Auckland" => ("New Zealand Standard Time", "New Zealand Daylight Time"),
        "America/Sao_Paulo" => ("Brasilia Standard Time", "Brasilia Summer Time"),
        _ => return None,
    };
    Some(if daylight { pair.1 } else { pair.0 })
}

pub fn default_locale() -> String {
    if let Some(guard) = DEFAULT_LOCALE.get() {
        if let Ok(guard) = guard.lock() {
            if let Some(locale) = guard.as_ref() {
                return locale.clone();
            }
        }
    }
    #[cfg(target_vendor = "apple")]
    if let Some(locale) = apple_default_locale() {
        return timezone_names::normalize_locale(&locale);
    }
    #[cfg(target_os = "windows")]
    if let Some(locale) = windows_default_locale() {
        return timezone_names::normalize_locale(&locale);
    }
    for key in ["LC_ALL", "LC_TIME", "LANG", "LANGUAGE"] {
        if let Ok(value) = std::env::var(key) {
            let value = value.split(':').next().unwrap_or(&value).trim();
            if !value.is_empty() && value != "C" && value != "POSIX" {
                let locale = timezone_names::normalize_locale(value);
                if !locale.is_empty() {
                    return locale;
                }
            }
        }
    }
    "en_US".into()
}

#[cfg(target_vendor = "apple")]
fn apple_default_locale() -> Option<String> {
    use objc2_foundation::NSLocale;
    Some(NSLocale::currentLocale().localeIdentifier().to_string())
}

#[cfg(target_os = "windows")]
fn windows_default_locale() -> Option<String> {
    use windows_registry::CURRENT_USER;
    CURRENT_USER
        .open(r"Control Panel\International")
        .ok()?
        .get_string("LocaleName")
        .ok()
        .filter(|value| !value.is_empty())
}

pub fn local() -> TimeZoneData {
    if let Ok(raw) = std::env::var("TZ") {
        let tz = raw.trim();
        if !tz.is_empty() {
            if let Some(data) = from_tz_env(tz) {
                return data;
            }
        }
    }
    #[cfg(target_os = "windows")]
    if let Some(data) = from_windows_registry() {
        return data;
    }
    #[cfg(target_vendor = "apple")]
    if let Some(data) = from_apple_local() {
        return data;
    }
    if let Some(data) = from_localtime() {
        return data;
    }
    TimeZoneData::utc()
}

fn from_tz_env(raw: &str) -> Option<TimeZoneData> {
    let value = raw.strip_prefix(':').unwrap_or(raw);
    if value.is_empty() {
        return None;
    }
    if value.starts_with('/') {
        let bytes = read_bounded(Path::new(value))?;
        let parsed = parse_tzif(&bytes)?;
        let path_id = value.split("zoneinfo/").nth(1).map(str::to_owned);
        let link_id = std::fs::read_link(Path::new(value)).ok().and_then(|target| {
            let text = target.to_string_lossy();
            text.split("zoneinfo/").nth(1).map(str::to_owned)
        });
        let fallback = format_gmt_offset(parsed.clone().into_data("UTC".into()).raw_offset());
        let id = path_id
            .or(link_id)
            .or_else(|| {
                parsed
                    .footer_id
                    .clone()
                    .filter(|id| id.contains('/') && !id.contains(','))
            })
            .unwrap_or(fallback);
        return Some(parsed.into_data(id));
    }
    if let Some(data) = fixed_from_id(value) {
        return Some(data);
    }
    if let Some(data) = posix_tz(value) {
        return Some(data);
    }
    resolve_id(value)
}

fn from_localtime() -> Option<TimeZoneData> {
    let etc_timezone = read_bounded(Path::new("/etc/timezone"))
        .map(|bytes| String::from_utf8_lossy(&bytes).trim().to_owned())
        .filter(|id| {
            !id.is_empty()
                && id.len() <= 256
                && id.contains('/')
                && !id.contains(char::is_whitespace)
        });
    for path in [
        Path::new("/etc/localtime"),
        Path::new("/var/db/timezone/localtime"),
    ] {
        if let Some(data) = from_localtime_path(path, etc_timezone.as_deref()) {
            return Some(data);
        }
    }
    if let Some(id) = etc_timezone {
        if let Some(data) = from_zoneinfo_id(&id) {
            return Some(data);
        }
    }
    None
}

fn from_localtime_path(path: &Path, etc_timezone: Option<&str>) -> Option<TimeZoneData> {
    let bytes = read_bounded(path)?;
    let parsed = parse_tzif(&bytes)?;
    let link_id = std::fs::read_link(path).ok().and_then(|target| {
        let text = target.to_string_lossy();
        text.split("zoneinfo/").nth(1).map(str::to_owned)
    });
    let fallback = format_gmt_offset(parsed.clone().into_data("UTC".into()).raw_offset());
    let id = link_id
        .or_else(|| {
            parsed
                .footer_id
                .clone()
                .filter(|id| id.contains('/') && !id.contains(','))
        })
        .or_else(|| etc_timezone.map(str::to_owned))
        .unwrap_or(fallback);
    Some(parsed.into_data(id))
}

fn from_zoneinfo_id(id: &str) -> Option<TimeZoneData> {
    // Zone names are guest input. Only allow relative IANA name components,
    // including on Windows where a drive or backslash can escape the tz root.
    if id.len() > 256 || id.split('/').any(|part| {
        part.is_empty() || part == "." || part == ".." ||
            !part.bytes().all(|b| b.is_ascii_alphanumeric() || b"_+-.".contains(&b))
    }) {
        return None;
    }
    for root in [
        "/usr/share/zoneinfo",
        "/usr/lib/zoneinfo",
        "/usr/share/lib/zoneinfo",
        "/etc/zoneinfo",
        "/var/db/timezone/zoneinfo",
        "/system/usr/share/zoneinfo",
    ] {
        let path = Path::new(root).join(id);
        if let Some(bytes) = read_bounded(&path) {
            if let Some(parsed) = parse_tzif(&bytes) {
                return Some(parsed.into_data(id.to_owned()));
            }
        }
    }
    None
}

fn resolve_id(id: &str) -> Option<TimeZoneData> {
    if let Some(data) = fixed_from_id(id) {
        return Some(data);
    }
    if let Some(data) = from_zoneinfo_id(id) {
        return Some(data);
    }
    #[cfg(target_os = "windows")]
    if let Some(data) = from_windows_zone_id(id) {
        return Some(data);
    }
    #[cfg(target_vendor = "apple")]
    if let Some(data) = from_apple_id(id) {
        return Some(data);
    }
    None
}

pub fn for_id(id: &str) -> TimeZoneData {
    let id = id.strip_prefix(':').unwrap_or(id);
    resolve_id(id).unwrap_or_else(|| TimeZoneData::fixed("GMT", 0))
}

#[cfg(target_vendor = "apple")]
fn from_apple_local() -> Option<TimeZoneData> {
    use objc2_foundation::NSTimeZone;
    let zone = NSTimeZone::localTimeZone();
    let id = zone.name().to_string();
    if let Some(data) = fixed_from_id(&id) {
        return Some(data);
    }
    if let Some(rest) = id.strip_prefix("UTC+").or_else(|| id.strip_prefix("UTC-")) {
        let sign = if id.starts_with("UTC-") { '-' } else { '+' };
        if let Some(data) = fixed_from_id(&format!("GMT{sign}{rest}")) {
            return Some(data);
        }
    }
    if let Some(data) = from_zoneinfo_id(&id) {
        return Some(data);
    }
    if timezone_names::lookup("en_US", &id, false, 0).is_some() {
        return Some(apple_zone_data(&zone, &id));
    }
    None
}

#[cfg(target_vendor = "apple")]
fn from_apple_id(id: &str) -> Option<TimeZoneData> {
    use objc2_foundation::{NSString, NSTimeZone};
    if timezone_names::lookup("en_US", id, false, 0).is_none() {
        return None;
    }
    let name = NSString::from_str(id);
    let zone = NSTimeZone::timeZoneWithName(&name)?;
    Some(apple_zone_data(&zone, id))
}

#[cfg(target_vendor = "apple")]
fn apple_zone_data(zone: &objc2_foundation::NSTimeZone, id: &str) -> TimeZoneData {
    use objc2_foundation::NSDate;
    let date_at = |seconds: i64| NSDate::dateWithTimeIntervalSince1970(seconds as f64);
    let initial = date_at(0);
    let initial_offset = zone.secondsFromGMTForDate(&initial) as i32;
    let initial_dst = zone.isDaylightSavingTimeForDate(&initial);
    let initial_abbrev = zone
        .abbreviationForDate(&initial)
        .map(|value| value.to_string())
        .unwrap_or_default();
    let mut types = Vec::new();
    let initial_type = push_zone_type(&mut types, initial_offset, initial_dst, initial_abbrev);
    let mut transitions = Vec::new();
    let mut transition_types = Vec::new();
    let mut cursor = initial.clone();
    let mut last_time = i64::MIN;
    for _ in 0..512 {
        let Some(next) = zone.nextDaylightSavingTimeTransitionAfterDate(&cursor) else {
            break;
        };
        let time = next.timeIntervalSince1970() as i64;
        if time <= last_time || time > 4_102_444_800 {
            break;
        }
        let after = date_at(time + 1);
        let offset = zone.secondsFromGMTForDate(&after) as i32;
        let is_dst = zone.isDaylightSavingTimeForDate(&after);
        let abbrev = zone
            .abbreviationForDate(&after)
            .map(|value| value.to_string())
            .unwrap_or_default();
        let type_index = push_zone_type(&mut types, offset, is_dst, abbrev);
        transitions.push(time);
        transition_types.push(type_index);
        cursor = after;
        last_time = time;
    }
    if !transitions.is_empty() {
        if !types.iter().any(|t| !t.is_dst) {
            let standard_offset =
                initial_offset - zone.daylightSavingTimeOffsetForDate(&initial) as i32;
            let standard_abbrev = zone
                .abbreviationForDate(&initial)
                .map(|value| value.to_string())
                .unwrap_or_default();
            types.push(ZoneType {
                offset: standard_offset,
                is_dst: false,
                abbrev: standard_abbrev,
            });
        }
        if initial_type != 0 {
            types.swap(0, initial_type as usize);
            for ty in &mut transition_types {
                if *ty == 0 {
                    *ty = initial_type;
                } else if *ty == initial_type {
                    *ty = 0;
                }
            }
        }
    }
    TimeZoneData {
        id: id.to_owned(),
        transitions,
        transition_types,
        types,
        fixed_offset: None,
    }
}

#[allow(dead_code)]
fn push_zone_type(
    types: &mut Vec<ZoneType>,
    offset: i32,
    is_dst: bool,
    abbrev: String,
) -> u8 {
    if let Some(index) = types
        .iter()
        .position(|t| t.offset == offset && t.is_dst == is_dst)
    {
        return index as u8;
    }
    let index = types.len() as u8;
    types.push(ZoneType {
        offset,
        is_dst,
        abbrev,
    });
    index
}

#[cfg(target_os = "windows")]
fn from_windows_registry() -> Option<TimeZoneData> {
    use windows_registry::LOCAL_MACHINE;
    let info = LOCAL_MACHINE
        .open(r"SYSTEM\CurrentControlSet\Control\TimeZoneInformation")
        .ok()?;
    let key_name = info
        .get_string("TimeZoneKeyName")
        .ok()
        .filter(|value| !value.is_empty())
        .or_else(|| windows_key_name_from_standard(&info))?;
    let locale = default_locale();
    let territory = locale.split('_').nth(1).unwrap_or("001");
    let iana = crate::timezone_windows::windows_to_iana(&key_name, territory)
        .unwrap_or(key_name.as_str());
    if let Some(data) = from_zoneinfo_id(iana) {
        return Some(data);
    }
    let zone_key = LOCAL_MACHINE
        .open(format!(
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Time Zones\{key_name}"
        ))
        .ok()?;
    let tzi = parse_windows_tzi(&zone_key.get_bytes("TZI").ok()?)?;
    let std_name = zone_key.get_string("Std").unwrap_or_default();
    let dlt_name = zone_key.get_string("Dlt").unwrap_or_default();
    let dynamic = zone_key.open("Dynamic DST").ok();
    let dynamic = windows_dynamic_entries(dynamic.as_ref());
    Some(windows_zone_data(
        iana, tzi, &dynamic, &std_name, &dlt_name,
    ))
}

#[cfg(target_os = "windows")]
fn windows_key_name_from_standard(info: &windows_registry::Key) -> Option<String> {
    use windows_registry::LOCAL_MACHINE;
    let standard = info.get_string("StandardName").ok()?;
    let zones = LOCAL_MACHINE
        .open(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Time Zones")
        .ok()?;
    for name in zones.keys().ok()? {
        if let Ok(key) = zones.open(&name) {
            if key.get_string("Std").ok().as_deref() == Some(standard.as_str()) {
                return Some(name);
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn from_windows_zone_id(id: &str) -> Option<TimeZoneData> {
    use windows_registry::LOCAL_MACHINE;
    let windows_id = crate::timezone_windows::iana_to_windows(id)?;
    let zone_key = LOCAL_MACHINE
        .open(format!(
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Time Zones\{windows_id}"
        ))
        .ok()?;
    let tzi = parse_windows_tzi(&zone_key.get_bytes("TZI").ok()?)?;
    let std_name = zone_key.get_string("Std").unwrap_or_default();
    let dlt_name = zone_key.get_string("Dlt").unwrap_or_default();
    let dynamic = zone_key.open("Dynamic DST").ok();
    let dynamic = windows_dynamic_entries(dynamic.as_ref());
    Some(windows_zone_data(
        id, tzi, &dynamic, &std_name, &dlt_name,
    ))
}

#[cfg(target_os = "windows")]
fn windows_dynamic_entries(
    dynamic: Option<&windows_registry::Key>,
) -> Vec<(u16, WindowsTzi)> {
    let Some(dynamic) = dynamic else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for year in 1969..=2100u16 {
        if let Ok(bytes) = dynamic.get_bytes(year.to_string()) {
            if let Some(tzi) = parse_windows_tzi(&bytes) {
                out.push((year, tzi));
            }
        }
    }
    out
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
struct WindowsSystemTime {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
struct WindowsTzi {
    bias: i32,
    standard_bias: i32,
    daylight_bias: i32,
    standard_date: WindowsSystemTime,
    daylight_date: WindowsSystemTime,
}

#[allow(dead_code)]
impl WindowsTzi {
    fn standard_offset(self) -> i32 {
        -(self.bias + self.standard_bias) * 60
    }

    fn daylight_offset(self) -> i32 {
        -(self.bias + self.daylight_bias) * 60
    }

    fn has_dst(self) -> bool {
        self.standard_date.month != 0
            && self.daylight_date.month != 0
            && self.daylight_offset() != self.standard_offset()
    }

    fn transition_utc(
        self,
        year: u16,
        date: WindowsSystemTime,
        from_offset: i32,
    ) -> Option<i64> {
        if date.month == 0 || date.month > 12 || date.day == 0 || date.day > 5 {
            return None;
        }
        if date.year != 0 && date.year != year {
            return None;
        }
        let year = i64::from(year);
        let month = i64::from(date.month);
        let days = days_in_month(year, month);
        if days <= 0 {
            return None;
        }
        let first_weekday = weekday_from_days(days_from_civil(year, month, 1));
        let mut day = 1
            + (i64::from(date.day_of_week) + 7 - first_weekday) % 7
            + (i64::from(date.day) - 1) * 7;
        if day > days {
            if date.day >= 5 {
                day -= 7;
            } else {
                return None;
            }
        }
        if day < 1 || day > days {
            return None;
        }
        let naive = days_from_civil(year, month, day) * 86_400
            + i64::from(date.hour) * 3600
            + i64::from(date.minute) * 60
            + i64::from(date.second);
        Some(naive - i64::from(from_offset))
    }
}

#[allow(dead_code)]
fn parse_windows_tzi(bytes: &[u8]) -> Option<WindowsTzi> {
    if bytes.len() < 44 {
        return None;
    }
    let i32_at = |offset: usize| -> Option<i32> {
        Some(i32::from_le_bytes(
            bytes.get(offset..offset + 4)?.try_into().ok()?,
        ))
    };
    let u16_at = |offset: usize| -> Option<u16> {
        Some(u16::from_le_bytes(
            bytes.get(offset..offset + 2)?.try_into().ok()?,
        ))
    };
    let system_time = |offset: usize| -> Option<WindowsSystemTime> {
        Some(WindowsSystemTime {
            year: u16_at(offset)?,
            month: u16_at(offset + 2)?,
            day_of_week: u16_at(offset + 4)?,
            day: u16_at(offset + 6)?,
            hour: u16_at(offset + 8)?,
            minute: u16_at(offset + 10)?,
            second: u16_at(offset + 12)?,
        })
    };
    Some(WindowsTzi {
        bias: i32_at(0)?,
        standard_bias: i32_at(4)?,
        daylight_bias: i32_at(8)?,
        standard_date: system_time(12)?,
        daylight_date: system_time(28)?,
    })
}

#[allow(dead_code)]
fn windows_zone_data(
    id: &str,
    base: WindowsTzi,
    dynamic: &[(u16, WindowsTzi)],
    std_name: &str,
    dlt_name: &str,
) -> TimeZoneData {
    let effective = if base.has_dst() {
        base
    } else {
        dynamic
            .iter()
            .map(|(_, tzi)| *tzi)
            .find(|tzi| tzi.has_dst())
            .unwrap_or(base)
    };
    let standard_offset = effective.standard_offset();
    let daylight_offset = effective.daylight_offset();
    let has_dst = base.has_dst() || dynamic.iter().any(|(_, tzi)| tzi.has_dst());
    let (std_abbrev, dst_abbrev) =
        windows_abbrevs(id, std_name, dlt_name, standard_offset, daylight_offset);
    let mut types = vec![ZoneType {
        offset: standard_offset,
        is_dst: false,
        abbrev: std_abbrev,
    }];
    if has_dst {
        types.push(ZoneType {
            offset: daylight_offset,
            is_dst: true,
            abbrev: dst_abbrev,
        });
    }
    let mut pairs: Vec<(i64, u8)> = Vec::new();
    for year in 1969..=2100u16 {
        let tzi = dynamic
            .iter()
            .find(|(entry_year, _)| *entry_year == year)
            .map(|(_, tzi)| *tzi)
            .unwrap_or(base);
        if !tzi.has_dst() {
            continue;
        }
        if let Some(start) = tzi.transition_utc(year, tzi.daylight_date, standard_offset) {
            pairs.push((start, 1));
        }
        if let Some(end) = tzi.transition_utc(year, tzi.standard_date, daylight_offset) {
            pairs.push((end, 0));
        }
    }
    pairs.sort_by_key(|&(time, _)| time);
    pairs.dedup_by_key(|&mut (time, _)| time);
    let transitions: Vec<i64> = pairs.iter().map(|&(time, _)| time).collect();
    let transition_types: Vec<u8> = pairs.iter().map(|&(_, ty)| ty).collect();
    TimeZoneData {
        id: id.to_owned(),
        transitions,
        transition_types,
        types,
        fixed_offset: None,
    }
}

#[allow(dead_code)]
fn windows_abbrevs(
    id: &str,
    std_name: &str,
    dlt_name: &str,
    standard_offset: i32,
    daylight_offset: i32,
) -> (String, String) {
    let std_short = timezone_names::lookup("en_US", id, false, 0)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            if std_name.is_empty() {
                format_gmt_offset(standard_offset)
            } else {
                std_name.to_owned()
            }
        });
    let dst_short = timezone_names::lookup("en_US", id, true, 0)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            if dlt_name.is_empty() {
                format_gmt_offset(daylight_offset)
            } else {
                dlt_name.to_owned()
            }
        });
    (std_short, dst_short)
}

#[allow(dead_code)]
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = year - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[allow(dead_code)]
fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

#[allow(dead_code)]
fn weekday_from_days(days: i64) -> i64 {
    (days + 4).rem_euclid(7)
}

fn fixed_from_id(id: &str) -> Option<TimeZoneData> {
    match id {
        "UTC" => return Some(TimeZoneData::fixed("UTC", 0)),
        "GMT" => return Some(TimeZoneData::fixed("GMT", 0)),
        "Etc/UTC" | "Etc/GMT" => return Some(TimeZoneData::fixed(id, 0)),
        _ => {}
    }
    let rest = id.strip_prefix("GMT")?;
    if rest.is_empty() {
        return None;
    }
    let (sign, digits) = if let Some(rest) = rest.strip_prefix('+') {
        (1, rest)
    } else if let Some(rest) = rest.strip_prefix('-') {
        (-1, rest)
    } else {
        return None;
    };
    let (hours, minutes, seconds) = parse_offset_parts(digits)?;
    let total = sign * (hours * 3600 + minutes * 60 + seconds);
    if total.abs() > 18 * 3600 {
        return None;
    }
    let canonical = if minutes == 0 && seconds == 0 {
        format!("GMT{}{:02}:00", if total < 0 { '-' } else { '+' }, total.abs() / 3600)
    } else if seconds == 0 {
        format!(
            "GMT{}{:02}:{:02}",
            if total < 0 { '-' } else { '+' },
            total.abs() / 3600,
            (total.abs() % 3600) / 60
        )
    } else {
        format!(
            "GMT{}{:02}:{:02}:{:02}",
            if total < 0 { '-' } else { '+' },
            total.abs() / 3600,
            (total.abs() % 3600) / 60,
            total.abs() % 60
        )
    };
    Some(TimeZoneData::fixed(&canonical, total))
}

fn parse_offset_parts(digits: &str) -> Option<(i32, i32, i32)> {
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit() || b == b':') {
        return None;
    }
    let (hours, minutes, seconds) = if digits.contains(':') {
        let mut parts = digits.split(':');
        let hours = parts.next()?.parse::<i32>().ok()?;
        let minutes = parts.next().map_or(Some(0), |p| p.parse::<i32>().ok())?;
        let seconds = parts.next().map_or(Some(0), |p| p.parse::<i32>().ok())?;
        if parts.next().is_some() {
            return None;
        }
        (hours, minutes, seconds)
    } else {
        match digits.len() {
            1 | 2 => (digits.parse::<i32>().ok()?, 0, 0),
            3 | 4 => (
                digits[..digits.len() - 2].parse::<i32>().ok()?,
                digits[digits.len() - 2..].parse::<i32>().ok()?,
                0,
            ),
            5 | 6 => (
                digits[..digits.len() - 4].parse::<i32>().ok()?,
                digits[digits.len() - 4..digits.len() - 2].parse::<i32>().ok()?,
                digits[digits.len() - 2..].parse::<i32>().ok()?,
            ),
            _ => return None,
        }
    };
    if hours > 23 || minutes > 59 || seconds > 59 {
        return None;
    }
    Some((hours, minutes, seconds))
}

fn posix_tz(value: &str) -> Option<TimeZoneData> {
    let bytes = value.as_bytes();
    let mut index = 0;
    while index < bytes.len() && bytes[index].is_ascii_alphabetic() {
        index += 1;
    }
    if index == 0 || index >= bytes.len() {
        return None;
    }
    let rest = &value[index..];
    let (sign, digits) = if let Some(rest) = rest.strip_prefix('-') {
        (-1, rest)
    } else if let Some(rest) = rest.strip_prefix('+') {
        (1, rest)
    } else {
        (1, rest)
    };
    let end = digits
        .find(|c: char| !c.is_ascii_digit() && c != ':')
        .unwrap_or(digits.len());
    let (hours, minutes, seconds) = parse_offset_parts(&digits[..end])?;
    let posix_offset = sign * (hours * 3600 + minutes * 60 + seconds);
    let total = -posix_offset;
    if total.abs() > 18 * 3600 {
        return None;
    }
    let canonical = format_gmt_offset(total);
    Some(TimeZoneData::fixed(&canonical, total))
}

fn read_bounded(path: &Path) -> Option<Vec<u8>> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_TZIF as u64 {
        return None;
    }
    std::fs::read(path).ok()
}

#[derive(Clone)]
struct ParsedTzif {
    transitions: Vec<i64>,
    transition_types: Vec<u8>,
    types: Vec<ZoneType>,
    footer_id: Option<String>,
}

impl ParsedTzif {
    fn into_data(self, id: String) -> TimeZoneData {
        TimeZoneData {
            id,
            transitions: self.transitions,
            transition_types: self.transition_types,
            types: self.types,
            fixed_offset: None,
        }
    }
}

fn be_u32(bytes: &[u8], at: usize) -> Option<u32> {
    let slice = bytes.get(at..at + 4)?;
    Some(u32::from_be_bytes(slice.try_into().ok()?))
}

fn be_i32(bytes: &[u8], at: usize) -> Option<i32> {
    let slice = bytes.get(at..at + 4)?;
    Some(i32::from_be_bytes(slice.try_into().ok()?))
}

fn be_i64(bytes: &[u8], at: usize) -> Option<i64> {
    let slice = bytes.get(at..at + 8)?;
    Some(i64::from_be_bytes(slice.try_into().ok()?))
}

fn parse_tzif(bytes: &[u8]) -> Option<ParsedTzif> {
    if bytes.len() < 44 || &bytes[..4] != b"TZif" {
        return None;
    }
    let version = bytes[4];
    let counts = |at: usize| -> Option<[usize; 6]> {
        let mut out = [0usize; 6];
        for (i, slot) in out.iter_mut().enumerate() {
            *slot = be_u32(bytes, at + 20 + i * 4)? as usize;
        }
        Some(out)
    };
    let first = counts(0)?;
    let [ttisgmt, ttisstd, leap, timecnt, typecnt, charcnt] = first;
    if timecnt > MAX_TRANSITIONS
        || typecnt == 0
        || typecnt > MAX_TYPES
        || charcnt > MAX_CHARS
        || leap > MAX_TRANSITIONS
        || ttisstd > MAX_TYPES
        || ttisgmt > MAX_TYPES
    {
        return None;
    }
    let v1_data = 44usize;
    let v1_size = timecnt
        .checked_mul(5)?
        .checked_add(typecnt.checked_mul(6)?)?
        .checked_add(charcnt)?
        .checked_add(leap.checked_mul(8)?)?
        .checked_add(ttisstd)?
        .checked_add(ttisgmt)?;
    let (data_start, time_size, counts) = if version >= b'2' {
        let second_header = v1_data.checked_add(v1_size)?;
        if bytes.len() < second_header + 44 || &bytes[second_header..second_header + 4] != b"TZif" {
            return None;
        }
        let second = counts(second_header)?;
        let [ttisgmt, ttisstd, leap, timecnt, typecnt, charcnt] = second;
        if timecnt > MAX_TRANSITIONS
            || typecnt == 0
            || typecnt > MAX_TYPES
            || charcnt > MAX_CHARS
            || leap > MAX_TRANSITIONS
            || ttisstd > MAX_TYPES
            || ttisgmt > MAX_TYPES
        {
            return None;
        }
        (second_header + 44, 8usize, second)
    } else {
        (v1_data, 4usize, first)
    };
    let [ttisgmt, ttisstd, leap, timecnt, typecnt, charcnt] = counts;
    let mut at = data_start;
    let transitions_bytes = timecnt.checked_mul(time_size)?;
    let transitions_end = at.checked_add(transitions_bytes)?;
    if bytes.len() < transitions_end {
        return None;
    }
    let mut transitions = Vec::with_capacity(timecnt);
    for i in 0..timecnt {
        let value = if time_size == 8 {
            be_i64(bytes, at + i * 8)?
        } else {
            i64::from(be_i32(bytes, at + i * 4)?)
        };
        transitions.push(value);
    }
    at = transitions_end;
    let transition_types = bytes.get(at..at + timecnt)?.to_vec();
    at += timecnt;
    let types_end = at.checked_add(typecnt * 6)?;
    if bytes.len() < types_end {
        return None;
    }
    let mut raw_types = Vec::with_capacity(typecnt);
    for i in 0..typecnt {
        let base = at + i * 6;
        let offset = be_i32(bytes, base)?;
        let is_dst = *bytes.get(base + 4)? != 0;
        let desig = *bytes.get(base + 5)? as usize;
        raw_types.push((offset, is_dst, desig));
    }
    at = types_end;
    let chars = bytes.get(at..at + charcnt)?;
    at += charcnt;
    let mut types = Vec::with_capacity(typecnt);
    for (offset, is_dst, desig) in raw_types {
        if desig >= chars.len() {
            return None;
        }
        let end = chars[desig..]
            .iter()
            .position(|&b| b == 0)
            .map_or(chars.len(), |p| desig + p);
        let abbrev = String::from_utf8_lossy(&chars[desig..end]).into_owned();
        types.push(ZoneType {
            offset,
            is_dst,
            abbrev,
        });
    }
    let skip = leap.checked_mul(8)?.checked_add(ttisstd)?.checked_add(ttisgmt)?;
    at = at.checked_add(skip)?;
    let footer_id = if version >= b'2' && at < bytes.len() {
        let rest = &bytes[at..];
        let text = String::from_utf8_lossy(rest);
        text.trim_matches('\n')
            .lines()
            .next()
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
    } else {
        None
    };
    if transition_types.iter().any(|&t| t as usize >= typecnt) {
        return None;
    }
    Some(ParsedTzif {
        transitions,
        transition_types,
        types,
        footer_id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tzif_v1(transitions: &[(i32, u8)], types: &[(i32, bool, &str)]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"TZif\0");
        out.extend_from_slice(&[0u8; 15]);
        let chars: Vec<u8> = types
            .iter()
            .flat_map(|(_, _, name)| name.bytes().chain(std::iter::once(0)))
            .collect();
        for value in [0u32, 0, 0, transitions.len() as u32, types.len() as u32, chars.len() as u32] {
            out.extend_from_slice(&value.to_be_bytes());
        }
        for (time, _) in transitions {
            out.extend_from_slice(&time.to_be_bytes());
        }
        for (_, index) in transitions {
            out.push(*index);
        }
        let mut desig = 0u8;
        for (offset, dst, name) in types {
            out.extend_from_slice(&offset.to_be_bytes());
            out.push(u8::from(*dst));
            out.push(desig);
            desig += name.len() as u8 + 1;
        }
        out.extend_from_slice(&chars);
        out
    }

    #[test]
    fn parses_transitions_and_offsets() {
        let bytes = tzif_v1(
            &[(CURRENT_DST_REFERENCE as i32, 1), ((CURRENT_DST_REFERENCE + 3600) as i32, 0)],
            &[(3600, false, "CST"), (7200, true, "CDT")],
        );
        let parsed = parse_tzif(&bytes).unwrap();
        let data = parsed.into_data("Test/Zone".into());
        assert_eq!(data.offset_at_seconds(CURRENT_DST_REFERENCE - 1), 3600);
        assert_eq!(data.offset_at_seconds(CURRENT_DST_REFERENCE), 7200);
        assert_eq!(data.offset_at_seconds(CURRENT_DST_REFERENCE + 3600), 3600);
        assert_eq!(data.raw_offset(), 3600);
        assert_eq!(data.dst_savings(), 3600);
        assert_eq!(data.abbreviation_at(CURRENT_DST_REFERENCE), "CDT");
        assert_eq!(data.abbreviation_at(CURRENT_DST_REFERENCE + 3600), "CST");
    }

    #[test]
    fn fixed_ids_and_gmt_offsets() {
        assert_eq!(for_id("UTC").raw_offset(), 0);
        assert_eq!(for_id("GMT+08:00").raw_offset(), 8 * 3600);
        assert_eq!(for_id("GMT+8").id(), "GMT+08:00");
        assert_eq!(for_id("GMT-05:30").raw_offset(), -(5 * 3600 + 30 * 60));
        assert_eq!(for_id("Invalid/Zone").id(), "GMT");
        assert_eq!(for_id("Invalid/Zone").raw_offset(), 0);
    }

    #[test]
    fn tz_env_forms_resolve_offsets_and_ids() {
        let cst = from_tz_env("CST-8").unwrap();
        assert_eq!(cst.id(), "GMT+08:00");
        assert_eq!(cst.raw_offset(), 8 * 3600);
        let gmt = from_tz_env("GMT+8").unwrap();
        assert_eq!(gmt.id(), "GMT+08:00");
        assert_eq!(gmt.raw_offset(), 8 * 3600);
        assert_eq!(from_tz_env("GMT+0800").unwrap().id(), "GMT+08:00");
        assert_eq!(from_tz_env("GMT+0830").unwrap().id(), "GMT+08:30");
        assert_eq!(from_tz_env("GMT+0830").unwrap().raw_offset(), 8 * 3600 + 30 * 60);
        assert_eq!(from_tz_env("UTC+8").unwrap().id(), "GMT-08:00");
        assert_eq!(from_tz_env("UTC+8").unwrap().raw_offset(), -8 * 3600);
        assert_eq!(for_id("UTC+08:00").id(), "GMT");
        let utc = from_tz_env("UTC").unwrap();
        assert_eq!(utc.id(), "UTC");
        assert_eq!(utc.raw_offset(), 0);
        if let Some(shanghai) = from_tz_env(":Asia/Shanghai") {
            assert_eq!(shanghai.id(), "Asia/Shanghai");
            assert_eq!(shanghai.raw_offset(), 8 * 3600);
            assert_eq!(shanghai.display_name(false, 0), "CST");
            assert_eq!(shanghai.display_name(false, 1), "China Standard Time");
            assert_eq!(shanghai.display_name(true, 0), "CDT");
            assert_eq!(shanghai.display_name(true, 1), "China Daylight Time");
            assert!(!shanghai.use_daylight());
            assert_eq!(shanghai.dst_savings(), 0);
        }
        if let Some(ny) = from_tz_env("America/New_York") {
            assert_eq!(ny.id(), "America/New_York");
            assert_eq!(ny.raw_offset(), -5 * 3600);
            assert_eq!(ny.offset_at_seconds(0), -5 * 3600);
            assert_eq!(ny.offset_at_seconds(1_593_561_600), -4 * 3600);
            assert_eq!(ny.display_name(false, 0), "EST");
            assert_eq!(ny.display_name(true, 0), "EDT");
            assert_eq!(ny.display_name(false, 1), "Eastern Standard Time");
            assert_eq!(ny.display_name(true, 1), "Eastern Daylight Time");
            assert!(ny.use_daylight());
            assert_eq!(ny.dst_savings(), 3600);
        }
    }

    #[test]
    fn local_zone_is_bounded_and_valid() {
        let data = local();
        assert!(!data.id().is_empty());
        assert!(data.raw_offset().abs() <= 18 * 3600);
    }

    #[test]
    fn date_string_uses_cldr_short_names() {
        if let Some(sao) = from_tz_env("America/Sao_Paulo") {
            assert_eq!(
                format_date_java(0, &sao),
                "Wed Dec 31 21:00:00 GMT-03:00 1969"
            );
        }
        if let Some(ny) = from_tz_env("America/New_York") {
            assert_eq!(format_date_java(0, &ny), "Wed Dec 31 19:00:00 EST 1969");
            assert_eq!(
                format_date_java(1_593_561_600_000, &ny),
                "Tue Jun 30 20:00:00 EDT 2020"
            );
        }
    }

    fn windows_tzi_bytes(
        bias: i32,
        standard_bias: i32,
        daylight_bias: i32,
        standard: [u16; 8],
        daylight: [u16; 8],
    ) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&bias.to_le_bytes());
        out.extend_from_slice(&standard_bias.to_le_bytes());
        out.extend_from_slice(&daylight_bias.to_le_bytes());
        for value in standard {
            out.extend_from_slice(&value.to_le_bytes());
        }
        for value in daylight {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out
    }

    #[test]
    fn windows_tzi_rules_match_expected_offsets() {
        let bytes = windows_tzi_bytes(
            300,
            0,
            -60,
            [0, 11, 0, 1, 2, 0, 0, 0],
            [0, 3, 0, 2, 2, 0, 0, 0],
        );
        let tzi = parse_windows_tzi(&bytes).unwrap();
        let data = windows_zone_data(
            "America/New_York",
            tzi,
            &[],
            "Eastern Standard Time",
            "Eastern Daylight Time",
        );
        assert_eq!(data.raw_offset(), -5 * 3600);
        assert_eq!(data.offset_at_seconds(0), -5 * 3600);
        assert_eq!(data.offset_at_seconds(1_593_561_600), -4 * 3600);
        assert!(data.use_daylight());
        assert_eq!(data.dst_savings(), 3600);
        assert_eq!(data.display_name(false, 0), "EST");
        assert_eq!(data.display_name(true, 0), "EDT");
        assert_eq!(
            data.display_name_for_locale(false, 1, "zh_CN"),
            "北美东部标准时间"
        );
        assert_eq!(
            data.display_name_for_locale(true, 1, "zh_CN"),
            "北美东部夏令时间"
        );
    }

    #[test]
    fn windows_tzi_without_dst_uses_standard_offset() {
        let bytes = windows_tzi_bytes(-480, 0, 0, [0; 8], [0; 8]);
        let tzi = parse_windows_tzi(&bytes).unwrap();
        let data = windows_zone_data("Asia/Shanghai", tzi, &[], "中国标准时间", "");
        assert_eq!(data.raw_offset(), 8 * 3600);
        assert_eq!(data.offset_at_seconds(0), 8 * 3600);
        assert!(!data.use_daylight());
        assert_eq!(data.dst_savings(), 0);
        assert_eq!(data.display_name(false, 0), "CST");
        assert_eq!(
            data.display_name_for_locale(false, 1, "zh_CN"),
            "中国标准时间"
        );
    }

    #[test]
    fn windows_mapping_tables_cover_common_zones() {
        assert_eq!(
            crate::timezone_windows::windows_to_iana("China Standard Time", "CN"),
            Some("Asia/Shanghai")
        );
        assert_eq!(
            crate::timezone_windows::windows_to_iana("China Standard Time", "HK"),
            Some("Asia/Hong_Kong")
        );
        assert_eq!(
            crate::timezone_windows::windows_to_iana("Eastern Standard Time", "US"),
            Some("America/New_York")
        );
        assert_eq!(
            crate::timezone_windows::windows_to_iana("Eastern Standard Time", "001"),
            Some("America/New_York")
        );
        assert_eq!(
            crate::timezone_windows::iana_to_windows("Asia/Shanghai"),
            Some("China Standard Time")
        );
        assert_eq!(
            crate::timezone_windows::iana_to_windows("Asia/Calcutta"),
            Some("India Standard Time")
        );
    }

    #[test]
    fn windows_dynamic_dst_entries_override_base_rules() {
        let base = parse_windows_tzi(&windows_tzi_bytes(-480, 0, 0, [0; 8], [0; 8])).unwrap();
        let dynamic = parse_windows_tzi(&windows_tzi_bytes(
            300,
            0,
            -60,
            [0, 11, 0, 1, 2, 0, 0, 0],
            [0, 3, 0, 2, 2, 0, 0, 0],
        ))
        .unwrap();
        let data = windows_zone_data(
            "America/New_York",
            base,
            &[(2020, dynamic)],
            "Eastern Standard Time",
            "Eastern Daylight Time",
        );
        assert!(data.use_daylight());
        assert_eq!(data.offset_at_seconds(1_593_561_600), -4 * 3600);
    }

    #[test]
    fn localized_names_cover_non_english_locales() {
        assert_eq!(
            timezone_names::lookup("zh_CN", "Asia/Shanghai", false, 1),
            Some("中国标准时间")
        );
        assert_eq!(
            timezone_names::lookup("zh-Hans-CN", "Asia/Shanghai", true, 1),
            Some("中国夏令时间")
        );
        assert_eq!(
            timezone_names::lookup("ja_JP", "Asia/Tokyo", false, 1),
            Some("日本標準時")
        );
        assert_eq!(
            timezone_names::lookup("fr_FR", "Europe/Paris", false, 1),
            Some("heure normale d’Europe centrale")
        );
        assert_eq!(
            timezone_names::lookup("de_DE", "Europe/Paris", false, 0),
            Some("MEZ")
        );
        assert_eq!(
            timezone_names::lookup("en_US", "America/New_York", true, 0),
            Some("EDT")
        );
        assert_eq!(
            timezone_names::lookup("fr", "Europe/Paris", false, 1),
            Some("heure normale d’Europe centrale")
        );
        assert_eq!(
            timezone_names::lookup("unknown", "Asia/Shanghai", false, 1),
            Some("China Standard Time")
        );
        assert_eq!(
            timezone_names::lookup("", "Asia/Shanghai", false, 1),
            Some("Shanghai (+0)")
        );
        assert_eq!(
            timezone_names::lookup("", "Asia/Shanghai", false, 0),
            Some("GMT+08:00")
        );
        assert_eq!(timezone_names::normalize_locale("C.UTF-8"), "en_US");
        assert_eq!(timezone_names::normalize_locale("zh-Hans-CN"), "zh_CN");
    }

    #[cfg(target_vendor = "apple")]
    #[test]
    fn apple_zone_data_matches_expected_offsets() {
        use objc2_foundation::{NSString, NSTimeZone};
        let ny = NSTimeZone::timeZoneWithName(&NSString::from_str("America/New_York")).unwrap();
        let data = apple_zone_data(&ny, "America/New_York");
        assert_eq!(data.raw_offset(), -5 * 3600);
        assert_eq!(data.offset_at_seconds(0), -5 * 3600);
        assert_eq!(data.offset_at_seconds(1_593_561_600), -4 * 3600);
        assert!(data.use_daylight());
        assert_eq!(data.dst_savings(), 3600);
        let shanghai =
            NSTimeZone::timeZoneWithName(&NSString::from_str("Asia/Shanghai")).unwrap();
        let data = apple_zone_data(&shanghai, "Asia/Shanghai");
        assert_eq!(data.raw_offset(), 8 * 3600);
        assert_eq!(data.offset_at_seconds(0), 8 * 3600);
        assert!(!data.use_daylight());
    }
}
