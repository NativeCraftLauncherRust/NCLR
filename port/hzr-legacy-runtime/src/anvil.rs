//! 1.12.2 Anvil region (.mca) chunk serialization and deserialization.
//!
//! Region files hold up to 32x32 chunks in `.mca` files named `r.<rx>.<rz>.mca`.
//! Each file starts with 8 KiB of headers (4-byte location + 4-byte timestamp
//! per chunk), followed by 4 KiB-aligned chunk records containing a 4-byte
//! length, a compression byte and zlib-compressed chunk NBT (root "Level").

use crate::nbt::{self, Tag};
use crate::world::{Chunk, ChunkPos, ChunkSection, SECTION_COUNT, SECTION_VOLUME};
use crate::registry::BlockStateId;
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::Path;

pub const SECTOR_BYTES: usize = 4096;
pub const HEADER_BYTES: usize = SECTOR_BYTES * 2;

fn nibbles_to_bytes(nibbles: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; (nibbles.len() + 1) / 2];
    for (i, value) in nibbles.iter().enumerate() {
        let v = value & 0x0F;
        if i % 2 == 0 {
            out[i / 2] |= v;
        } else {
            out[i / 2] |= v << 4;
        }
    }
    out
}

fn bytes_to_nibbles(bytes: &[u8], len: usize) -> Vec<u8> {
    let mut out = vec![0u8; len];
    for i in 0..len {
        let byte = bytes.get(i / 2).copied().unwrap_or(0);
        out[i] = if i % 2 == 0 { byte & 0x0F } else { (byte >> 4) & 0x0F };
    }
    out
}

fn section_to_nbt(section: &ChunkSection, y: usize) -> Tag {
    let mut compound = Tag::compound();
    compound.insert("Y", Tag::Byte(y as i8));
    let mut blocks = Vec::with_capacity(SECTION_VOLUME);
    let mut data = Vec::with_capacity(SECTION_VOLUME);
    for raw in &section.states {
        let state = BlockStateId(*raw);
        blocks.push((state.block_id() & 0xFF) as u8);
        data.push(state.meta() & 0x0F);
    }
    compound.insert("Blocks", Tag::ByteArray(blocks));
    compound.insert("Data", Tag::ByteArray(nibbles_to_bytes(&data)));
    compound.insert("BlockLight", Tag::ByteArray(nibbles_to_bytes(&section.block_light)));
    compound.insert("SkyLight", Tag::ByteArray(nibbles_to_bytes(&section.sky_light)));
    compound
}

fn section_from_nbt(tag: &Tag) -> Option<(usize, ChunkSection)> {
    let y = tag.get("Y")?.as_i32()?;
    if !(0..SECTION_COUNT as i32).contains(&y) {
        return None;
    }
    let blocks = match tag.get("Blocks")? {
        Tag::ByteArray(b) => b,
        _ => return None,
    };
    let data_bytes = match tag.get("Data") {
        Some(Tag::ByteArray(b)) => b.clone(),
        _ => vec![0u8; SECTION_VOLUME / 2],
    };
    let block_light_bytes = match tag.get("BlockLight") {
        Some(Tag::ByteArray(b)) => b.clone(),
        _ => vec![0u8; SECTION_VOLUME / 2],
    };
    let sky_light_bytes = match tag.get("SkyLight") {
        Some(Tag::ByteArray(b)) => b.clone(),
        _ => vec![0u8; SECTION_VOLUME / 2],
    };
    let data = bytes_to_nibbles(&data_bytes, SECTION_VOLUME);
    let mut section = ChunkSection::new();
    section.block_light = bytes_to_nibbles(&block_light_bytes, SECTION_VOLUME);
    section.sky_light = bytes_to_nibbles(&sky_light_bytes, SECTION_VOLUME);
    let mut non_air = 0u16;
    for i in 0..SECTION_VOLUME {
        let block_id = blocks.get(i).copied().unwrap_or(0) as u16;
        let meta = data[i] & 0x0F;
        let raw = block_id | ((meta as u16) << 12);
        section.states[i] = raw;
        if block_id != 0 {
            non_air += 1;
        }
    }
    section.non_air = non_air;
    Some((y as usize, section))
}

/// Build the 1.12.2 chunk NBT root (`Level` compound) without tile entities.
pub fn chunk_to_nbt(chunk: &Chunk) -> Tag {
    chunk_to_nbt_with_tiles(chunk, Vec::new())
}

