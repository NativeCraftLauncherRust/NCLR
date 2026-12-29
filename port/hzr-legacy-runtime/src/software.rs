//! CPU software renderer for native 1.12.2.
//!
//! Renders the gameplay session's chunk meshes with real 1.12.2 block
//! textures into an RGBA frame. This is the reference renderer used by
//! headless tests and as a fallback display path; it has no GPU dependency.

use crate::models::{ChunkMesh, MeshVertex};
use crate::session::LegacySession;
use crate::world::ChunkPos;
use std::collections::HashMap;
use std::sync::Arc;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    /// RGBA8 pixels, row-major.
    pub pixels: Vec<u8>,
}

impl Texture {
    pub fn sample(&self, u: f32, v: f32) -> [u8; 4] {
        if self.width == 0 || self.height == 0 {
            return [255, 0, 255, 255];
        }
        let x = (u.rem_euclid(1.0) * self.width as f32) as u32 % self.width;
        let y = (v.rem_euclid(1.0) * self.height as f32) as u32 % self.height;
        let i = ((y * self.width + x) * 4) as usize;
        [self.pixels[i], self.pixels[i + 1], self.pixels[i + 2], self.pixels[i + 3]]
    }
}

#[derive(Debug, Clone)]
pub struct SoftwareFrame {
    pub width: u32,
    pub height: u32,
    /// RGBA8 pixels, row-major, top-left origin.
    pub pixels: Vec<u8>,
}

impl SoftwareFrame {
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.width + x) * 4) as usize;
        [self.pixels[i], self.pixels[i + 1], self.pixels[i + 2], self.pixels[i + 3]]
    }

    pub fn save_png(&self, path: &Path) -> Result<(), String> {
        let file = File::create(path).map_err(|e| format!("create png: {e}"))?;
        let writer = std::io::BufWriter::new(file);
        let mut encoder = png::Encoder::new(writer, self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut png_writer = encoder.write_header().map_err(|e| format!("png header: {e}"))?;
        png_writer.write_image_data(&self.pixels).map_err(|e| format!("png data: {e}"))
    }

    /// Encode to PNG bytes in memory.
    pub fn to_png_bytes(&self) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, self.width, self.height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().map_err(|e| format!("png header: {e}"))?;
            writer.write_image_data(&self.pixels).map_err(|e| format!("png data: {e}"))?;
        }
        Ok(out)
    }
}

/// Load a PNG texture from disk.
pub fn load_png(path: &Path) -> Result<Texture, String> {
    let file = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let decoder = png::Decoder::new(BufReader::new(file));
    let mut reader = decoder.read_info().map_err(|e| format!("decode {}: {e}", path.display()))?;
    let mut buf = vec![0u8; reader.output_buffer_size().unwrap_or(0)];
    let info = reader.next_frame(&mut buf).map_err(|e| format!("frame {}: {e}", path.display()))?;
    let bytes = &buf[..info.buffer_size()];
    let pixels = match info.color_type {
        png::ColorType::Rgba => bytes.to_vec(),
        png::ColorType::Rgb => bytes.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::Grayscale => bytes.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::GrayscaleAlpha => bytes.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        other => return Err(format!("unsupported png color type {other:?}")),
    };
    Ok(Texture { width: info.width, height: info.height, pixels })
}

pub struct SoftwareRenderer {
    texture_root: PathBuf,
    textures: HashMap<String, Arc<Texture>>,
    mesh_cache: HashMap<ChunkPos, Arc<ChunkMesh>>,
}

#[derive(Debug, Clone, Copy)]
struct RasterVertex {
    /// Camera space: x right, y up, z forward.
    cam: [f32; 3],
    uv: [f32; 2],
    shade: f32,
    light: f32,
    texture: u16,
    tint: i32,
}

impl SoftwareRenderer {
    pub fn new(export_dir: &Path) -> Self {
        let texture_root = export_dir.join("assets").join("minecraft").join("textures");
        Self { texture_root, textures: HashMap::new(), mesh_cache: HashMap::new() }
    }

