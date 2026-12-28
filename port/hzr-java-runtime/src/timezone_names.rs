//! Compact CLDR timezone display-name table generated from JDK 25.
//!
//! The binary layout is:
//! `TZN1`, locale count (u16), zone count (u16), string count (u32),
//! locale strings, zone strings, string pool, then six u16 string indices
//! per locale/zone (short standard, short daylight, long standard, long daylight,
//! long generic, short generic).
//! Integers are big-endian, matching `DataOutputStream`.
use std::sync::OnceLock;

const DATA: &[u8] = include_bytes!("timezone_names.bin");

struct Table {
    locales: Vec<&'static str>,
    zones: Vec<&'static str>,
    strings: Vec<&'static str>,
    indices: Vec<u16>,
}

impl Table {
    fn locale_index(&self, locale: &str) -> Option<usize> {
        self.locales.iter().position(|&value| value == locale)
    }
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| parse(DATA).unwrap_or_else(empty))
}

fn empty() -> Table {
    Table {
        locales: Vec::new(),
        zones: Vec::new(),
        strings: Vec::new(),
        indices: Vec::new(),
    }
}

fn parse(data: &'static [u8]) -> Option<Table> {
    if data.len() < 12 || &data[..4] != b"TZN1" {
        return None;
    }
    let mut at = 4;
    let locale_count = read_u16(data, &mut at)? as usize;
    let zone_count = read_u16(data, &mut at)? as usize;
    let string_count = read_u32(data, &mut at)? as usize;
    let mut locales = Vec::with_capacity(locale_count);
    for _ in 0..locale_count {
        locales.push(read_str(data, &mut at)?);
    }
    let mut zones = Vec::with_capacity(zone_count);
    for _ in 0..zone_count {
        zones.push(read_str(data, &mut at)?);
    }
    let mut strings = Vec::with_capacity(string_count);
    for _ in 0..string_count {
        strings.push(read_str(data, &mut at)?);
    }
    let index_count = locale_count.checked_mul(zone_count)?.checked_mul(6)?;
    let mut indices = Vec::with_capacity(index_count);
    for _ in 0..index_count {
        indices.push(read_u16(data, &mut at)?);
    }
    Some(Table {
        locales,
        zones,
        strings,
        indices,
    })
}

fn read_u16(data: &[u8], at: &mut usize) -> Option<u16> {
    let bytes = data.get(*at..*at + 2)?;
    *at += 2;
    Some(u16::from_be_bytes(bytes.try_into().ok()?))
}

fn read_u32(data: &[u8], at: &mut usize) -> Option<u32> {
    let bytes = data.get(*at..*at + 4)?;
    *at += 4;
    Some(u32::from_be_bytes(bytes.try_into().ok()?))
}

fn read_str(data: &'static [u8], at: &mut usize) -> Option<&'static str> {
    let len = read_u16(data, at)? as usize;
    let bytes = data.get(*at..*at + len)?;
    *at += len;
    std::str::from_utf8(bytes).ok()
}

pub(crate) fn lookup(
    locale: &str,
    id: &str,
    daylight: bool,
    style: i32,
) -> Option<&'static str> {
    let table = table();
    if table.zones.is_empty() {
        return None;
    }
    let normalized = normalize_locale(locale);
    let locale_index = table
        .locale_index(&normalized)
        .or_else(|| table.locale_index(&language_default(&normalized)))
        .or_else(|| table.locale_index("en_US"))?;
    let zone_index = table.zones.binary_search(&id).ok()?;
    let base = (locale_index * table.zones.len() + zone_index) * 6;
    let column = match (style == 1, daylight) {
        (false, false) => 0,
        (false, true) => 1,
        (true, false) => 2,
        (true, true) => 3,
    };
    let index = *table.indices.get(base + column)? as usize;
    table
        .strings
        .get(index)
        .copied()
        .filter(|name| !name.is_empty())
}

pub(crate) fn lookup_generic(locale: &str, id: &str, style: i32) -> Option<&'static str> {
    let table = table();
    if table.zones.is_empty() {
        return None;
    }
    let normalized = normalize_locale(locale);
    let locale_index = table
        .locale_index(&normalized)
        .or_else(|| table.locale_index(&language_default(&normalized)))
        .or_else(|| table.locale_index("en_US"))?;
    let zone_index = table.zones.binary_search(&id).ok()?;
    let base = (locale_index * table.zones.len() + zone_index) * 6;
    let column = if style == 1 { 4 } else { 5 };
    let index = *table.indices.get(base + column)? as usize;
    table
        .strings
        .get(index)
        .copied()
        .filter(|name| !name.is_empty())
}

pub(crate) fn zones() -> Vec<&'static str> {
    table().zones.clone()
}

pub(crate) fn normalize_locale(raw: &str) -> String {
    let raw = raw.trim();
    if raw.is_empty() {
        return "ROOT".into();
    }
    let raw = raw.split(['.', '@', '#']).next().unwrap_or(raw);
    if raw.eq_ignore_ascii_case("C") || raw.eq_ignore_ascii_case("POSIX") {
        return "en_US".into();
    }
    let mut parts = raw.split(['_', '-']).filter(|part| !part.is_empty());
    let language = parts.next().unwrap_or("en").to_ascii_lowercase();
    let mut country = None;
    let mut script = None;
    for part in parts {
        if part.len() == 2 && part.bytes().all(|b| b.is_ascii_alphabetic()) {
            country = Some(part.to_ascii_uppercase());
        } else if part.len() == 4 && part.bytes().all(|b| b.is_ascii_alphabetic()) {
            script = Some(part.to_ascii_lowercase());
        }
    }
    if country.is_none() {
        if language == "zh" {
            country = Some(match script.as_deref() {
                Some("hant") => "TW".into(),
                _ => "CN".into(),
            });
        } else {
            country = default_country(&language).map(str::to_owned);
        }
    }
    match country {
        Some(country) => format!("{language}_{country}"),
        None => language,
    }
}

fn language_default(locale: &str) -> String {
    let language = locale.split('_').next().unwrap_or(locale);
    match default_country(language) {
        Some(country) => format!("{language}_{country}"),
        None => "en_US".into(),
    }
}

fn default_country(language: &str) -> Option<&'static str> {
    Some(match language {
        "en" => "US",
        "zh" => "CN",
        "fr" => "FR",
        "de" => "DE",
        "it" => "IT",
        "es" => "ES",
        "pt" => "BR",
        "ru" => "RU",
        "uk" => "UA",
        "pl" => "PL",
        "nl" => "NL",
        "sv" => "SE",
        "da" => "DK",
        "fi" => "FI",
        "nb" => "NO",
        "cs" => "CZ",
        "hu" => "HU",
        "ro" => "RO",
        "el" => "GR",
        "tr" => "TR",
        "ar" => "SA",
        "he" => "IL",
        "hi" => "IN",
        "th" => "TH",
        "vi" => "VN",
        "id" => "ID",
        "ms" => "MY",
        "fil" => "PH",
        _ => return None,
    })
}
