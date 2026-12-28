//! Bounded java.util.zip support: stored-block deflate output, full inflate
//! decoding, gzip streams and stored/deflated zip archives.
use super::{
    Bindings, Method, Result,
    Value::{self, *},
    Vm,
};
use crate::standard;

const DEFLATER: &str = "java/util/zip/Deflater";
const INFLATER: &str = "java/util/zip/Inflater";
const GZIP_IN: &str = "java/util/zip/GZIPInputStream";
const GZIP_OUT: &str = "java/util/zip/GZIPOutputStream";
const ZIP_ENTRY: &str = "java/util/zip/ZipEntry";
const ZIP_IN: &str = "java/util/zip/ZipInputStream";
const ZIP_OUT: &str = "java/util/zip/ZipOutputStream";
const ZIP_FILE: &str = "java/util/zip/ZipFile";
const BYTE_ARRAY_IN: &str = "java/io/ByteArrayInputStream";
const ENUMERATION: &str = "java/util/Enumeration";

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

fn field_bytes(vm: &Vm, o: Value, key: &str) -> Result<Vec<u8>> {
    match vm.obj(o)?.get(key) {
        Some(v) if v != Null => standard::bytes_of(vm, v),
        _ => Ok(Vec::new()),
    }
}

fn set_field_bytes(vm: &mut Vm, o: Value, key: &str, data: &[u8]) -> Result<()> {
    let arr = standard::byte_array(vm, data)?;
    vm.set(o, key, arr)
}

fn int_field(vm: &Vm, o: Value, key: &str, default: i32) -> i32 {
    vm.obj(o)
        .ok()
        .and_then(|x| x.get(key))
        .map(|v| v.int().unwrap_or(default))
        .unwrap_or(default)
}

fn long_field(vm: &Vm, o: Value, key: &str, default: i64) -> i64 {
    vm.obj(o)
        .ok()
        .and_then(|x| x.get(key))
        .map(|v| v.long().unwrap_or(default))
        .unwrap_or(default)
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in data {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn deflate_stored(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    if data.is_empty() {
        out.extend_from_slice(&[0x01, 0x00, 0x00, 0xFF, 0xFF]);
        return out;
    }
    let mut offset = 0usize;
    while offset < data.len() {
        let end = (offset + 65_535).min(data.len());
        let chunk = &data[offset..end];
        let final_block = end == data.len();
        out.push(if final_block { 0x01 } else { 0x00 });
        let len = chunk.len() as u16;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(chunk);
        offset = end;
    }
    out
}

fn zlib_compress(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    out.extend_from_slice(&deflate_stored(data));
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

fn gzip_compress(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x1F, 0x8B, 0x08, 0x00, 0, 0, 0, 0, 0x00, 0xFF];
    out.extend_from_slice(&deflate_stored(data));
    out.extend_from_slice(&crc32(data).to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out
}

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bit: u32,
    value: u32,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0, bit: 0, value: 0 }
    }
    fn bits(&mut self, count: u32) -> Result<u32> {
        while self.bit < count {
            let byte = *self.data.get(self.pos).ok_or("truncated deflate stream")?;
            self.pos += 1;
            self.value |= u32::from(byte) << self.bit;
            self.bit += 8;
        }
        let mask = if count == 32 { u32::MAX } else { (1u32 << count) - 1 };
        let out = self.value & mask;
        self.value >>= count;
        self.bit -= count;
        Ok(out)
    }
    fn align(&mut self) {
        self.value = 0;
        self.bit = 0;
    }
    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        self.align();
        let end = self.pos.checked_add(count).ok_or("deflate overflow")?;
        let slice = self.data.get(self.pos..end).ok_or("truncated deflate stream")?;
        self.pos = end;
        Ok(slice)
    }
}