    pub fn texture(&mut self, name: &str) -> Arc<Texture> {
        if !self.textures.contains_key(name) {
            let path = self.texture_root.join(format!("{name}.png"));
            let texture = load_png(&path).unwrap_or_else(|_| Texture { width: 2, height: 2, pixels: vec![255, 0, 255, 255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 0, 255, 255] });
            self.textures.insert(name.to_string(), Arc::new(texture));
        }
        Arc::clone(self.textures.get(name).unwrap())
    }

    /// Render one frame from the player's eye using chunks within
    /// `chunk_radius` (Euclidean) of the player's chunk.
    pub fn render_session(&mut self, session: &mut LegacySession, width: u32, height: u32, chunk_radius: i32) -> SoftwareFrame {
        let width = width.max(1);
        let height = height.max(1);
        let player_chunk_x = (session.game.player.pos[0].floor() as i32) >> 4;
        let player_chunk_z = (session.game.player.pos[2].floor() as i32) >> 4;
        let mut meshes: Vec<Arc<ChunkMesh>> = Vec::new();
        for dz in -chunk_radius..=chunk_radius {
            for dx in -chunk_radius..=chunk_radius {
                let pos = ChunkPos::new(player_chunk_x + dx, player_chunk_z + dz);
                session.game.world.ensure_chunk(pos);
                let dirty = session.game.world.chunks.get(&pos).map(|chunk| chunk.dirty).unwrap_or(true);
                if dirty || !self.mesh_cache.contains_key(&pos) {
                    let mesh = ChunkMesh::build(&mut session.game.world, &mut session.models, pos);
                    if let Some(chunk) = session.game.world.chunks.get_mut(&pos) {
                        chunk.dirty = false;
                    }
                    self.mesh_cache.insert(pos, Arc::new(mesh));
                }
                if let Some(mesh) = self.mesh_cache.get(&pos) {
                    meshes.push(Arc::clone(mesh));
                }
            }
        }
        // Drop cached meshes for chunks that fell outside the view radius.
        let player_chunk = ChunkPos::new(player_chunk_x, player_chunk_z);
        self.mesh_cache.retain(|pos, _| (pos.x - player_chunk.x).abs() <= chunk_radius + 1 && (pos.z - player_chunk.z).abs() <= chunk_radius + 1);
        let texture_names = session.models.textures.clone();
        let eye = session.game.player.eye_pos();
        let yaw = (session.game.player.yaw as f64).to_radians();
        let pitch = (session.game.player.pitch as f64).to_radians();
        let forward = [(-yaw.sin() * pitch.cos()) as f32, (-pitch.sin()) as f32, (yaw.cos() * pitch.cos()) as f32];
        let world_up = [0.0f32, 1.0, 0.0];
        let mut right = cross(forward, world_up);
        let rlen = (right[0] * right[0] + right[1] * right[1] + right[2] * right[2]).sqrt();
        if rlen < 1e-5 {
            right = [1.0, 0.0, 0.0];
        } else {
            right = [right[0] / rlen, right[1] / rlen, right[2] / rlen];
        }
        let up = cross(right, forward);
        let eye_f = [eye[0] as f32, eye[1] as f32, eye[2] as f32];
        let fov_y = 70.0f32.to_radians();
        let focal = 1.0 / (fov_y * 0.5).tan();
        let aspect = width as f32 / height as f32;
        let mut frame = SoftwareFrame { width, height, pixels: vec![0; (width * height * 4) as usize] };
        // Sky gradient.
        for y in 0..height {
            let t = y as f32 / height as f32;
            let r = (120.0 * (1.0 - t) + 80.0 * t) as u8;
            let g = (170.0 * (1.0 - t) + 130.0 * t) as u8;
            let b = (235.0 * (1.0 - t) + 210.0 * t) as u8;
            for x in 0..width {
                let i = ((y * width + x) * 4) as usize;
                frame.pixels[i] = r;
                frame.pixels[i + 1] = g;
                frame.pixels[i + 2] = b;
                frame.pixels[i + 3] = 255;
            }
        }
        let mut depth = vec![f32::INFINITY; (width * height) as usize];
        let world_to_cam = |world: [f32; 3]| -> [f32; 3] {
            let rel = [world[0] - eye_f[0], world[1] - eye_f[1], world[2] - eye_f[2]];
            [dot(rel, right), dot(rel, up), dot(rel, forward)]
        };
        let to_raster = |v: &MeshVertex, chunk: &ChunkPos, light_scale: f32| -> RasterVertex {
            let world = [
                (chunk.x * 16) as f32 + v.pos[0],
                v.pos[1],
                (chunk.z * 16) as f32 + v.pos[2],
            ];
            let sky = (v.light >> 4) & 15;
            let block = v.light & 15;
            let light = ((sky.max(block) as f32) / 15.0).clamp(0.0, 1.0);
            RasterVertex {
                cam: world_to_cam(world),
                uv: v.uv,
                shade: v.shade as f32 / 255.0 * light_scale,
                light,
                texture: v.texture,
                tint: v.tint,
            }
        };
        for mesh in &meshes {
            let chunk = &mesh.pos;
            for (vertices, is_translucent) in [(&mesh.solid, false), (&mesh.cutout, false), (&mesh.translucent, true)] {
                for quad in vertices.chunks_exact(4) {
                    let rv = [
                        to_raster(&quad[0], chunk, 1.0),
                        to_raster(&quad[1], chunk, 1.0),
                        to_raster(&quad[2], chunk, 1.0),
                        to_raster(&quad[3], chunk, 1.0),
                    ];
                    if is_translucent {
                        // Simple water alpha from texture alpha; still depth-tested.
                    }
                    for tri in [[0usize, 1, 2], [0, 2, 3]] {
                        let clipped = clip_near([rv[tri[0]], rv[tri[1]], rv[tri[2]]], 0.05);
                        if clipped.len() < 3 {
                            continue;
                        }
                        for k in 1..clipped.len() - 1 {
                            self.draw_triangle(
                                &mut frame,
                                &mut depth,
                                clipped[0],
                                clipped[k],
                                clipped[k + 1],
                                focal,
                                aspect,
                                &texture_names,
                                is_translucent,
                            );
                        }
                    }
                }
            }
        }
        // Entities: textured 1.12.2 entity models are not built yet, so draw
        // depth-tested silhouette boxes using each entity's exported hitbox
        // dimensions and a per-type colour. This keeps mobs visible and
        // correctly occluded until the entity model layer lands.
        let mut projected = |world: [f32; 3]| -> Option<([f32; 2], f32)> {
            let rel = [world[0] - eye_f[0], world[1] - eye_f[1], world[2] - eye_f[2]];
            let cam = [dot(rel, right), dot(rel, up), dot(rel, forward)];
            if cam[2] <= 0.05 { return None; }
            let ndc_x = cam[0] * focal / (aspect * cam[2]);
            let ndc_y = cam[1] * focal / cam[2];
            Some(([
                (ndc_x + 1.0) * 0.5 * width as f32,
                (1.0 - ndc_y) * 0.5 * height as f32,
            ], cam[2]))
        };
        let mut draw_box = |min: [f32; 3], max: [f32; 3], color: [u8; 3]| {
            let mut min_x = f32::INFINITY;
            let mut min_y = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            let mut max_y = f32::NEG_INFINITY;
            let mut nearest = f32::INFINITY;
            let mut any = false;
            for xi in 0..2 {
                for yi in 0..2 {
                    for zi in 0..2 {
                        let corner = [if xi == 0 { min[0] } else { max[0] }, if yi == 0 { min[1] } else { max[1] }, if zi == 0 { min[2] } else { max[2] }];
                        if let Some((screen, z)) = projected(corner) {
                            any = true;
                            min_x = min_x.min(screen[0]);
                            max_x = max_x.max(screen[0]);
                            min_y = min_y.min(screen[1]);
                            max_y = max_y.max(screen[1]);
                            nearest = nearest.min(z);
                        }
                    }
                }
            }
            if !any { return; }
            let x0 = min_x.floor().max(0.0) as i32;
            let x1 = max_x.ceil().min(width as f32) as i32;
            let y0 = min_y.floor().max(0.0) as i32;
            let y1 = max_y.ceil().min(height as f32) as i32;
            if x0 >= x1 || y0 >= y1 { return; }
            for y in y0..y1 {
                for x in x0..x1 {
                    let idx = (y as u32 * width + x as u32) as usize;
                    if nearest >= depth[idx] { continue; }
                    let pi = idx * 4;
                    frame.pixels[pi] = color[0];
                    frame.pixels[pi + 1] = color[1];
                    frame.pixels[pi + 2] = color[2];
                    frame.pixels[pi + 3] = 255;
                }
            }
        };
        let entity_cap = session.game.entities.entities.len().min(192);
        for entity in &session.game.entities.entities[..entity_cap] {
            if entity.health <= 0.0 { continue; }
            let dx = entity.pos[0] - eye[0];
            let dz = entity.pos[2] - eye[2];
            if dx * dx + dz * dz > 64.0 * 64.0 { continue; }
            let half = (entity.width as f32 * 0.5).max(0.05);
            let mut color = entity_color(&entity.name);
            if entity.hurt_time > 0 {
                color = [
                    (color[0] as u16 + 140).min(255) as u8,
                    color[1] / 3,
                    color[2] / 3,
                ];
            }
            draw_box(
                [entity.pos[0] as f32 - half, entity.pos[1] as f32, entity.pos[2] as f32 - half],
                [entity.pos[0] as f32 + half, (entity.pos[1] + entity.height) as f32, entity.pos[2] as f32 + half],
                color,
            );
        }
        let item_cap = session.game.items.len().min(128);
        for item in &session.game.items[..item_cap] {
            let dx = item.pos[0] - eye[0];
            let dz = item.pos[2] - eye[2];
            if dx * dx + dz * dz > 48.0 * 48.0 { continue; }
            let color = item_color(
                session.game.world.registry.item(item.stack.item_id).map(|def| def.name.as_str()).unwrap_or(""),
            );
            let (x, y, z) = (item.pos[0] as f32, item.pos[1] as f32, item.pos[2] as f32);
            draw_box([x - 0.14, y, z - 0.14], [x + 0.14, y + 0.28, z + 0.14], color);
        }

        // Block entity silhouettes (chest/furnace full boxes, sign post)
        // until their 1.12.2 JSON block-entity models are drawn.
        for (pos, tile) in &session.game.tiles {
            let dx = pos.x as f64 + 0.5 - eye[0];
            let dz = pos.z as f64 + 0.5 - eye[2];
            if dx * dx + dz * dz > 48.0 * 48.0 { continue; }
            let x = pos.x as f32;
            let y = pos.y as f32;
            let z = pos.z as f32;
            match tile {
                crate::containers::TileEntity::Chest(_) => {
                    draw_box([x + 0.06, y, z + 0.06], [x + 0.94, y + 0.875, z + 0.94], [156, 116, 62]);
                }
                crate::containers::TileEntity::Furnace(_) => {
                    draw_box([x, y, z], [x + 1.0, y + 1.0, z + 1.0], [126, 126, 126]);
                }
                crate::containers::TileEntity::BrewingStand(_) => {
                    draw_box([x + 0.35, y, z + 0.35], [x + 0.65, y + 0.125, z + 0.65], [120, 118, 122]);
                    draw_box([x + 0.42, y + 0.125, z + 0.42], [x + 0.58, y + 0.9, z + 0.58], [188, 176, 108]);
                }
                crate::containers::TileEntity::Sign(_) => {
                    draw_box([x + 0.42, y, z + 0.42], [x + 0.58, y + 1.0, z + 0.58], [168, 130, 78]);
                }
            }
        }

        // Block selection outline for the current crosshair target.
        if let Some(hit) = session.game.current_target() {
            let x = hit.pos.x as f32;
            let y = hit.pos.y as f32;
            let z = hit.pos.z as f32;
            let corners = [
                [x, y, z], [x + 1.0, y, z], [x + 1.0, y, z + 1.0], [x, y, z + 1.0],
                [x, y + 1.0, z], [x + 1.0, y + 1.0, z], [x + 1.0, y + 1.0, z + 1.0], [x, y + 1.0, z + 1.0],
            ];
            let mut screen: [Option<[f32; 2]>; 8] = [None; 8];
            for (i, corner) in corners.iter().enumerate() {
                screen[i] = projected(*corner).map(|(p, _)| p);
            }
            const EDGES: [(usize, usize); 12] = [
                (0, 1), (1, 2), (2, 3), (3, 0),
                (4, 5), (5, 6), (6, 7), (7, 4),
                (0, 4), (1, 5), (2, 6), (3, 7),
            ];
            for (start, end) in EDGES {
                if let (Some(a), Some(b)) = (screen[start], screen[end]) {
                    draw_line_2d(&mut frame, a, b, [18, 18, 18, 255]);
                }
            }
        }
        // Crosshair.
        let cx = (width / 2) as i32;
        let cy = (height / 2) as i32;
        for d in -5i32..=5 {
            let x = cx + d;
            if x >= 0 && x < width as i32 {
                let pi = (cy as u32 * width + x as u32) as usize * 4;
                frame.pixels[pi] = 255; frame.pixels[pi + 1] = 255; frame.pixels[pi + 2] = 255; frame.pixels[pi + 3] = 255;
            }
            let y = cy + d;
            if y >= 0 && y < height as i32 {
                let pi = (y as u32 * width + cx as u32) as usize * 4;
                frame.pixels[pi] = 255; frame.pixels[pi + 1] = 255; frame.pixels[pi + 2] = 255; frame.pixels[pi + 3] = 255;
            }
        }
        frame
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_triangle(
        &mut self,
        frame: &mut SoftwareFrame,
        depth: &mut [f32],
        a: RasterVertex,
        b: RasterVertex,
        c: RasterVertex,
        focal: f32,
        aspect: f32,
        texture_names: &[String],
        translucent: bool,
    ) {
        let project = |v: &RasterVertex| -> [f32; 3] {
            let inv_z = 1.0 / v.cam[2];
            let ndc_x = v.cam[0] * focal / (aspect * v.cam[2]);
            let ndc_y = v.cam[1] * focal / v.cam[2];
            [(ndc_x + 1.0) * 0.5 * frame.width as f32, (1.0 - ndc_y) * 0.5 * frame.height as f32, inv_z]
        };
        let pa = project(&a);
        let pb = project(&b);
        let pc = project(&c);
        let min_x = pa[0].min(pb[0]).min(pc[0]).floor().max(0.0) as i32;
        let max_x = pa[0].max(pb[0]).max(pc[0]).ceil().min(frame.width as f32) as i32;
        let min_y = pa[1].min(pb[1]).min(pc[1]).floor().max(0.0) as i32;
        let max_y = pa[1].max(pb[1]).max(pc[1]).ceil().min(frame.height as f32) as i32;
        if min_x >= max_x || min_y >= max_y {
            return;
        }
        let area = edge(pa, pb, pc);
        if area.abs() < 1e-6 {
            return;
        }
        let texture_name = texture_names.get(a.texture as usize).cloned().unwrap_or_else(|| "missingno".into());
        let texture = self.texture(&texture_name);
        for y in min_y..max_y {
            for x in min_x..max_x {
                let p = [x as f32 + 0.5, y as f32 + 0.5, 0.0];
                let w0 = edge(pb, pc, p) / area;
                let w1 = edge(pc, pa, p) / area;
                let w2 = edge(pa, pb, p) / area;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let inv_z = w0 * pa[2] + w1 * pb[2] + w2 * pc[2];
                if inv_z <= 0.0 {
                    continue;
                }
                let z = 1.0 / inv_z;
                let idx = (y * frame.width as i32 + x) as usize;
                if z >= depth[idx] {
                    continue;
                }
                let u = (w0 * a.uv[0] * pa[2] + w1 * b.uv[0] * pb[2] + w2 * c.uv[0] * pc[2]) * z;
                let v = (w0 * a.uv[1] * pa[2] + w1 * b.uv[1] * pb[2] + w2 * c.uv[1] * pc[2]) * z;
                let shade = (w0 * a.shade + w1 * b.shade + w2 * c.shade).clamp(0.0, 1.0);
                let light = (w0 * a.light + w1 * b.light + w2 * c.light).clamp(0.0, 1.0);
                let mut color = texture.sample(u, v);
                // Apply 1.12.2 block colour tint: tintindex 0 is grass, 1 is
                // foliage. A fixed plains-green approximation until the biome
                // grass/foliage colour table is exported.
                let tint = w0 * a.tint as f32 + w1 * b.tint as f32 + w2 * c.tint as f32;
                if tint > -0.5 {
                    let (tr, tg, tb) = if tint < 0.5 {
                        (124.0 / 255.0, 189.0 / 255.0, 87.0 / 255.0)
                    } else {
                        (77.0 / 255.0, 170.0 / 255.0, 55.0 / 255.0)
                    };
                    color[0] = (color[0] as f32 * tr) as u8;
                    color[1] = (color[1] as f32 * tg) as u8;
                    color[2] = (color[2] as f32 * tb) as u8;
                }
                // Face shade plus a minimum ambient so caves/indoor areas remain visible.
                let brightness = shade * (0.35 + 0.65 * light).max(0.25);
                let mut r = (color[0] as f32 * brightness) as u8;
                let mut g = (color[1] as f32 * brightness) as u8;
                let mut bl = (color[2] as f32 * brightness) as u8;
                let alpha = if translucent { (color[3] as u16 * 190 / 255) as u8 } else { color[3] };
                if alpha < 255 {
                    let pi = idx * 4;
                    let inv_a = 255 - alpha;
                    r = ((r as u16 * alpha as u16 + frame.pixels[pi] as u16 * inv_a as u16) / 255) as u8;
                    g = ((g as u16 * alpha as u16 + frame.pixels[pi + 1] as u16 * inv_a as u16) / 255) as u8;
                    bl = ((bl as u16 * alpha as u16 + frame.pixels[pi + 2] as u16 * inv_a as u16) / 255) as u8;
                }
                let pi = idx * 4;
                frame.pixels[pi] = r;
                frame.pixels[pi + 1] = g;
                frame.pixels[pi + 2] = bl;
                frame.pixels[pi + 3] = 255;
                if !translucent || alpha > 240 {
                    depth[idx] = z;
                }

            }
        }
    }
}

fn draw_line_2d(frame: &mut SoftwareFrame, a: [f32; 2], b: [f32; 2], color: [u8; 4]) {
    let len = (b[0] - a[0]).abs().max((b[1] - a[1]).abs()).ceil().max(1.0) as i32;
    for step in 0..=len {
        let t = step as f32 / len as f32;
        let x = (a[0] + (b[0] - a[0]) * t).round() as i32;
        let y = (a[1] + (b[1] - a[1]) * t).round() as i32;
        if x < 0 || y < 0 || x >= frame.width as i32 || y >= frame.height as i32 { continue; }
        let pi = ((y as u32 * frame.width + x as u32) * 4) as usize;
        frame.pixels[pi] = color[0];
        frame.pixels[pi + 1] = color[1];
        frame.pixels[pi + 2] = color[2];
        frame.pixels[pi + 3] = color[3];
    }
}

fn entity_color(name: &str) -> [u8; 3] {
    match name {
        "zombie" | "zombie_villager" | "husk" | "giant" => [84, 124, 70],
        "skeleton" | "stray" | "wither_skeleton" => [205, 205, 200],
        "creeper" | "charged_creeper" => [92, 170, 76],
        "spider" | "cave_spider" => [52, 40, 38],
        "enderman" => [30, 24, 34],
        "slime" | "magma_cube" => [112, 190, 92],
        "witch" => [112, 68, 140],
        "villager" => [156, 112, 80],
        "pig" | "pig_zombie" => [230, 160, 160],
        "cow" | "mooshroom" => [96, 70, 54],
        "sheep" => [224, 224, 214],
        "chicken" => [242, 242, 238],
        "rabbit" => [182, 162, 142],
        "horse" | "donkey" | "mule" | "llama" => [142, 104, 72],
        "wolf" => [164, 164, 164],
        "cat" | "ocelot" => [202, 152, 84],
        "squid" => [74, 94, 146],
        "bat" => [72, 62, 56],
        "wither" => [36, 36, 36],
        "ender_dragon" => [24, 16, 28],
        "snowman" => [236, 240, 244],
        "iron_golem" => [196, 186, 174],
        _ => [172, 112, 172],
    }
}

fn item_color(name: &str) -> [u8; 3] {
    if name.contains("diamond") { [96, 224, 220] }
    else if name.contains("gold") { [246, 210, 72] }
    else if name.contains("iron") { [206, 208, 212] }
    else if name.contains("emerald") { [72, 202, 108] }
    else if name.contains("coal") { [44, 44, 44] }
    else if name.contains("redstone") { [206, 44, 40] }
    else if name.contains("lapis") { [54, 84, 188] }
    else if name.contains("apple") || name.contains("beef") || name.contains("pork") || name.contains("mutton") { [184, 66, 54] }
    else if name.contains("bread") || name.contains("wheat") || name.contains("wood") || name.contains("plank") { [176, 132, 78] }
    else { [232, 196, 92] }
}

fn edge(a: [f32; 3], b: [f32; 3], p: [f32; 3]) -> f32 {
    (p[0] - a[0]) * (b[1] - a[1]) - (p[1] - a[1]) * (b[0] - a[0])
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn clip_near(triangle: [RasterVertex; 3], near: f32) -> Vec<RasterVertex> {
    let mut out: Vec<RasterVertex> = Vec::with_capacity(4);
    for i in 0..3 {
        let current = triangle[i];
        let next = triangle[(i + 1) % 3];
        let current_in = current.cam[2] >= near;
        let next_in = next.cam[2] >= near;
        if current_in {
            out.push(current);
        }
        if current_in != next_in {
            let t = (near - current.cam[2]) / (next.cam[2] - current.cam[2]);
            let lerp = |a: f32, b: f32| a + (b - a) * t;
            out.push(RasterVertex {
                cam: [lerp(current.cam[0], next.cam[0]), lerp(current.cam[1], next.cam[1]), near],
                uv: [lerp(current.uv[0], next.uv[0]), lerp(current.uv[1], next.uv[1])],
                shade: lerp(current.shade, next.shade),
                light: lerp(current.light, next.light),
                texture: current.texture,
                tint: current.tint,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{LegacySession, SessionInput};
    use std::path::Path;

    #[test]
    fn software_renderer_draws_terrain_and_writes_png() {
        let Ok(root) = std::env::var("MC_1122_EXPORT_DIR") else { return; };
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let world_dir = std::env::temp_dir().join(format!("hzr-legacy-render-{}-{nanos}", std::process::id()));
        let mut session = LegacySession::open(Path::new(&root), &world_dir, 42).unwrap();
        // Stand still, look slightly down so the nearby ground fills the view.
        session.game.player.pitch = 25.0;
        session.step(SessionInput::default());
        let mut renderer = SoftwareRenderer::new(Path::new(&root));
        let frame = renderer.render_session(&mut session, 160, 90, 1);
        assert_eq!(frame.pixels.len(), 160 * 90 * 4);
        // Sky background is a blue gradient; terrain pixels must differ from it.
        let mut terrain_pixels = 0;
        for y in 0..frame.height {
            let t = y as f32 / frame.height as f32;
            let sky = [(120.0 * (1.0 - t) + 80.0 * t) as u8, (170.0 * (1.0 - t) + 130.0 * t) as u8, (235.0 * (1.0 - t) + 210.0 * t) as u8];
            for x in 0..frame.width {
                let p = frame.pixel(x, y);
                if (p[0] as i32 - sky[0] as i32).abs() + (p[1] as i32 - sky[1] as i32).abs() + (p[2] as i32 - sky[2] as i32).abs() > 12 {
                    terrain_pixels += 1;
                }
            }
        }
        assert!(terrain_pixels > (160 * 90) / 10, "expected terrain in view, only {terrain_pixels} non-sky pixels");
        let png = frame.to_png_bytes().unwrap();
        assert!(png.starts_with(&[0x89, b'P', b'N', b'G']));
        assert!(png.len() > 1000);
        let _ = std::fs::remove_dir_all(&world_dir);
    }
}