/// Build the 1.12.2 chunk NBT root with canonical `Level.TileEntities`
/// compounds (chests, furnaces, signs) attached to this chunk.
pub fn chunk_to_nbt_with_tiles(chunk: &Chunk, tile_entities: Vec<Tag>) -> Tag {
    let mut level = Tag::compound();
    level.insert("xPos", Tag::Int(chunk.pos.x));
    level.insert("zPos", Tag::Int(chunk.pos.z));
    level.insert("LastUpdate", Tag::Long(0));
    level.insert("TerrainPopulated", Tag::Byte(1));
    level.insert("LightPopulated", Tag::Byte(0));
    level.insert("Biomes", Tag::ByteArray(chunk.biomes.clone()));
    let heightmap: Vec<i32> = chunk
        .heightmap
        .iter()
        .map(|h| if *h == 0 { 0 } else { *h as i32 })
        .collect();
    level.insert("HeightMap", Tag::IntArray(heightmap));
    let mut sections = Vec::new();
    for (y, section) in chunk.sections.iter().enumerate() {
        if section.non_air > 0 {
            sections.push(section_to_nbt(section, y));
        }
    }
    level.insert("Sections", Tag::List(sections));
    level.insert("Entities", Tag::List(Vec::new()));
    level.insert("TileEntities", Tag::List(tile_entities));
    level.insert("TileTicks", Tag::List(Vec::new()));
    let mut root = Tag::compound();
    root.insert("Level", level);
    root
}

/// Parse a chunk NBT root (`Level` compound) into a `Chunk`.
pub fn chunk_from_nbt(root: &Tag) -> Result<Chunk, String> {
    let level = root.get("Level").ok_or("chunk NBT missing Level")?;
    let x = level.get("xPos").and_then(|t| t.as_i32()).ok_or("chunk missing xPos")?;
    let z = level.get("zPos").and_then(|t| t.as_i32()).ok_or("chunk missing zPos")?;
    let mut chunk = Chunk::new(ChunkPos::new(x, z));
    if let Some(Tag::ByteArray(biomes)) = level.get("Biomes") {
        let len = biomes.len().min(chunk.biomes.len());
        chunk.biomes[..len].copy_from_slice(&biomes[..len]);
    }
    if let Some(Tag::IntArray(heights)) = level.get("HeightMap") {
        let len = heights.len().min(chunk.heightmap.len());
        for i in 0..len {
            chunk.heightmap[i] = heights[i].clamp(0, 256) as u16;
        }
    }
    if let Some(sections) = level.get("Sections").and_then(|t| t.as_list()) {
        for section_tag in sections {
            if let Some((y, section)) = section_from_nbt(section_tag) {
                chunk.sections[y] = section;
            }
        }
    }
    Ok(chunk)
}

pub fn chunk_nbt_bytes(chunk: &Chunk) -> Result<Vec<u8>, String> {
    chunk_nbt_bytes_with_tiles(chunk, Vec::new())
}

pub fn chunk_nbt_bytes_with_tiles(chunk: &Chunk, tile_entities: Vec<Tag>) -> Result<Vec<u8>, String> {
    let root = chunk_to_nbt_with_tiles(chunk, tile_entities);
    let raw = nbt::write_root("", &root);
    zlib_compress(&raw)
}

pub fn chunk_from_nbt_bytes(data: &[u8]) -> Result<Chunk, String> {
    let (_, root) = nbt::read_root(data)?;
    chunk_from_nbt(&root)
}

pub fn zlib_compress(data: &[u8]) -> Result<Vec<u8>, String> {
    use flate2::write::ZlibEncoder;
    use flate2::Compression;
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data).map_err(|e| format!("zlib compress: {e}"))?;
    encoder.finish().map_err(|e| format!("zlib finish: {e}"))
}

pub fn zlib_decompress(data: &[u8]) -> Result<Vec<u8>, String> {
    use flate2::read::ZlibDecoder;
    use std::io::Read;
    let mut decoder = ZlibDecoder::new(data);
    let mut out = Vec::new();
    decoder.read_to_end(&mut out).map_err(|e| format!("zlib decompress: {e}"))?;
    Ok(out)
}

/// Region file coordinates for a chunk.
pub fn region_coords(chunk: ChunkPos) -> (i32, i32) {
    (chunk.x >> 5, chunk.z >> 5)
}