struct Huffman {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl Huffman {
    fn new(lengths: &[u8]) -> Result<Self> {
        let mut counts = [0u16; 16];
        for &len in lengths {
            if len > 15 {
                return Err("invalid huffman length".into());
            }
            counts[len as usize] = counts[len as usize].saturating_add(1);
        }
        let mut offsets = [0u16; 16];
        let mut total = 0u16;
        for len in 1..16 {
            offsets[len] = total;
            total = total.saturating_add(counts[len]);
        }
        let mut symbols = vec![0u16; total as usize];
        for (symbol, &len) in lengths.iter().enumerate() {
            if len > 0 {
                let slot = offsets[len as usize] as usize;
                if slot >= symbols.len() {
                    return Err("invalid huffman table".into());
                }
                symbols[slot] = symbol as u16;
                offsets[len as usize] += 1;
            }
        }
        Ok(Self { counts, symbols })
    }
    fn decode(&self, reader: &mut BitReader<'_>) -> Result<u16> {
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0i32;
        for len in 1..=15 {
            code |= reader.bits(1)? as i32;
            let count = i32::from(self.counts[len]);
            if code - count < first {
                let slot = (index + (code - first)) as usize;
                return self.symbols.get(slot).copied().ok_or_else(|| "invalid huffman code".into());
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("invalid huffman code".into())
    }
}

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
    131, 163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
    13, 13,
];

fn inflate_raw(data: &[u8]) -> Result<Vec<u8>> {
    let mut reader = BitReader::new(data);
    let mut out = Vec::new();
    loop {
        let final_block = reader.bits(1)? != 0;
        let kind = reader.bits(2)?;
        match kind {
            0 => {
                let header = reader.take(4)?;
                let len = u16::from_le_bytes([header[0], header[1]]);
                let nlen = u16::from_le_bytes([header[2], header[3]]);
                if len != !nlen {
                    return Err("invalid stored block".into());
                }
                let block = reader.take(usize::from(len))?;
                out.extend_from_slice(block);
            }
            1 | 2 => {
                let (lit, dist) = if kind == 1 {
                    let mut lit_lengths = vec![0u8; 288];
                    for (i, len) in lit_lengths.iter_mut().enumerate() {
                        *len = if i < 144 {
                            8
                        } else if i < 256 {
                            9
                        } else if i < 280 {
                            7
                        } else {
                            8
                        };
                    }
                    let dist_lengths = vec![5u8; 32];
                    (Huffman::new(&lit_lengths)?, Huffman::new(&dist_lengths)?)
                } else {
                    let hlit = reader.bits(5)? as usize + 257;
                    let hdist = reader.bits(5)? as usize + 1;
                    let hclen = reader.bits(4)? as usize + 4;
                    let order = [16usize, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
                    let mut code_lengths = [0u8; 19];
                    for &slot in order.iter().take(hclen) {
                        code_lengths[slot] = reader.bits(3)? as u8;
                    }
                    let code_tree = Huffman::new(&code_lengths)?;
                    let mut lengths = Vec::with_capacity(hlit + hdist);
                    while lengths.len() < hlit + hdist {
                        let symbol = code_tree.decode(&mut reader)?;
                        match symbol {
                            0..=15 => lengths.push(symbol as u8),
                            16 => {
                                let prev = *lengths.last().ok_or("repeat without previous length")?;
                                let repeat = reader.bits(2)? as usize + 3;
                                for _ in 0..repeat {
                                    lengths.push(prev);
                                }
                            }
                            17 => {
                                let repeat = reader.bits(3)? as usize + 3;
                                lengths.extend(std::iter::repeat_n(0, repeat));
                            }
                            18 => {
                                let repeat = reader.bits(7)? as usize + 11;
                                lengths.extend(std::iter::repeat_n(0, repeat));
                            }
                            _ => return Err("invalid code length symbol".into()),
                        }
                    }
                    if lengths.len() != hlit + hdist {
                        return Err("invalid code lengths".into());
                    }
                    let lit = Huffman::new(&lengths[..hlit])?;
                    let dist = Huffman::new(&lengths[hlit..])?;
                    (lit, dist)
                };
                loop {
                    let symbol = lit.decode(&mut reader)?;
                    match symbol {
                        0..=255 => out.push(symbol as u8),
                        256 => break,
                        257..=285 => {
                            let index = usize::from(symbol - 257);
                            let base = u32::from(*LEN_BASE.get(index).ok_or("invalid length symbol")?);
                            let extra = u32::from(*LEN_EXTRA.get(index).ok_or("invalid length symbol")?);
                            let length = base + reader.bits(extra)?;
                            let dsym = dist.decode(&mut reader)?;
                            let didx = usize::from(dsym);
                            let dbase = u32::from(*DIST_BASE.get(didx).ok_or("invalid distance symbol")?);
                            let dextra = u32::from(*DIST_EXTRA.get(didx).ok_or("invalid distance symbol")?);
                            let distance = dbase + reader.bits(dextra)?;
                            let distance = distance as usize;
                            if distance == 0 || distance > out.len() {
                                return Err("invalid distance".into());
                            }
                            for _ in 0..length {
                                let byte = out[out.len() - distance];
                                out.push(byte);
                            }
                        }
                        _ => return Err("invalid literal symbol".into()),
                    }
                }
            }
            _ => return Err("invalid deflate block type".into()),
        }
        if final_block {
            break;
        }
    }
    Ok(out)
}

fn inflate_zlib(data: &[u8]) -> Result<Vec<u8>> {
    if data.len() < 6 {
        return Err("truncated zlib stream".into());
    }
    let cmf = data[0];
    let flg = data[1];
    if cmf & 0x0F != 8 || (u16::from(cmf) * 256 + u16::from(flg)) % 31 != 0 {
        return Err("invalid zlib header".into());
    }
    let start = if flg & 0x20 != 0 { 6 } else { 2 };
    if data.len() < start + 4 {
        return Err("truncated zlib stream".into());
    }
    let out = inflate_raw(&data[start..data.len() - 4])?;
    let expected = u32::from_be_bytes([
        data[data.len() - 4],
        data[data.len() - 3],
        data[data.len() - 2],
        data[data.len() - 1],
    ]);
    if adler32(&out) != expected {
        return Err("zlib checksum mismatch".into());
    }
    Ok(out)
}

fn inflate_gzip(data: &[u8]) -> Result<Vec<u8>> {
    if data.len() < 18 || data[0] != 0x1F || data[1] != 0x8B || data[2] != 8 {
        return Err("invalid gzip header".into());
    }
    let flags = data[3];
    let mut pos = 10usize;
    if flags & 0x04 != 0 {
        if pos + 2 > data.len() {
            return Err("truncated gzip header".into());
        }
        let extra = usize::from(u16::from_le_bytes([data[pos], data[pos + 1]]));
        pos += 2 + extra;
    }
    if flags & 0x08 != 0 {
        while pos < data.len() && data[pos] != 0 {
            pos += 1;
        }
        pos += 1;
    }
    if flags & 0x10 != 0 {
        while pos < data.len() && data[pos] != 0 {
            pos += 1;
        }
        pos += 1;
    }
    if flags & 0x02 != 0 {
        pos += 2;
    }
    if pos + 8 > data.len() {
        return Err("truncated gzip stream".into());
    }
    let out = inflate_raw(&data[pos..data.len() - 8])?;
    let trailer = &data[data.len() - 8..];
    let expected_crc = u32::from_le_bytes([trailer[0], trailer[1], trailer[2], trailer[3]]);
    let expected_size = u32::from_le_bytes([trailer[4], trailer[5], trailer[6], trailer[7]]);
    if crc32(&out) != expected_crc || (out.len() as u32) != expected_size {
        return Err("gzip checksum mismatch".into());
    }
    Ok(out)
}

fn deflater_build(vm: &mut Vm, o: Value) -> Result<()> {
    if int_field(vm, o, "#built", 0) != 0 {
        return Ok(());
    }
    let input = field_bytes(vm, o, "#input")?;
    let nowrap = int_field(vm, o, "#nowrap", 0) != 0;
    let compressed = if nowrap {
        deflate_stored(&input)
    } else {
        zlib_compress(&input)
    };
    set_field_bytes(vm, o, "#compressed", &compressed)?;
    vm.set(o, "#built", I(1))?;
    vm.set(o, "#outPos", I(0))?;
    Ok(())
}

fn inflater_build(vm: &mut Vm, o: Value) -> Result<()> {
    if int_field(vm, o, "#built", 0) != 0 {
        return Ok(());
    }
    let input = field_bytes(vm, o, "#input")?;
    let nowrap = int_field(vm, o, "#nowrap", 0) != 0;
    let output = if nowrap {
        inflate_raw(&input)
    } else {
        inflate_zlib(&input)
    }
    .map_err(|_| vm.exception("java/util/zip/DataFormatException"))?;
    set_field_bytes(vm, o, "#output", &output)?;
    vm.set(o, "#built", I(1))?;
    vm.set(o, "#outPos", I(0))?;
    vm.set(o, "#inPos", I(input.len() as i32))?;
    Ok(())
}

fn inflate_into(vm: &mut Vm, o: Value, buffer: Option<Value>, off: i32, len: i32) -> Result<i32> {
    inflater_build(vm, o)?;
    let output = field_bytes(vm, o, "#output")?;
    let pos = int_field(vm, o, "#outPos", 0).max(0) as usize;
    if pos >= output.len() {
        return Ok(0);
    }
    let Some(buffer) = buffer else {
        vm.set(o, "#outPos", I((pos + 1) as i32))?;
        return Ok(i32::from(output[pos]));
    };
    let start = off.max(0) as usize;
    let count = (len.max(0) as usize).min(output.len() - pos);
    let mut elements = vm.obj(buffer)?.elements.clone();
    let mut written = 0usize;
    for index in 0..count {
        if start + index >= elements.len() {
            break;
        }
        elements[start + index] = I(i32::from(output[pos + index]));
        written += 1;
    }
    vm.obj_mut(buffer)?.elements = elements;
    vm.set(o, "#outPos", I((pos + written) as i32))?;
    Ok(written as i32)
}

fn deflate_into(vm: &mut Vm, o: Value, buffer: Option<Value>, off: i32, len: i32) -> Result<i32> {
    deflater_build(vm, o)?;
    let output = field_bytes(vm, o, "#compressed")?;
    let pos = int_field(vm, o, "#outPos", 0).max(0) as usize;
    if pos >= output.len() {
        return Ok(0);
    }
    let Some(buffer) = buffer else {
        vm.set(o, "#outPos", I((pos + 1) as i32))?;
        return Ok(i32::from(output[pos]));
    };
    let start = off.max(0) as usize;
    let count = (len.max(0) as usize).min(output.len() - pos);
    let mut elements = vm.obj(buffer)?.elements.clone();
    let mut written = 0usize;
    for index in 0..count {
        if start + index >= elements.len() {
            break;
        }
        elements[start + index] = I(i32::from(output[pos + index]));
        written += 1;
    }
    vm.obj_mut(buffer)?.elements = elements;
    vm.set(o, "#outPos", I((pos + written) as i32))?;
    Ok(written as i32)
}

fn zip_entry_new(vm: &mut Vm, name: &str) -> Result<Value> {
    let entry = vm.alloc(ZIP_ENTRY)?;
    let name_value = vm.string(name)?;
    vm.set(entry, "#name", name_value)?;
    vm.set(entry, "#method", I(0))?;
    vm.set(entry, "#size", J(0))?;
    vm.set(entry, "#compressedSize", J(0))?;
    vm.set(entry, "#crc", J(0))?;
    vm.set(entry, "#time", J(0))?;
    vm.set(entry, "#extra", Null)?;
    vm.set(entry, "#comment", Null)?;
    Ok(entry)
}

fn zip_entry_name(vm: &Vm, entry: Value) -> String {
    vm.obj(entry)
        .ok()
        .and_then(|o| o.get("#name"))
        .and_then(|v| vm.text(v).ok())
        .unwrap_or("")
        .to_owned()
}

fn zip_entry_set(vm: &mut Vm, entry: Value, name: &str, method: u16, crc: u32, comp: u32, size: u32, time: u16, date: u16, extra: &[u8], comment: &[u8]) -> Result<()> {
    let name_value = vm.string(name)?;
    vm.set(entry, "#name", name_value)?;
    vm.set(entry, "#method", I(i32::from(method)))?;
    vm.set(entry, "#crc", J(i64::from(crc)))?;
    vm.set(entry, "#compressedSize", J(i64::from(comp)))?;
    vm.set(entry, "#size", J(i64::from(size)))?;
    vm.set(entry, "#time", J(i64::from(time)))?;
    vm.set(entry, "#date", I(i32::from(date)))?;
    if !extra.is_empty() {
        let arr = byte_array(vm, extra)?;
        vm.set(entry, "#extra", arr)?;
    }
    if !comment.is_empty() {
        let arr = byte_array(vm, comment)?;
        vm.set(entry, "#comment", arr)?;
    }
    Ok(())
}

struct CentralEntry {
    name: String,
    method: u16,
    crc: u32,
    comp_size: u32,
    size: u32,
    local_offset: u32,
    time: u16,
    date: u16,
    extra: Vec<u8>,
    comment: Vec<u8>,
}

fn parse_central(data: &[u8]) -> Vec<CentralEntry> {
    let mut entries = Vec::new();
    let Some(eocd) = (0..data.len().saturating_sub(21)).rev().find(|&i| data[i..i + 4] == [0x50, 0x4B, 0x05, 0x06]) else {
        return entries;
    };
    let count = u16::from_le_bytes([data[eocd + 10], data[eocd + 11]]) as usize;
    let cd_offset = u32::from_le_bytes([data[eocd + 16], data[eocd + 17], data[eocd + 18], data[eocd + 19]]) as usize;
    let mut pos = cd_offset;
    for _ in 0..count.min(4096) {
        if pos + 46 > data.len() || data[pos..pos + 4] != [0x50, 0x4B, 0x01, 0x02] {
            break;
        }
        let flags = u16::from_le_bytes([data[pos + 8], data[pos + 9]]);
        let method = u16::from_le_bytes([data[pos + 10], data[pos + 11]]);
        let time = u16::from_le_bytes([data[pos + 12], data[pos + 13]]);
        let date = u16::from_le_bytes([data[pos + 14], data[pos + 15]]);
        let crc = u32::from_le_bytes([data[pos + 16], data[pos + 17], data[pos + 18], data[pos + 19]]);
        let comp_size = u32::from_le_bytes([data[pos + 20], data[pos + 21], data[pos + 22], data[pos + 23]]);
        let size = u32::from_le_bytes([data[pos + 24], data[pos + 25], data[pos + 26], data[pos + 27]]);
        let name_len = u16::from_le_bytes([data[pos + 28], data[pos + 29]]) as usize;
        let extra_len = u16::from_le_bytes([data[pos + 30], data[pos + 31]]) as usize;
        let comment_len = u16::from_le_bytes([data[pos + 32], data[pos + 33]]) as usize;
        let local_offset = u32::from_le_bytes([data[pos + 42], data[pos + 43], data[pos + 44], data[pos + 45]]);
        let name_start = pos + 46;
        let name_end = name_start.saturating_add(name_len);
        let extra_end = name_end.saturating_add(extra_len);
        let comment_end = extra_end.saturating_add(comment_len);
        if comment_end > data.len() {
            break;
        }
        let name = String::from_utf8_lossy(&data[name_start..name_end]).into_owned();
        let extra = data[name_end..extra_end].to_vec();
        let comment = data[extra_end..comment_end].to_vec();
        let _ = flags;
        entries.push(CentralEntry { name, method, crc, comp_size, size, local_offset, time, date, extra, comment });
        pos = comment_end;
    }
    entries
}

fn extract_entry(data: &[u8], central: &CentralEntry) -> Option<Vec<u8>> {
    let pos = central.local_offset as usize;
    if pos + 30 > data.len() || data[pos..pos + 4] != [0x50, 0x4B, 0x03, 0x04] {
        return None;
    }
    let name_len = u16::from_le_bytes([data[pos + 26], data[pos + 27]]) as usize;
    let extra_len = u16::from_le_bytes([data[pos + 28], data[pos + 29]]) as usize;
    let start = pos.checked_add(30)?.checked_add(name_len)?.checked_add(extra_len)?;
    let end = start.checked_add(central.comp_size as usize)?;
    if end > data.len() {
        return None;
    }
    let raw = &data[start..end];
    match central.method {
        0 => Some(raw.to_vec()),
        8 => inflate_raw(raw).ok(),
        _ => None,
    }
}

fn zip_file_bytes(vm: &mut Vm, source: Value) -> Result<Vec<u8>> {
    let kind = vm.kind(source)?.to_owned();
    let path = if kind == "java/io/File" {
        vm.obj(source)?
            .get("#path")
            .map(|v| vm.text(v).unwrap_or("").to_owned())
            .unwrap_or_default()
    } else {
        vm.text(source)?.to_owned()
    };
    vm.fs
        .read(&path)
        .map_err(|_| vm.exception("java/io/IOException"))?
        .ok_or_else(|| vm.exception("java/io/FileNotFoundException"))
}

fn zip_input_next(vm: &mut Vm, o: Value) -> Result<Value> {
    let data = field_bytes(vm, o, "#zipData")?;
    let mut pos = int_field(vm, o, "#zipPos", 0).max(0) as usize;
    let central = parse_central(&data);
    while pos + 30 <= data.len() {
        if data[pos..pos + 4] != [0x50, 0x4B, 0x03, 0x04] {
            pos += 1;
            continue;
        }
        let flags = u16::from_le_bytes([data[pos + 6], data[pos + 7]]);
        let method = u16::from_le_bytes([data[pos + 8], data[pos + 9]]);
        let time = u16::from_le_bytes([data[pos + 10], data[pos + 11]]);
        let date = u16::from_le_bytes([data[pos + 12], data[pos + 13]]);
        let local_crc = u32::from_le_bytes([data[pos + 14], data[pos + 15], data[pos + 16], data[pos + 17]]);
        let local_comp = u32::from_le_bytes([data[pos + 18], data[pos + 19], data[pos + 20], data[pos + 21]]);
        let local_size = u32::from_le_bytes([data[pos + 22], data[pos + 23], data[pos + 24], data[pos + 25]]);
        let name_len = u16::from_le_bytes([data[pos + 26], data[pos + 27]]) as usize;
        let extra_len = u16::from_le_bytes([data[pos + 28], data[pos + 29]]) as usize;
        let name_start = pos + 30;
        let name_end = name_start.saturating_add(name_len);
        let data_start = name_end.saturating_add(extra_len);
        if data_start > data.len() {
            break;
        }
        let name = String::from_utf8_lossy(&data[name_start..name_end]).into_owned();
        let central_entry = central.iter().find(|e| e.local_offset as usize == pos);
        let (method, crc, comp_size, size, time, date, extra, comment) = if let Some(c) = central_entry {
            (c.method, c.crc, c.comp_size, c.size, c.time, c.date, c.extra.clone(), c.comment.clone())
        } else {
            let comp = if flags & 8 == 0 { local_comp } else { 0 };
            let comp = if comp == 0 && method == 0 && flags & 8 == 0 {
                local_size
            } else {
                comp
            };
            (method, local_crc, comp, local_size, time, date, Vec::new(), Vec::new())
        };
        let comp_len = if comp_size == 0 && flags & 8 != 0 {
            let mut scan = data_start;
            let mut found = None;
            while scan + 4 <= data.len() {
                if data[scan..scan + 4] == [0x50, 0x4B, 0x03, 0x04] || data[scan..scan + 4] == [0x50, 0x4B, 0x01, 0x02] {
                    found = Some(scan);
                    break;
                }
                scan += 1;
            }
            found.unwrap_or(data.len()).saturating_sub(data_start)
        } else {
            comp_size as usize
        };
        let data_end = data_start.saturating_add(comp_len).min(data.len());
        let raw = &data[data_start..data_end];
        let decoded = match method {
            0 => raw.to_vec(),
            8 => inflate_raw(raw).map_err(|_| vm.exception("java/util/zip/ZipException"))?,
            _ => return Err(vm.exception("java/util/zip/ZipException")),
        };
        let entry = zip_entry_new(vm, &name)?;
        zip_entry_set(vm, entry, &name, method, crc, comp_size, size, time, date, &extra, &comment)?;
        vm.set(o, "#currentEntry", entry)?;
        set_field_bytes(vm, o, "#entryData", &decoded)?;
        vm.set(o, "#entryPos", I(0))?;
        let next = data_end;
        vm.set(o, "#zipPos", I(next as i32))?;
        return Ok(entry);
    }
    vm.set(o, "#zipPos", I(data.len() as i32))?;
    Ok(Null)
}

fn zip_output_finish(vm: &mut Vm, o: Value) -> Result<()> {
    if int_field(vm, o, "#finished", 0) != 0 {
        return Ok(());
    }
    let count = int_field(vm, o, "#count", 0).max(0) as usize;
    let mut out = Vec::new();
    let mut central = Vec::new();
    for index in 0..count {
        let entry = vm.obj(o)?.get(&format!("#entry/{index}")).unwrap_or(Null);
        let data = field_bytes(vm, o, &format!("#data/{index}"))?;
        let name = zip_entry_name(vm, entry);
        let name_bytes = name.as_bytes();
        let method = int_field(vm, entry, "#method", 0) as u16;
        let (method, payload) = if method == 8 {
            (8u16, deflate_stored(&data))
        } else {
            (0u16, data.clone())
        };
        let crc = crc32(&data);
        let size = data.len() as u32;
        let comp = payload.len() as u32;
        let time = long_field(vm, entry, "#time", 0) as u16;
        let date = int_field(vm, entry, "#date", 0) as u16;
        let extra = vm.obj(entry)?.get("#extra").filter(|v| *v != Null).map(|v| standard::bytes_of(vm, v)).transpose()?.unwrap_or_default();
        let comment = vm.obj(entry)?.get("#comment").filter(|v| *v != Null).map(|v| standard::bytes_of(vm, v)).transpose()?.unwrap_or_default();
        let local_offset = out.len() as u32;
        out.extend_from_slice(&[0x50, 0x4B, 0x03, 0x04]);
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0x0800u16.to_le_bytes());
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&time.to_le_bytes());
        out.extend_from_slice(&date.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&comp.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&(extra.len() as u16).to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&extra);
        out.extend_from_slice(&payload);
        central.push((name_bytes.to_vec(), method, time, date, crc, comp, size, extra, comment, local_offset));
    }
    let cd_offset = out.len() as u32;
    for (name, method, time, date, crc, comp, size, extra, comment, local_offset) in &central {
        out.extend_from_slice(&[0x50, 0x4B, 0x01, 0x02]);
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0x0800u16.to_le_bytes());
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&time.to_le_bytes());
        out.extend_from_slice(&date.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&comp.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&(extra.len() as u16).to_le_bytes());
        out.extend_from_slice(&(comment.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&local_offset.to_le_bytes());
        out.extend_from_slice(name);
        out.extend_from_slice(extra);
        out.extend_from_slice(comment);
    }
    let cd_size = out.len() as u32 - cd_offset;
    let count = central.len() as u16;
    out.extend_from_slice(&[0x50, 0x4B, 0x05, 0x06]);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    if let Some(target) = vm.obj(o)?.get("#out") {
        if target != Null {
            standard::stream_write(vm, target, &out)?;
        }
    }
    vm.set(o, "#finished", I(1))?;
    Ok(())
}

