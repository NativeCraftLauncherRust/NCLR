//! JDK 25 available-locale table and locale string helpers.
//!
//! The binary layout is `LCN1`, locale count (u32), locale strings
//! (u16 length + UTF-8 bytes), DateFormatSymbols order count (u32), then
//! u16 indices into the locale list. Integers are big-endian.
use std::sync::OnceLock;

const DATA: &[u8] = include_bytes!("locale_names.bin");

struct Table {
    locales: Vec<&'static str>,
    date_format_order: Vec<u16>,
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| parse_table(DATA).unwrap_or_else(empty))
}

fn empty() -> Table {
    Table {
        locales: Vec::new(),
        date_format_order: Vec::new(),
    }
}

fn parse_table(data: &'static [u8]) -> Option<Table> {
    if data.len() < 8 || &data[..4] != b"LCN1" {
        return None;
    }
    let mut at = 4;
    let count = read_u32(data, &mut at)? as usize;
    let mut locales = Vec::with_capacity(count);
    for _ in 0..count {
        locales.push(read_str(data, &mut at)?);
    }
    let order_count = read_u32(data, &mut at)? as usize;
    let mut date_format_order = Vec::with_capacity(order_count);
    for _ in 0..order_count {
        date_format_order.push(read_u16(data, &mut at)?);
    }
    Some(Table {
        locales,
        date_format_order,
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

pub(crate) fn locales() -> &'static [&'static str] {
    &table().locales
}

pub(crate) fn date_format_locales() -> Vec<&'static str> {
    let table = table();
    table
        .date_format_order
        .iter()
        .filter_map(|&index| table.locales.get(index as usize).copied())
        .collect()
}

pub(crate) struct Parts<'a> {
    pub language: &'a str,
    pub country: &'a str,
    pub script: &'a str,
    pub variant: &'a str,
    pub extension: &'a str,
}

pub(crate) fn parse(text: &str) -> Parts<'_> {
    let mut parts = text.split('_');
    let language = parts.next().unwrap_or("");
    let second = parts.next().unwrap_or("");
    let third = parts.next().unwrap_or("");
    let fourth = parts.next().unwrap_or("");
    let mut country = "";
    let mut script = "";
    let mut variant = "";
    let mut extension = "";
    if second.starts_with('#') {
        extension = &second[1..];
    } else {
        country = second;
    }
    if third.starts_with('#') {
        if extension.is_empty() {
            extension = &third[1..];
        }
    } else if !third.is_empty() {
        variant = third;
    }
    if fourth.starts_with('#') && extension.is_empty() {
        extension = &fourth[1..];
    }
    if extension.len() == 4 && extension.bytes().all(|b| b.is_ascii_alphabetic()) {
        script = extension;
        extension = "";
    }
    Parts {
        language,
        country,
        script,
        variant,
        extension,
    }
}

pub(crate) fn language(text: &str) -> &str {
    parse(text).language
}

pub(crate) fn country(text: &str) -> &str {
    parse(text).country
}

pub(crate) fn script(text: &str) -> &str {
    parse(text).script
}

pub(crate) fn variant(text: &str) -> &str {
    parse(text).variant
}

pub(crate) fn to_language_tag(text: &str) -> String {
    let parts = parse(text);
    if parts.language.is_empty() {
        return "und".into();
    }
    if parts.language == "no" && parts.country == "NO" && parts.variant == "NY" {
        return "nn-NO".into();
    }
    let mut tag = parts.language.to_owned();
    if !parts.script.is_empty() {
        tag.push('-');
        tag.push_str(parts.script);
    }
    if !parts.country.is_empty() {
        tag.push('-');
        tag.push_str(parts.country);
    }
    if parts.extension.starts_with("u-") {
        tag.push('-');
        tag.push_str(parts.extension);
        if !parts.variant.is_empty() {
            tag.push_str("-x-lvariant-");
            tag.push_str(parts.variant);
        }
    } else if parts.extension.starts_with("x-") {
        tag.push('-');
        tag.push_str(parts.extension);
        if !parts.variant.is_empty() {
            tag.push('-');
            tag.push_str(parts.variant);
        }
    } else if !parts.variant.is_empty() {
        tag.push('-');
        tag.push_str(parts.variant);
    }
    tag
}