/// Write all given chunks into `region_dir`, one `.mca` per 32x32 region.
/// Returns the number of chunks written.
pub fn save_world_chunks(region_dir: &Path, chunks: &HashMap<ChunkPos, Chunk>) -> Result<usize, String> {
    save_world_chunks_with_tiles(region_dir, chunks, &HashMap::new())
}

/// Write chunks plus their per-chunk tile entity NBT lists into `region_dir`.
pub fn save_world_chunks_with_tiles(
    region_dir: &Path,
    chunks: &HashMap<ChunkPos, Chunk>,
    tiles: &HashMap<ChunkPos, Vec<Tag>>,
) -> Result<usize, String> {
    fs::create_dir_all(region_dir).map_err(|e| format!("create region dir: {e}"))?;
    let mut regions: HashMap<(i32, i32), HashMap<ChunkPos, &Chunk>> = HashMap::new();
    for (pos, chunk) in chunks {
        regions.entry(region_coords(*pos)).or_default().insert(*pos, chunk);
    }
    let mut count = 0;
    for ((rx, rz), region_chunks) in regions {
        let bytes = build_region_file_with_tiles(&region_chunks, tiles)?;
        let path = region_dir.join(format!("r.{rx}.{rz}.mca"));
        fs::write(&path, &bytes).map_err(|e| format!("write {}: {e}", path.display()))?;
        count += region_chunks.len();
    }
    Ok(count)
}

/// Assemble a complete region file from chunks belonging to one region.
pub fn build_region_file(chunks: &HashMap<ChunkPos, &Chunk>) -> Result<Vec<u8>, String> {
    build_region_file_with_tiles(chunks, &HashMap::new())
}

pub fn build_region_file_with_tiles(
    chunks: &HashMap<ChunkPos, &Chunk>,
    tiles: &HashMap<ChunkPos, Vec<Tag>>,
) -> Result<Vec<u8>, String> {
    let mut locations = [0u8; SECTOR_BYTES];
    let mut timestamps = [0u8; SECTOR_BYTES];
    let mut body: Vec<u8> = Vec::new();
    // Body starts at sector 2 (byte 8192).
    let mut next_sector: usize = 2;
    for (pos, chunk) in chunks {
        let local_x = pos.x & 31;
        let local_z = pos.z & 31;
        if !(0..32).contains(&local_x) || !(0..32).contains(&local_z) {
            continue;
        }
        let index = (local_x + local_z * 32) as usize;
        let chunk_tiles = tiles.get(pos).cloned().unwrap_or_default();
        let compressed_nbt = chunk_nbt_bytes_with_tiles(chunk, chunk_tiles)?;
        let payload_len = 1 + compressed_nbt.len();
        let record_len = 4 + payload_len;
        let sectors_needed = (record_len + SECTOR_BYTES - 1) / SECTOR_BYTES;
        if next_sector + sectors_needed > 0xFFFFFF {
            return Err("region file exceeds 24-bit sector limit".into());
        }
        locations[index * 4] = ((next_sector >> 16) & 0xFF) as u8;
        locations[index * 4 + 1] = ((next_sector >> 8) & 0xFF) as u8;
        locations[index * 4 + 2] = (next_sector & 0xFF) as u8;
        locations[index * 4 + 3] = sectors_needed as u8;
        // Timestamp is not used by the runtime; keep a deterministic value.
        let timestamp: u32 = 0;
        timestamps[index * 4..index * 4 + 4].copy_from_slice(&timestamp.to_be_bytes());
        // Record: length (big-endian) + compression type 2 (zlib) + payload.
        body.extend_from_slice(&(payload_len as u32).to_be_bytes());
        body.push(2);
        body.extend_from_slice(&compressed_nbt);
        let _padded = sectors_needed * SECTOR_BYTES;
        let written = 4 + body.len() - (next_sector - 2) * SECTOR_BYTES;
        let _ = written;
        let current_len = body.len();
        let target_len = (next_sector - 2 + sectors_needed) * SECTOR_BYTES;
        body.resize(target_len.max(current_len), 0);
        next_sector += sectors_needed;
    }
    let mut out = Vec::with_capacity(HEADER_BYTES + body.len());
    out.extend_from_slice(&locations);
    out.extend_from_slice(&timestamps);
    out.extend_from_slice(&body);
    Ok(out)
}

/// Read every chunk record in a `.mca` file.
pub fn read_region_file(path: &Path) -> Result<Vec<Chunk>, String> {
    read_region_file_with_tiles(path).map(|records| records.into_iter().map(|(chunk, _)| chunk).collect())
}

