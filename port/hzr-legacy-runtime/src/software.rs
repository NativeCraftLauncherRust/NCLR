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