pub(crate) fn from_language_tag(tag: &str) -> String {
    let tag = tag.trim();
    if tag.is_empty() || tag.eq_ignore_ascii_case("und") {
        return String::new();
    }
    if tag.eq_ignore_ascii_case("i-klingon") {
        return "tlh".into();
    }
    let mut tokens = tag.split('-').filter(|token| !token.is_empty());
    let Some(first) = tokens.next() else {
        return String::new();
    };
    let language = first.to_ascii_lowercase();
    if language == "und" {
        return String::new();
    }
    let mut script = String::new();
    let mut country = String::new();
    let mut variant = String::new();
    let mut extension = String::new();
    let mut in_extension = false;
    let mut extension_kind = '\0';
    let mut private_variant = String::new();
    let mut expect_private_variant = false;
    for token in tokens {
        if in_extension {
            if expect_private_variant {
                private_variant = token.to_ascii_uppercase();
                expect_private_variant = false;
                continue;
            }
            if extension_kind == 'u' && token.eq_ignore_ascii_case("x") {
                extension_kind = 'x';
                continue;
            }
            if extension_kind == 'x' && token.eq_ignore_ascii_case("lvariant") {
                expect_private_variant = true;
                continue;
            }
            if extension.is_empty() {
                extension.push(extension_kind);
            }
            extension.push('-');
            extension.push_str(token);
            continue;
        }
        if token.len() == 1 && (token.eq_ignore_ascii_case("u") || token.eq_ignore_ascii_case("x")) {
            in_extension = true;
            extension_kind = token.chars().next().unwrap().to_ascii_lowercase();
            continue;
        }
        if script.is_empty()
            && country.is_empty()
            && variant.is_empty()
            && token.len() == 4
            && token.bytes().all(|b| b.is_ascii_alphabetic())
        {
            let mut chars = token.chars();
            if let Some(first) = chars.next() {
                script.push(first.to_ascii_uppercase());
                script.extend(chars.map(|c| c.to_ascii_lowercase()));
            }
            continue;
        }
        if country.is_empty()
            && ((token.len() == 2 && token.bytes().all(|b| b.is_ascii_alphabetic()))
                || (token.len() == 3 && token.bytes().all(|b| b.is_ascii_digit())))
        {
            country = token.to_ascii_uppercase();
            continue;
        }
        if variant.is_empty()
            && ((token.len() >= 5 && token.len() <= 8 && token.bytes().all(|b| b.is_ascii_alphanumeric()))
                || (token.len() == 4 && token.as_bytes()[0].is_ascii_digit()))
        {
            variant = token.to_ascii_uppercase();
            continue;
        }
    }
    if variant.is_empty() && !private_variant.is_empty() {
        variant = private_variant;
    }
    let mut text = language;
    if !country.is_empty() || !script.is_empty() || !variant.is_empty() || !extension.is_empty() {
        text.push('_');
        text.push_str(&country);
    }
    if !script.is_empty() {
        text.push_str("_#");
        text.push_str(&script);
    } else if !variant.is_empty() {
        text.push('_');
        text.push_str(&variant);
    }
    if !extension.is_empty() {
        text.push_str("_#");
        text.push_str(&extension);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_language_tags() {
        assert_eq!(from_language_tag("ja-JP-u-ca-japanese-x-lvariant-JP"), "ja_JP_JP_#u-ca-japanese");
        assert_eq!(from_language_tag("en-US-x-private"), "en_US_#x-private");
        assert_eq!(from_language_tag("be-TARASK"), "be__TARASK");
        assert_eq!(from_language_tag("hi-Latn"), "hi__#Latn");
        assert_eq!(from_language_tag("to-Latn-TO"), "to_TO_#Latn");
        assert_eq!(from_language_tag("es-419"), "es_419");
        assert_eq!(from_language_tag("und"), "");
        assert_eq!(to_language_tag("ja_JP_JP_#u-ca-japanese"), "ja-JP-u-ca-japanese-x-lvariant-JP");
        assert_eq!(to_language_tag("en_US_#x-private"), "en-US-x-private");
        assert_eq!(to_language_tag("be__TARASK"), "be-TARASK");
        assert_eq!(to_language_tag("hi__#Latn"), "hi-Latn");
        assert_eq!(to_language_tag("to_TO_#Latn"), "to-Latn-TO");
        assert_eq!(to_language_tag("es_419"), "es-419");
        assert_eq!(to_language_tag(""), "und");
    }
}