pub fn read_region_file_with_tiles(path: &Path) -> Result<Vec<(Chunk, Vec<Tag>)>, String> {
    let data = fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    read_region_bytes_with_tiles(&data)
}

pub fn read_region_bytes(data: &[u8]) -> Result<Vec<Chunk>, String> {
    read_region_bytes_with_tiles(data).map(|records| records.into_iter().map(|(chunk, _)| chunk).collect())
}

/// Read chunks together with their raw `Level.TileEntities` compounds.
pub fn read_region_bytes_with_tiles(data: &[u8]) -> Result<Vec<(Chunk, Vec<Tag>)>, String> {
    if data.len() < HEADER_BYTES {
        return Err("region file shorter than 8 KiB header".into());
    }
    let mut chunks = Vec::new();
    for index in 0..1024usize {
        let entry = &data[index * 4..index * 4 + 4];
        let offset = ((entry[0] as usize) << 16) | ((entry[1] as usize) << 8) | entry[2] as usize;
        let sectors = entry[3] as usize;
        if offset == 0 || sectors == 0 {
            continue;
        }
        let start = offset * SECTOR_BYTES;
        if start + 5 > data.len() {
            return Err(format!("chunk record {index} starts past end of file"));
        }
        let length = u32::from_be_bytes([data[start], data[start + 1], data[start + 2], data[start + 3]]) as usize;
        if length < 1 || start + 4 + length > data.len() {
            return Err(format!("chunk record {index} has invalid length {length}"));
        }
        let compression = data[start + 4];
        let payload = &data[start + 5..start + 4 + length];
        let raw = match compression {
            1 => nbt::gzip_decompress(payload)?,
            2 => zlib_decompress(payload)?,
            3 => payload.to_vec(),
            other => return Err(format!("chunk record {index} unknown compression {other}")),
        };
        let (_, root) = nbt::read_root(&raw)?;
        let chunk = chunk_from_nbt(&root)?;
        let tiles = root
            .get("Level")
            .and_then(|level| level.get("TileEntities"))
            .and_then(|tag| tag.as_list())
            .map(|list| list.to_vec())
            .unwrap_or_default();
        chunks.push((chunk, tiles));
    }
    Ok(chunks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::BlockStateId;

    #[test]
    fn anvil_region_round_trip_is_1_12_2_compatible() {
        let mut chunks = HashMap::new();
        for (cx, cz) in [(0i32, 0i32), (-1, 2), (31, 31)] {
            let mut chunk = Chunk::new(ChunkPos::new(cx, cz));
            chunk.set(3, 64, 5, BlockStateId::from_parts(1, 2)); // stone meta 2
            chunk.set(4, 100, 6, BlockStateId::from_parts(17, 8)); // log axis=z
            chunk.set(5, 0, 7, BlockStateId::from_parts(7, 0)); // bedrock
            chunk.set(6, 64, 8, BlockStateId::from_parts(9, 0)); // water
            chunk.sections[4].sky_light[0] = 7;
            chunk.sections[4].block_light[1] = 13;
            chunk.set_biome(3, 5, 12);
            chunk.recalculate_all_heights();
            chunks.insert(chunk.pos, chunk);
        }
        let region: HashMap<ChunkPos, &Chunk> = chunks.iter().map(|(k, v)| (*k, v)).collect();
        let bytes = build_region_file(&region).unwrap();
        assert_eq!(bytes.len() % SECTOR_BYTES, 0);
        assert!(bytes.len() > HEADER_BYTES);
        let parsed = read_region_bytes(&bytes).unwrap();
        assert_eq!(parsed.len(), 3);
        let original = chunks.get(&ChunkPos::new(-1, 2)).unwrap();
        let loaded = parsed.iter().find(|c| c.pos == ChunkPos::new(-1, 2)).unwrap();
        assert_eq!(loaded.get(3, 64, 5), BlockStateId::from_parts(1, 2));
        assert_eq!(loaded.get(4, 100, 6), BlockStateId::from_parts(17, 8));
        assert_eq!(loaded.get(5, 0, 7), BlockStateId::from_parts(7, 0));
        assert_eq!(loaded.get_biome(3, 5), 12);
        assert_eq!(loaded.get_height(3, 5), original.get_height(3, 5));
        assert_eq!(loaded.sections[4].sky_light[0], 7);
        assert_eq!(loaded.sections[4].block_light[1], 13);
    }
}