pub fn call(
    vm: &mut Vm,
    _h: &mut dyn Bindings,
    m: &Method,
    receiver: Option<Value>,
    a: &[Value],
) -> Result<Option<Value>> {
    let o = receiver.unwrap_or(Null);
    let owner = m.owner.as_str();
    let n = m.name.as_str();
    let d = m.desc.as_str();
    let class = if o == Null {
        owner.to_owned()
    } else {
        vm.kind(o).unwrap_or(owner).to_owned()
    };
    let c = class.as_str();
    let v = match (c, n, a) {
        (DEFLATER, "<init>", []) => {
            vm.set(o, "#level", I(-1))?;
            vm.set(o, "#nowrap", I(0))?;
            vm.set(o, "#built", I(0))?;
            vm.set(o, "#finishRequested", I(0))?;
            vm.set(o, "#outPos", I(0))?;
            set_field_bytes(vm, o, "#input", &[])?;
            set_field_bytes(vm, o, "#compressed", &[])?;
            Void
        }
        (DEFLATER, "<init>", [I(level)]) => {
            vm.set(o, "#level", I(*level))?;
            vm.set(o, "#nowrap", I(0))?;
            vm.set(o, "#built", I(0))?;
            vm.set(o, "#finishRequested", I(0))?;
            vm.set(o, "#outPos", I(0))?;
            set_field_bytes(vm, o, "#input", &[])?;
            set_field_bytes(vm, o, "#compressed", &[])?;
            Void
        }
        (DEFLATER, "<init>", [I(level), nowrap]) => {
            vm.set(o, "#level", I(*level))?;
            vm.set(o, "#nowrap", I(nowrap.boolean()? as i32))?;
            vm.set(o, "#built", I(0))?;
            vm.set(o, "#finishRequested", I(0))?;
            vm.set(o, "#outPos", I(0))?;
            set_field_bytes(vm, o, "#input", &[])?;
            set_field_bytes(vm, o, "#compressed", &[])?;
            Void
        }
        (DEFLATER, "setInput", [input]) => {
            let data = bytes(vm, *input)?;
            set_field_bytes(vm, o, "#input", &data)?;
            vm.set(o, "#built", I(0))?;
            vm.set(o, "#outPos", I(0))?;
            Void
        }
        (DEFLATER, "setInput", [input, I(off), I(len)]) => {
            let data = bytes(vm, *input)?;
            let start = (*off).max(0) as usize;
            let end = start.saturating_add((*len).max(0) as usize).min(data.len());
            set_field_bytes(vm, o, "#input", data.get(start..end).unwrap_or(&[]))?;
            vm.set(o, "#built", I(0))?;
            vm.set(o, "#outPos", I(0))?;
            Void
        }
        (DEFLATER, "setLevel" | "setStrategy", [I(_)]) => Void,
        (DEFLATER, "setDictionary", [_]) => Void,
        (DEFLATER, "finish", []) => {
            vm.set(o, "#finishRequested", I(1))?;
            Void
        }
        (DEFLATER, "finished", []) => {
            let built = int_field(vm, o, "#built", 0) != 0;
            let output = field_bytes(vm, o, "#compressed")?;
            let pos = int_field(vm, o, "#outPos", 0).max(0) as usize;
            I((built && pos >= output.len() && int_field(vm, o, "#finishRequested", 0) != 0) as i32)
        }
        (DEFLATER, "needsInput", []) => I(field_bytes(vm, o, "#input")?.is_empty() as i32),
        (DEFLATER, "getAdler", []) => I(adler32(&field_bytes(vm, o, "#input")?) as i32),
        (DEFLATER, "getTotalIn", []) => I(field_bytes(vm, o, "#input")?.len() as i32),
        (DEFLATER, "getTotalOut", []) => I(int_field(vm, o, "#outPos", 0)),
        (DEFLATER, "getBytesRead", []) => J(field_bytes(vm, o, "#input")?.len() as i64),
        (DEFLATER, "getBytesWritten", []) => J(int_field(vm, o, "#outPos", 0) as i64),
        (DEFLATER, "deflate", [buffer]) => {
            let len = vm.obj(*buffer)?.elements.len() as i32;
            I(deflate_into(vm, o, Some(*buffer), 0, len)?)
        }
        (DEFLATER, "deflate", [buffer, I(off), I(len)]) => I(deflate_into(vm, o, Some(*buffer), *off, *len)?),
        (DEFLATER, "deflate", [buffer, I(off), I(len), _]) => I(deflate_into(vm, o, Some(*buffer), *off, *len)?),
        (DEFLATER, "reset", []) => {
            vm.set(o, "#built", I(0))?;
            vm.set(o, "#outPos", I(0))?;
            vm.set(o, "#finishRequested", I(0))?;
            set_field_bytes(vm, o, "#input", &[])?;
            set_field_bytes(vm, o, "#compressed", &[])?;
            Void
        }
        (DEFLATER, "end", []) => {
            vm.set(o, "#built", I(0))?;
            set_field_bytes(vm, o, "#input", &[])?;
            set_field_bytes(vm, o, "#compressed", &[])?;
            Void
        }
        (INFLATER, "<init>", []) => {
            vm.set(o, "#nowrap", I(0))?;
            vm.set(o, "#built", I(0))?;
            vm.set(o, "#outPos", I(0))?;
            vm.set(o, "#inPos", I(0))?;
            set_field_bytes(vm, o, "#input", &[])?;
            set_field_bytes(vm, o, "#output", &[])?;
            Void
        }
        (INFLATER, "<init>", [nowrap]) => {
            vm.set(o, "#nowrap", I(nowrap.boolean()? as i32))?;
            vm.set(o, "#built", I(0))?;
            vm.set(o, "#outPos", I(0))?;
            vm.set(o, "#inPos", I(0))?;
            set_field_bytes(vm, o, "#input", &[])?;
            set_field_bytes(vm, o, "#output", &[])?;
            Void
        }
        (INFLATER, "setInput", [input]) => {
            let data = bytes(vm, *input)?;
            set_field_bytes(vm, o, "#input", &data)?;
            vm.set(o, "#built", I(0))?;
            vm.set(o, "#outPos", I(0))?;
            vm.set(o, "#inPos", I(0))?;
            Void
        }
        (INFLATER, "setInput", [input, I(off), I(len)]) => {
            let data = bytes(vm, *input)?;
            let start = (*off).max(0) as usize;
            let end = start.saturating_add((*len).max(0) as usize).min(data.len());
            set_field_bytes(vm, o, "#input", data.get(start..end).unwrap_or(&[]))?;
            vm.set(o, "#built", I(0))?;
            vm.set(o, "#outPos", I(0))?;
            vm.set(o, "#inPos", I(0))?;
            Void
        }
        (INFLATER, "setDictionary", [_]) => Void,
        (INFLATER, "inflate", [buffer]) => {
            let len = vm.obj(*buffer)?.elements.len() as i32;
            I(inflate_into(vm, o, Some(*buffer), 0, len)?)
        }
        (INFLATER, "inflate", [buffer, I(off), I(len)]) => I(inflate_into(vm, o, Some(*buffer), *off, *len)?),
        (INFLATER, "finished", []) => {
            let built = int_field(vm, o, "#built", 0) != 0;
            let output = field_bytes(vm, o, "#output")?;
            let pos = int_field(vm, o, "#outPos", 0).max(0) as usize;
            I((built && pos >= output.len()) as i32)
        }
        (INFLATER, "needsInput", []) => I(field_bytes(vm, o, "#input")?.is_empty() as i32),
        (INFLATER, "getRemaining", []) => {
            let input = field_bytes(vm, o, "#input")?;
            let pos = int_field(vm, o, "#inPos", 0).max(0) as usize;
            I(input.len().saturating_sub(pos) as i32)
        }
        (INFLATER, "getTotalIn", []) => I(int_field(vm, o, "#inPos", 0)),
        (INFLATER, "getTotalOut", []) => I(int_field(vm, o, "#outPos", 0)),
        (INFLATER, "getAdler", []) => I(adler32(&field_bytes(vm, o, "#output")?) as i32),
        (INFLATER, "reset", []) => {
            vm.set(o, "#built", I(0))?;
            vm.set(o, "#outPos", I(0))?;
            vm.set(o, "#inPos", I(0))?;
            set_field_bytes(vm, o, "#input", &[])?;
            set_field_bytes(vm, o, "#output", &[])?;
            Void
        }
        (INFLATER, "end", []) => {
            vm.set(o, "#built", I(0))?;
            set_field_bytes(vm, o, "#input", &[])?;
            set_field_bytes(vm, o, "#output", &[])?;
            Void
        }
        (GZIP_IN, "<init>", [input]) | (GZIP_IN, "<init>", [input, I(_)]) => {
            let raw = standard::stream_read_all(vm, *input)?;
            let data = bytes(vm, raw)?;
            let decoded = inflate_gzip(&data).map_err(|_| vm.exception("java/io/IOException"))?;
            vm.obj_mut(o)?.bytes = decoded;
            vm.set(o, "#pos", I(0))?;
            Void
        }
        (GZIP_IN, "read", []) => I(standard::stream_read(vm, o, None, 0, 0)?),
        (GZIP_IN, "read", [buffer]) => {
            let len = vm.obj(*buffer)?.elements.len() as i32;
            I(standard::stream_read(vm, o, Some(*buffer), 0, len)?)
        }
        (GZIP_IN, "read", [buffer, I(off), I(len)]) => I(standard::stream_read(vm, o, Some(*buffer), *off, *len)?),
        (GZIP_IN, "readAllBytes", []) => standard::stream_read_all(vm, o)?,
        (GZIP_IN, "available", []) => {
            let data = vm.obj(o)?.bytes.len();
            let pos = int_field(vm, o, "#pos", 0).max(0) as usize;
            I(data.saturating_sub(pos) as i32)
        }
        (GZIP_IN, "close", []) => Void,
        (GZIP_IN, "skip", [J(count)]) => {
            let data = vm.obj(o)?.bytes.len();
            let pos = int_field(vm, o, "#pos", 0).max(0) as usize;
            let next = pos.saturating_add((*count).max(0) as usize).min(data);
            vm.set(o, "#pos", I(next as i32))?;
            J((next - pos) as i64)
        }
        (GZIP_IN, "transferTo", [out]) => {
            let data = standard::stream_read_all(vm, o)?;
            let raw = bytes(vm, data)?;
            standard::stream_write(vm, *out, &raw)?;
            J(raw.len() as i64)
        }
        (GZIP_OUT, "<init>", [out]) | (GZIP_OUT, "<init>", [out, I(_)]) => {
            vm.set(o, "#out", *out)?;
            vm.set(o, "#finished", I(0))?;
            vm.obj_mut(o)?.bytes.clear();
            Void
        }
        (GZIP_OUT, "write", [I(value)]) => {
            vm.obj_mut(o)?.bytes.push(*value as u8);
            Void
        }
        (GZIP_OUT, "write", [data]) => {
            let raw = bytes(vm, *data)?;
            vm.obj_mut(o)?.bytes.extend_from_slice(&raw);
            Void
        }
        (GZIP_OUT, "write", [data, I(off), I(len)]) => {
            let raw = bytes(vm, *data)?;
            let start = (*off).max(0) as usize;
            let end = start.saturating_add((*len).max(0) as usize).min(raw.len());
            vm.obj_mut(o)?.bytes.extend_from_slice(raw.get(start..end).unwrap_or(&[]));
            Void
        }
        (GZIP_OUT, "finish", []) => {
            if int_field(vm, o, "#finished", 0) == 0 {
                let data = vm.obj(o)?.bytes.clone();
                let compressed = gzip_compress(&data);
                if let Some(target) = vm.obj(o)?.get("#out") {
                    if target != Null {
                        standard::stream_write(vm, target, &compressed)?;
                    }
                }
                vm.set(o, "#finished", I(1))?;
            }
            Void
        }
        (GZIP_OUT, "flush", []) => {
            if let Some(target) = vm.obj(o)?.get("#out") {
                if target != Null {
                    standard::stream_flush(vm, target)?;
                }
            }
            Void
        }
        (GZIP_OUT, "close", []) => {
            if int_field(vm, o, "#finished", 0) == 0 {
                let data = vm.obj(o)?.bytes.clone();
                let compressed = gzip_compress(&data);
                if let Some(target) = vm.obj(o)?.get("#out") {
                    if target != Null {
                        standard::stream_write(vm, target, &compressed)?;
                    }
                }
                vm.set(o, "#finished", I(1))?;
            }
            if let Some(target) = vm.obj(o)?.get("#out") {
                if target != Null {
                    standard::stream_flush(vm, target)?;
                }
            }
            Void
        }
        (ZIP_ENTRY, "<init>", [name]) if vm.kind(*name).ok() == Some("java/lang/String") => {
            let name = text(vm, *name)?;
            let entry = zip_entry_new(vm, &name)?;
            for (k, v) in vm.obj(entry)?.fields.clone() {
                vm.set(o, &k, v)?;
            }
            Void
        }
        (ZIP_ENTRY, "<init>", [other]) => {
            for (k, v) in vm.obj(*other)?.fields.clone() {
                vm.set(o, &k, v)?;
            }
            Void
        }
        (ZIP_ENTRY, "getName", []) => vm.obj(o)?.get("#name").unwrap_or(Null),
        (ZIP_ENTRY, "setName", [name]) => {
            let name = text(vm, *name)?;
            let value = vm.string(&name)?;
            vm.set(o, "#name", value)?;
            Void
        }
        (ZIP_ENTRY, "getSize", []) => vm.obj(o)?.get("#size").unwrap_or(J(0)),
        (ZIP_ENTRY, "setSize", [J(size)]) => {
            vm.set(o, "#size", J(*size))?;
            Void
        }
        (ZIP_ENTRY, "getCompressedSize", []) => vm.obj(o)?.get("#compressedSize").unwrap_or(J(0)),
        (ZIP_ENTRY, "setCompressedSize", [J(size)]) => {
            vm.set(o, "#compressedSize", J(*size))?;
            Void
        }
        (ZIP_ENTRY, "getCrc", []) => vm.obj(o)?.get("#crc").unwrap_or(J(0)),
        (ZIP_ENTRY, "setCrc", [J(crc)]) => {
            vm.set(o, "#crc", J(*crc))?;
            Void
        }
        (ZIP_ENTRY, "getTime", []) => vm.obj(o)?.get("#time").unwrap_or(J(0)),
        (ZIP_ENTRY, "setTime", [J(time)]) => {
            vm.set(o, "#time", J(*time))?;
            Void
        }
        (ZIP_ENTRY, "getMethod", []) => vm.obj(o)?.get("#method").unwrap_or(I(0)),
        (ZIP_ENTRY, "setMethod", [I(method)]) => {
            vm.set(o, "#method", I(*method))?;
            Void
        }
        (ZIP_ENTRY, "getExtra", []) => vm.obj(o)?.get("#extra").unwrap_or(Null),
        (ZIP_ENTRY, "setExtra", [extra]) => {
            if *extra == Null {
                vm.set(o, "#extra", Null)?;
            } else {
                let data = bytes(vm, *extra)?;
                let arr = byte_array(vm, &data)?;
                vm.set(o, "#extra", arr)?;
            }
            Void
        }
        (ZIP_ENTRY, "getComment", []) => vm.obj(o)?.get("#comment").unwrap_or(Null),
        (ZIP_ENTRY, "setComment", [comment]) => {
            if *comment == Null {
                vm.set(o, "#comment", Null)?;
            } else {
                let text = text(vm, *comment)?;
                let value = vm.string(&text)?;
                vm.set(o, "#comment", value)?;
            }
            Void
        }
        (ZIP_ENTRY, "isDirectory", []) => I(zip_entry_name(vm, o).ends_with('/') as i32),
        (ZIP_ENTRY, "toString", []) => {
            let name = zip_entry_name(vm, o);
            vm.string(&name)?
        }
        (ZIP_ENTRY, "clone", []) => {
            let entry = vm.alloc(ZIP_ENTRY)?;
            for (k, v) in vm.obj(o)?.fields.clone() {
                vm.set(entry, &k, v)?;
            }
            entry
        }
        (ZIP_IN, "<init>", [input]) => {
            let raw = standard::stream_read_all(vm, *input)?;
            let data = bytes(vm, raw)?;
            set_field_bytes(vm, o, "#zipData", &data)?;
            vm.set(o, "#zipPos", I(0))?;
            vm.set(o, "#entryPos", I(0))?;
            set_field_bytes(vm, o, "#entryData", &[])?;
            vm.set(o, "#currentEntry", Null)?;
            Void
        }
        (ZIP_IN, "getNextEntry", []) => zip_input_next(vm, o)?,
        (ZIP_IN, "getEntry", []) => vm.obj(o)?.get("#currentEntry").unwrap_or(Null),
        (ZIP_IN, "read", []) => {
            let data = field_bytes(vm, o, "#entryData")?;
            let pos = int_field(vm, o, "#entryPos", 0).max(0) as usize;
            if pos >= data.len() {
                I(-1)
            } else {
                vm.set(o, "#entryPos", I((pos + 1) as i32))?;
                I(i32::from(data[pos]))
            }
        }
        (ZIP_IN, "read", [buffer]) => {
            let len = vm.obj(*buffer)?.elements.len() as i32;
            zip_input_read(vm, o, Some(*buffer), 0, len)?
        }
        (ZIP_IN, "read", [buffer, I(off), I(len)]) => zip_input_read(vm, o, Some(*buffer), *off, *len)?,
        (ZIP_IN, "closeEntry", []) => {
            vm.set(o, "#currentEntry", Null)?;
            set_field_bytes(vm, o, "#entryData", &[])?;
            vm.set(o, "#entryPos", I(0))?;
            Void
        }
        (ZIP_IN, "available", []) => {
            let data = field_bytes(vm, o, "#entryData")?;
            let pos = int_field(vm, o, "#entryPos", 0).max(0) as usize;
            I(data.len().saturating_sub(pos) as i32)
        }
        (ZIP_IN, "close", []) => {
            vm.set(o, "#currentEntry", Null)?;
            set_field_bytes(vm, o, "#entryData", &[])?;
            Void
        }
        (ZIP_OUT, "<init>", [out]) | (ZIP_OUT, "<init>", [out, I(_)]) => {
            vm.set(o, "#out", *out)?;
            vm.set(o, "#count", I(0))?;
            vm.set(o, "#finished", I(0))?;
            vm.set(o, "#current", Null)?;
            vm.obj_mut(o)?.bytes.clear();
            Void
        }
        (ZIP_OUT, "putNextEntry", [entry]) => {
            if vm.obj(o)?.get("#current").is_some_and(|v| v != Null) {
                zip_output_close_entry(vm, o)?;
            }
            vm.set(o, "#current", *entry)?;
            vm.obj_mut(o)?.bytes.clear();
            Void
        }
        (ZIP_OUT, "write", [I(value)]) => {
            vm.obj_mut(o)?.bytes.push(*value as u8);
            Void
        }
        (ZIP_OUT, "write", [data]) => {
            let raw = bytes(vm, *data)?;
            vm.obj_mut(o)?.bytes.extend_from_slice(&raw);
            Void
        }
        (ZIP_OUT, "write", [data, I(off), I(len)]) => {
            let raw = bytes(vm, *data)?;
            let start = (*off).max(0) as usize;
            let end = start.saturating_add((*len).max(0) as usize).min(raw.len());
            vm.obj_mut(o)?.bytes.extend_from_slice(raw.get(start..end).unwrap_or(&[]));
            Void
        }
        (ZIP_OUT, "closeEntry", []) => {
            zip_output_close_entry(vm, o)?;
            Void
        }
        (ZIP_OUT, "finish", []) => {
            zip_output_finish(vm, o)?;
            Void
        }
        (ZIP_OUT, "flush", []) => {
            if let Some(target) = vm.obj(o)?.get("#out") {
                if target != Null {
                    standard::stream_flush(vm, target)?;
                }
            }
            Void
        }
        (ZIP_OUT, "close", []) => {
            if vm.obj(o)?.get("#current").is_some_and(|v| v != Null) {
                zip_output_close_entry(vm, o)?;
            }
            zip_output_finish(vm, o)?;
            if let Some(target) = vm.obj(o)?.get("#out") {
                if target != Null {
                    standard::stream_flush(vm, target)?;
                }
            }
            Void
        }
        (ZIP_OUT, "setComment" | "setLevel" | "setMethod", _) => Void,
        (ZIP_FILE, "<init>", [source]) | (ZIP_FILE, "<init>", [source, _]) => {
            let data = zip_file_bytes(vm, *source)?;
            set_field_bytes(vm, o, "#zipData", &data)?;
            let central = parse_central(&data);
            let mut entries = Vec::new();
            for item in &central {
                let entry = zip_entry_new(vm, &item.name)?;
                zip_entry_set(vm, entry, &item.name, item.method, item.crc, item.comp_size, item.size, item.time, item.date, &item.extra, &item.comment)?;
                vm.set(entry, "#localOffset", J(i64::from(item.local_offset)))?;
                entries.push(entry);
            }
            let list = vm.sequence("java/util/ArrayList", &entries)?;
            vm.set(o, "#entries", list)?;
            vm.set(o, "#name", *source)?;
            Void
        }
        (ZIP_FILE, "getEntry", [name]) => {
            let name = text(vm, *name)?;
            let entries = vm.obj(o)?.get("#entries").unwrap_or(Null);
            let mut found = Null;
            if entries != Null {
                for entry in vm.obj(entries)?.elements.clone() {
                    if zip_entry_name(vm, entry) == name {
                        found = entry;
                        break;
                    }
                }
            }
            found
        }
        (ZIP_FILE, "getInputStream", [entry]) => {
            let data = field_bytes(vm, o, "#zipData")?;
            let central = parse_central(&data);
            let name = zip_entry_name(vm, *entry);
            let decoded = central
                .iter()
                .find(|e| e.name == name)
                .and_then(|e| extract_entry(&data, e))
                .ok_or_else(|| vm.exception("java/util/zip/ZipException"))?;
            let stream = vm.alloc(BYTE_ARRAY_IN)?;
            vm.obj_mut(stream)?.bytes = decoded;
            vm.set(stream, "#pos", I(0))?;
            stream
        }
        (ZIP_FILE, "entries", []) => {
            let entries = vm.obj(o)?.get("#entries").unwrap_or(Null);
            let list = if entries == Null {
                vm.sequence("java/util/ArrayList", &[])?
            } else {
                entries
            };
            let enumeration = vm.alloc(ENUMERATION)?;
            vm.set(enumeration, "#items", list)?;
            vm.set(enumeration, "#index", I(0))?;
            enumeration
        }
        (ZIP_FILE, "size", []) => {
            let entries = vm.obj(o)?.get("#entries").unwrap_or(Null);
            I(if entries == Null { 0 } else { vm.obj(entries)?.elements.len() as i32 })
        }
        (ZIP_FILE, "getName", []) => vm.obj(o)?.get("#name").unwrap_or(Null),
        (ZIP_FILE, "close", []) => Void,
        (ENUMERATION, "hasMoreElements", []) if vm.obj(o)?.get("#items").is_some() => {
            let items = vm.obj(o)?.get("#items").unwrap_or(Null);
            let index = int_field(vm, o, "#index", 0).max(0) as usize;
            I((items != Null && index < vm.obj(items)?.elements.len()) as i32)
        }
        (ENUMERATION, "nextElement", []) if vm.obj(o)?.get("#items").is_some() => {
            let items = vm.obj(o)?.get("#items").unwrap_or(Null);
            let index = int_field(vm, o, "#index", 0).max(0) as usize;
            let value = if items != Null {
                vm.obj(items)?.elements.get(index).copied().unwrap_or(Null)
            } else {
                Null
            };
            vm.set(o, "#index", I((index + 1) as i32))?;
            value
        }
        _ => return Ok(None),
    };
    let _ = d;
    Ok(Some(v))
}

