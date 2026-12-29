//! Minecraft 1.12.2 NBT (Named Binary Tag) reader/writer.
//!
//! Big-endian binary format with tag ids 0..=12. This is the same wire and
//! on-disk format used by `level.dat`, chunk/anvil files and item `tag`
//! payloads in Java Edition 1.12.2.

use std::collections::HashMap;
use std::io::Read;

#[derive(Debug, Clone, PartialEq)]
pub enum Tag {
    End,
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<u8>),
    String(String),
    List(Vec<Tag>),
    Compound(HashMap<String, Tag>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

impl Tag {
    pub fn compound() -> Self {
        Tag::Compound(HashMap::new())
    }

    pub fn list_of(values: Vec<Tag>) -> Self {
        Tag::List(values)
    }

    pub fn as_i32(&self) -> Option<i32> {
        match self {
            Tag::Byte(v) => Some(*v as i32),
            Tag::Short(v) => Some(*v as i32),
            Tag::Int(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Tag::Byte(v) => Some(*v as i64),
            Tag::Short(v) => Some(*v as i64),
            Tag::Int(v) => Some(*v as i64),
            Tag::Long(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Tag::Float(v) => Some(*v as f64),
            Tag::Double(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Tag::String(v) => Some(v),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&[Tag]> {
        match self {
            Tag::List(v) => Some(v),
            _ => None,
        }
    }

    pub fn as_compound(&self) -> Option<&HashMap<String, Tag>> {
        match self {
            Tag::Compound(v) => Some(v),
            _ => None,
        }
    }

    pub fn as_compound_mut(&mut self) -> Option<&mut HashMap<String, Tag>> {
        match self {
            Tag::Compound(v) => Some(v),
            _ => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&Tag> {
        self.as_compound()?.get(key)
    }

    pub fn insert(&mut self, key: &str, value: Tag) {
        if let Tag::Compound(map) = self {
            map.insert(key.to_string(), value);
        }
    }

    pub fn take(&mut self, key: &str) -> Option<Tag> {
        if let Tag::Compound(map) = self {
            map.remove(key)
        } else {
            None
        }
    }
}

const TAG_END: u8 = 0;
const TAG_BYTE: u8 = 1;
const TAG_SHORT: u8 = 2;
const TAG_INT: u8 = 3;
const TAG_LONG: u8 = 4;
const TAG_FLOAT: u8 = 5;
const TAG_DOUBLE: u8 = 6;
const TAG_BYTE_ARRAY: u8 = 7;
const TAG_STRING: u8 = 8;
const TAG_LIST: u8 = 9;
const TAG_COMPOUND: u8 = 10;
const TAG_INT_ARRAY: u8 = 11;
const TAG_LONG_ARRAY: u8 = 12;

fn tag_id(tag: &Tag) -> u8 {
    match tag {
        Tag::End => TAG_END,
        Tag::Byte(_) => TAG_BYTE,
        Tag::Short(_) => TAG_SHORT,
        Tag::Int(_) => TAG_INT,
        Tag::Long(_) => TAG_LONG,
        Tag::Float(_) => TAG_FLOAT,
        Tag::Double(_) => TAG_DOUBLE,
        Tag::ByteArray(_) => TAG_BYTE_ARRAY,
        Tag::String(_) => TAG_STRING,
        Tag::List(_) => TAG_LIST,
        Tag::Compound(_) => TAG_COMPOUND,
        Tag::IntArray(_) => TAG_INT_ARRAY,
        Tag::LongArray(_) => TAG_LONG_ARRAY,
    }
}

struct Writer {
    out: Vec<u8>,
}

impl Writer {
    fn u8(&mut self, v: u8) {
        self.out.push(v);
    }
    fn i8(&mut self, v: i8) {
        self.out.push(v as u8);
    }
    fn i16(&mut self, v: i16) {
        self.out.extend_from_slice(&v.to_be_bytes());
    }
    fn u16(&mut self, v: u16) {
        self.out.extend_from_slice(&v.to_be_bytes());
    }
    fn i32(&mut self, v: i32) {
        self.out.extend_from_slice(&v.to_be_bytes());
    }
    fn i64(&mut self, v: i64) {
        self.out.extend_from_slice(&v.to_be_bytes());
    }
    fn f32(&mut self, v: f32) {
        self.out.extend_from_slice(&v.to_be_bytes());
    }
    fn f64(&mut self, v: f64) {
        self.out.extend_from_slice(&v.to_be_bytes());
    }
    fn string(&mut self, s: &str) {
        let bytes = s.as_bytes();
        self.u16(bytes.len() as u16);
        self.out.extend_from_slice(bytes);
    }
    fn payload(&mut self, tag: &Tag) {
        match tag {
            Tag::End => {}
            Tag::Byte(v) => self.i8(*v),
            Tag::Short(v) => self.i16(*v),
            Tag::Int(v) => self.i32(*v),
            Tag::Long(v) => self.i64(*v),
            Tag::Float(v) => self.f32(*v),
            Tag::Double(v) => self.f64(*v),
            Tag::ByteArray(bytes) => {
                self.i32(bytes.len() as i32);
                self.out.extend_from_slice(bytes);
            }
            Tag::String(s) => self.string(s),
            Tag::List(items) => {
                let element_id = items.first().map(tag_id).unwrap_or(TAG_END);
                self.u8(element_id);
                self.i32(items.len() as i32);
                for item in items {
                    self.payload(item);
                }
            }
            Tag::Compound(map) => {
                for (key, value) in map {
                    self.u8(tag_id(value));
                    self.string(key);
                    self.payload(value);
                }
                self.u8(TAG_END);
            }
            Tag::IntArray(values) => {
                self.i32(values.len() as i32);
                for value in values {
                    self.i32(*value);
                }
            }
            Tag::LongArray(values) => {
                self.i32(values.len() as i32);
                for value in values {
                    self.i64(*value);
                }
            }
        }
    }
}

/// Serialize a named root tag (the standard NBT file/network form).
pub fn write_root(name: &str, tag: &Tag) -> Vec<u8> {
    let mut writer = Writer { out: Vec::new() };
    writer.u8(tag_id(tag));
    writer.string(name);
    writer.payload(tag);
    writer.out
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

type NbtResult<T> = Result<T, String>;

impl<'a> Reader<'a> {
    fn read_exact(&mut self, n: usize) -> NbtResult<&'a [u8]> {
        if self.pos + n > self.data.len() {
            return Err(format!("NBT truncated at byte {} (need {n})", self.pos));
        }
        let slice = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(slice)
    }
    fn u8(&mut self) -> NbtResult<u8> {
        Ok(self.read_exact(1)?[0])
    }
    fn i8(&mut self) -> NbtResult<i8> {
        Ok(self.u8()? as i8)
    }
    fn i16(&mut self) -> NbtResult<i16> {
        let b = self.read_exact(2)?;
        Ok(i16::from_be_bytes([b[0], b[1]]))
    }
    fn u16(&mut self) -> NbtResult<u16> {
        let b = self.read_exact(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }
    fn i32(&mut self) -> NbtResult<i32> {
        let b = self.read_exact(4)?;
        Ok(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn i64(&mut self) -> NbtResult<i64> {
        let b = self.read_exact(8)?;
        Ok(i64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
    }
    fn f32(&mut self) -> NbtResult<f32> {
        let b = self.read_exact(4)?;
        Ok(f32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn f64(&mut self) -> NbtResult<f64> {
        let b = self.read_exact(8)?;
        Ok(f64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
    }
    fn string(&mut self) -> NbtResult<String> {
        let len = self.u16()? as usize;
        let bytes = self.read_exact(len)?;
        String::from_utf8(bytes.to_vec()).map_err(|_| "NBT string is not UTF-8".to_string())
    }
    fn len(&mut self) -> NbtResult<usize> {
        let len = self.i32()?;
        if len < 0 || len as usize > 64 * 1024 * 1024 {
            return Err(format!("NBT invalid length {len}"));
        }
        Ok(len as usize)
    }
    fn payload(&mut self, id: u8, depth: usize) -> NbtResult<Tag> {
        if depth > 512 {
            return Err("NBT nesting too deep".into());
        }
        Ok(match id {
            TAG_END => Tag::End,
            TAG_BYTE => Tag::Byte(self.i8()?),
            TAG_SHORT => Tag::Short(self.i16()?),
            TAG_INT => Tag::Int(self.i32()?),
            TAG_LONG => Tag::Long(self.i64()?),
            TAG_FLOAT => Tag::Float(self.f32()?),
            TAG_DOUBLE => Tag::Double(self.f64()?),
            TAG_BYTE_ARRAY => {
                let len = self.len()?;
                Tag::ByteArray(self.read_exact(len)?.to_vec())
            }
            TAG_STRING => Tag::String(self.string()?),
            TAG_LIST => {
                let element_id = self.u8()?;
                let len = self.len()?;
                if element_id == TAG_END && len > 0 {
                    return Err("NBT non-empty list with End element type".into());
                }
                let mut items = Vec::with_capacity(len.min(4096));
                for _ in 0..len {
                    items.push(self.payload(element_id, depth + 1)?);
                }
                Tag::List(items)
            }
            TAG_COMPOUND => {
                let mut map = HashMap::new();
                loop {
                    let child_id = self.u8()?;
                    if child_id == TAG_END {
                        break;
                    }
                    let key = self.string()?;
                    let value = self.payload(child_id, depth + 1)?;
                    map.insert(key, value);
                }
                Tag::Compound(map)
            }
            TAG_INT_ARRAY => {
                let len = self.len()?;
                let mut values = Vec::with_capacity(len.min(4096));
                for _ in 0..len {
                    values.push(self.i32()?);
                }
                Tag::IntArray(values)
            }
            TAG_LONG_ARRAY => {
                let len = self.len()?;
                let mut values = Vec::with_capacity(len.min(4096));
                for _ in 0..len {
                    values.push(self.i64()?);
                }
                Tag::LongArray(values)
            }
            other => return Err(format!("NBT unknown tag id {other}")),
        })
    }
}

/// Parse a full named root tag. Returns `(name, tag)`.
pub fn read_root(data: &[u8]) -> NbtResult<(String, Tag)> {
    let mut reader = Reader { data, pos: 0 };
    let id = reader.u8()?;
    if id == TAG_END {
        return Ok((String::new(), Tag::End));
    }
    let name = reader.string()?;
    let tag = reader.payload(id, 0)?;
    if reader.pos != data.len() {
        return Err(format!("NBT trailing bytes: {} unread at {}", data.len() - reader.pos, reader.pos));
    }
    Ok((name, tag))
}

pub fn gzip_compress(data: &[u8]) -> Result<Vec<u8>, String> {
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write;
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data).map_err(|e| format!("gzip compress: {e}"))?;
    encoder.finish().map_err(|e| format!("gzip finish: {e}"))
}

pub fn gzip_decompress(data: &[u8]) -> Result<Vec<u8>, String> {
    use flate2::read::GzDecoder;
    let mut decoder = GzDecoder::new(data);
    let mut out = Vec::new();
    decoder.read_to_end(&mut out).map_err(|e| format!("gzip decompress: {e}"))?;
    Ok(out)
}

/// Compress `level.dat`-style NBT with gzip and write `name` + tag.
pub fn write_gzip_root(name: &str, tag: &Tag) -> Result<Vec<u8>, String> {
    gzip_compress(&write_root(name, tag))
}

/// Decompress gzip bytes and parse the named root tag.
pub fn read_gzip_root(data: &[u8]) -> NbtResult<(String, Tag)> {
    let raw = gzip_decompress(data)?;
    read_root(&raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nbt_round_trip_all_types() {
        let mut compound = Tag::compound();
        compound.insert("byte", Tag::Byte(-7));
        compound.insert("short", Tag::Short(1234));
        compound.insert("int", Tag::Int(-123456));
        compound.insert("long", Tag::Long(0x0102030405060708));
        compound.insert("float", Tag::Float(1.5));
        compound.insert("double", Tag::Double(-2.25));
        compound.insert("bytes", Tag::ByteArray(vec![1, 2, 3, 255]));
        compound.insert("string", Tag::String("你好 Minecraft".into()));
        compound.insert("ints", Tag::IntArray(vec![-1, 0, 42]));
        compound.insert("longs", Tag::LongArray(vec![i64::MIN, 7]));
        let mut inner = Tag::compound();
        inner.insert("x", Tag::Int(3));
        compound.insert("list", Tag::List(vec![Tag::Compound(inner.as_compound().unwrap().clone())]));
        compound.insert("empty_list", Tag::List(Vec::new()));
        let bytes = write_root("root", &compound);
        let (name, parsed) = read_root(&bytes).unwrap();
        assert_eq!(name, "root");
        assert_eq!(parsed, compound);
        assert_eq!(parsed.get("int").unwrap().as_i32(), Some(-123456));
        assert_eq!(parsed.get("string").unwrap().as_str(), Some("你好 Minecraft"));
        let gz = write_gzip_root("level", &compound).unwrap();
        let (gname, gparsed) = read_gzip_root(&gz).unwrap();
        assert_eq!(gname, "level");
        assert_eq!(gparsed, compound);
        assert!(read_root(&bytes[..bytes.len() - 3]).is_err());
    }

    #[test]
    fn nbt_known_java_bytes() {
        // Hand-assembled root compound named "" with {"a": Int(1), "b": String("hi")}:
        // 0a 0000 03 0001 61 00000001 08 0001 62 0002 6869 00
        let data = [
            0x0a, 0x00, 0x00, 0x03, 0x00, 0x01, b'a', 0x00, 0x00, 0x00, 0x01, 0x08, 0x00, 0x01, b'b',
            0x00, 0x02, b'h', b'i', 0x00,
        ];
        let (name, tag) = read_root(&data).unwrap();
        assert_eq!(name, "");
        assert_eq!(tag.get("a").unwrap().as_i32(), Some(1));
        assert_eq!(tag.get("b").unwrap().as_str(), Some("hi"));
    }
}