fn zip_input_read(vm: &mut Vm, o: Value, buffer: Option<Value>, off: i32, len: i32) -> Result<Value> {
    let data = field_bytes(vm, o, "#entryData")?;
    let pos = int_field(vm, o, "#entryPos", 0).max(0) as usize;
    if pos >= data.len() {
        return Ok(I(-1));
    }
    let Some(buffer) = buffer else {
        vm.set(o, "#entryPos", I((pos + 1) as i32))?;
        return Ok(I(i32::from(data[pos])));
    };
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
    vm.set(o, "#entryPos", I((pos + written) as i32))?;
    Ok(I(written as i32))
}

fn zip_output_close_entry(vm: &mut Vm, o: Value) -> Result<()> {
    let entry = vm.obj(o)?.get("#current").unwrap_or(Null);
    if entry == Null {
        return Ok(());
    }
    let data = vm.obj(o)?.bytes.clone();
    let method = int_field(vm, entry, "#method", 0) as u16;
    let (method, payload) = if method == 8 {
        (8u16, deflate_stored(&data))
    } else {
        (0u16, data.clone())
    };
    let crc = crc32(&data);
    vm.set(entry, "#method", I(i32::from(method)))?;
    vm.set(entry, "#crc", J(i64::from(crc)))?;
    vm.set(entry, "#size", J(data.len() as i64))?;
    vm.set(entry, "#compressedSize", J(payload.len() as i64))?;
    let count = int_field(vm, o, "#count", 0).max(0) as usize;
    vm.set(o, &format!("#entry/{count}"), entry)?;
    set_field_bytes(vm, o, &format!("#data/{count}"), &data)?;
    vm.set(o, "#count", I((count + 1) as i32))?;
    vm.set(o, "#current", Null)?;
    vm.obj_mut(o)?.bytes.clear();
    Ok(())
}
