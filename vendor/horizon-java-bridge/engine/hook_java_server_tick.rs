use super::*;
use horizon_client::hud::{HudBatch, Rect};
use horizon_client::java_server_tick::{
    self, JavaAction, JavaBlockBreak, JavaBreakRequest, JavaBreakResult, JavaPlayer, JavaTick,
    JavaWorld,
};

impl JavaWorld for Game<'_> {
    fn block(&self, dimension: &str, position: [i32; 3]) -> Option<String> {
        self.block_state_string(self.level_block_state(self.level(dimension)?, position)?)
    }

    fn light(&self, dimension: &str, position: [i32; 3]) -> Option<u8> {
        let level = self.level(dimension)?;
        let sky = self.level_brightness(level, mod_api::LightLayer::Sky, position)? as u8;
        let block = self.level_brightness(level, mod_api::LightLayer::Block, position)? as u8;
        Some((sky << 4) | block)
    }

    fn chunk_revision(&self, dimension: &str, cx: i32, cz: i32) -> i64 {
        let Some(level) = self.level(dimension) else {
            return -2;
        };
        self.native_level_view_world(level)
            .is_some_and(|world| world.loaded(cx * 16, cz * 16))
            .then_some(self.java_tick.wrapping_mul(1 << 20) ^ self.java_world_revision)
            .unwrap_or(-2)
    }

    fn section_ids(
        &self,
        dimension: &str,
        cx: i32,
        sy: i32,
        cz: i32,
        out: &mut [i32],
    ) -> Option<bool> {
        if out.len() < 4096 {
            return Some(false);
        }
        let world = self.native_level_view_world(self.level(dimension)?)?;
        let bx = cx * 16;
        let bz = cz * 16;
        for y in 0..16 {
            for z in 0..16 {
                for x in 0..16 {
                    if !world.loaded(bx + x, bz + z) {
                        return Some(false);
                    }
                    let id = world.block(bx + x, sy * 16 + y, bz + z);
                    out[((y * 16 + z) * 16 + x) as usize] = id.0 as i32;
                }
            }
        }
        Some(true)
    }

    fn state_name(&self, id: i32) -> Option<String> {
        u32::try_from(id)
            .ok()
            .and_then(|id| self.block_state_string(horizon_world::registry::BlockStateId(id)))
    }
}

/// A u128 UUID in the hyphenated form Java's UUID.toString writes.
fn hyphenated(uuid: u128) -> String {
    let hex = format!("{uuid:032x}");
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32],
    )
}

impl Game<'_> {
    pub(in crate::game) fn java_player_chatted(&mut self, sender: u128, text: &str) {
        if java_server_tick::installed() && self.java_chat.len() < 256 {
            self.java_chat.push((hyphenated(sender), text.to_owned()));
        }
    }

    pub(in crate::game) fn java_before_player_break(
        &mut self,
        position: [i32; 3],
        state: horizon_world::registry::BlockStateId,
    ) -> (JavaBreakResult, Option<JavaBreakRequest>) {
        if !java_server_tick::installed() {
            return (JavaBreakResult::Continue, None);
        }
        let (Some(player), Some(state)) =
            (self.native_acting_player(), self.block_state_string(state))
        else {
            return (JavaBreakResult::Continue, None);
        };
        let request = JavaBreakRequest {
            block: JavaBlockBreak {
                uuid: hyphenated(player.uuid()),
                dimension: self.dim.id().to_owned(),
                position,
                state,
            },
            selected: self.selected as i32,
        };
        let (decision, actions) = java_server_tick::before_break(&request, self);
        for action in actions {
            self.apply_java_action(action);
        }
        (decision, Some(request))
    }

    pub(in crate::game) fn java_player_broke_block(
        &mut self,
        request: JavaBreakRequest,
        state: horizon_world::registry::BlockStateId,
        run_callback: bool,
    ) {
        let mut block = request.block;
        if let Some(state) = self.block_state_string(state) {
            block.state = state;
        }
        if run_callback {
            for action in java_server_tick::after_break(&block, self) {
                self.apply_java_action(action);
            }
        }
        if self.java_block_breaks.len() < 256 {
            self.java_block_breaks.push(block);
        }
    }

    /// Hands the tick to the Java mod bridge, if one is installed: every placed
    /// player as the mods see them, then applies the actions they requested.
    /// Called after the last level ticked, on the server thread.
    pub(in crate::game) fn java_server_tick(&mut self, server: bool, running: bool) {
        if !server || !java_server_tick::installed() {
            return;
        }
        let players: Vec<JavaPlayer> = self
            .lan
            .as_ref()
            .map(|host| {
                host.hub
                    .online_players()
                    .map(|guest| JavaPlayer {
                        uuid: hyphenated(guest.uuid),
                        name: guest.name.clone(),
                        position: guest.position,
                        yaw: guest.yaw,
                        pitch: guest.pitch,
                        dimension: guest.dimension.clone(),
                        game_mode: guest.game_mode,
                        health: guest.health,
                        food: guest.food,
                        saturation: guest.saturation,
                        permission: guest.permission,
                        sneaking: guest.sneaking,
                        input: guest.input,
                        inventory: guest
                            .inventory
                            .iter()
                            .take(36)
                            .chain(
                                std::iter::repeat(&None)
                                    .take(36usize.saturating_sub(guest.inventory.len())),
                            )
                            .chain(guest.armor.iter().rev())
                            .chain(std::iter::once(&guest.offhand))
                            .map(|slot| {
                                slot.as_ref().map_or_else(String::new, |item| {
                                    horizon_client::snbt::to_snbt(
                                        &horizon_items::item_nbt::item_to_nbt(item),
                                    )
                                })
                            })
                            .collect(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        if !running && players.is_empty() {
            return;
        }
        self.java_tick = self.java_tick.wrapping_add(1);
        let tick = JavaTick {
            number: self.java_tick,
            dedicated: self.is_dedicated_server(),
            world: self.world_root.clone(),
            players,
            chat: std::mem::take(&mut self.java_chat),
            broken_blocks: std::mem::take(&mut self.java_block_breaks),
        };
        // The bridge's own lock is released when `tick` returns: what it asked for
        // reaches the game here.
        for action in java_server_tick::tick(tick, self) {
            self.apply_java_action(action);
        }
    }

    fn apply_java_action(&mut self, action: JavaAction) {
        use horizon_client::text::Text;
        match action {
            JavaAction::Broadcast(text) => self.native_broadcast(Text::literal(text)),
            JavaAction::Tell { uuid, text } => {
                let Some(player) = self.java_player(&uuid) else {
                    return;
                };
                self.player_tell(player, Text::literal(text));
            }
            JavaAction::Overlay { uuid, text } => {
                let Some(player) = self.java_player(&uuid) else {
                    return;
                };
                self.player_action_bar(player, Text::literal(text));
            }
            JavaAction::SetBlock {
                dimension,
                position,
                state,
            } => {
                let mut changed = false;
                if let Some(level) = self.level(&dimension)
                    && let Some(state) = self.block_state_id(&state)
                {
                    let flags =
                        mod_api::BlockUpdateFlags::NEIGHBORS | mod_api::BlockUpdateFlags::CLIENTS;
                    changed = self
                        .level_set_block(level, position, state, flags)
                        .unwrap_or(false);
                }
                if changed {
                    self.java_world_revision = self.java_world_revision.wrapping_add(1);
                }
            }
            JavaAction::DropItem {
                dimension,
                position: [x, y, z],
                velocity,
                item,
                count,
            } => {
                if let Some(level) = self.level(&dimension)
                    && self.level_is_loaded(level, [x, y, z].map(|axis| axis.floor() as i32))
                {
                    self.level_spawn_item_with_motion(
                        level,
                        x,
                        y,
                        z,
                        ItemStack::new(&item, count),
                        velocity,
                        10,
                    );
                }
            }
            JavaAction::SetSlot { uuid, slot, item } => {
                if slot >= 41 {
                    return;
                }
                let Some(player) = self.java_player(&uuid) else {
                    return;
                };
                let stack = match item {
                    Some(item) => {
                        let Some(stack) = self.item_from_snbt(&item) else {
                            return;
                        };
                        Some(stack)
                    }
                    None => None,
                };
                let _ = self.player_set_inventory_slot(player, slot as u32, stack);
            }
            JavaAction::SetFood {
                uuid,
                food,
                saturation,
            } => {
                if let Some(player) = self.java_player(&uuid) {
                    self.player_set_food_level(player, food);
                    self.player_set_saturation(player, saturation);
                }
            }
            JavaAction::SetAbilities {
                uuid,
                game_mode,
                flags,
                flying_speed,
                walking_speed,
            } => {
                if let Some(player) = self.java_player(&uuid) {
                    let abilities = mod_api::__private::built::PlayerAbilities {
                        invulnerable: flags & 1 != 0,
                        flying: flags & 2 != 0,
                        may_fly: flags & 4 != 0,
                        instabuild: flags & 8 != 0,
                        may_build: matches!(game_mode, 0 | 1),
                        fly_speed: flying_speed,
                        walk_speed: walking_speed,
                    };
                    self.player_set_abilities(player, abilities.into());
                }
            }
            JavaAction::GameRule { id, value } => {
                let id = id.strip_prefix("minecraft:").unwrap_or(&id);
                if let Some(rule) = self.ui.rules.rule(id).cloned() {
                    let value = match value.as_str() {
                        "true" => Some(horizon_client::gamerules::Value::Bool(true)),
                        "false" => Some(horizon_client::gamerules::Value::Bool(false)),
                        number => number
                            .parse()
                            .ok()
                            .map(horizon_client::gamerules::Value::Int),
                    };
                    if let Some(value) = value {
                        self.set_game_rule(&rule, value, None);
                    }
                }
            }
            JavaAction::WorldSpawn {
                dimension,
                position,
                yaw,
                pitch,
            } => {
                if let Some(level) = self.level(&dimension) {
                    self.level_set_respawn_data(level, position, yaw, pitch);
                }
            }
            JavaAction::LevelEvent {
                dimension,
                id,
                position,
                data,
            } => {
                if let Some(level) = self.level(&dimension) {
                    self.level_level_event(level, id, position, data);
                }
            }
            JavaAction::HudFrame { uuid: _, frame } => {
                if let Ok(ops) = serde_json::from_str::<Vec<serde_json::Value>>(&frame) {
                    for op in ops {
                        if op.get("op").and_then(|v| v.as_str()) != Some("image") {
                            continue;
                        }
                        let Some(name) = op.get("name").and_then(|v| v.as_str()) else {
                            continue;
                        };
                        let Some(width) = json_u32(&op, "width") else {
                            continue;
                        };
                        let Some(height) = json_u32(&op, "height") else {
                            continue;
                        };
                        let Some(rgba) = op
                            .get("rgba")
                            .and_then(|v| v.as_str())
                            .and_then(decode_base64)
                        else {
                            continue;
                        };
                        if rgba.len() == width as usize * height as usize * 4 {
                            self.java_hud_images
                                .insert(name.to_owned(), (width, height, rgba));
                        }
                    }
                }
                self.java_hud_frame = Some(frame);
            }
            JavaAction::ClientScreen { uuid, open } => self.java_client_screen(&uuid, open),
        }
    }

    pub(in crate::game) fn draw_java_hud(&self, batch: &mut HudBatch) {
        let Some(frame) = self.java_hud_frame.as_deref() else {
            return;
        };
        let Ok(ops) = serde_json::from_str::<Vec<serde_json::Value>>(frame) else {
            return;
        };
        let mut scissors: Vec<(usize, [f32; 4])> = Vec::new();
        for op in &ops {
            match op.get("op").and_then(|v| v.as_str()) {
                Some("blit") => {
                    let Some((x0, y0, x1, y1)) = op_rect(op) else {
                        continue;
                    };
                    let (width, height) = (x1 - x0, y1 - y0);
                    if width <= 0.0 || height <= 0.0 {
                        continue;
                    }
                    let color = json_color(op, "color");
                    if let Some(name) = op.get("image").and_then(|v| v.as_str()) {
                        let Some((image_width, image_height, pixels)) =
                            self.java_hud_images.get(name)
                        else {
                            continue;
                        };
                        batch.picture_rgba(
                            &self.gui.atlas,
                            name,
                            *image_width,
                            *image_height,
                            pixels,
                            x0,
                            y0,
                            width,
                            height,
                            [
                                json_f32(op, "u0").unwrap_or(0.0),
                                json_f32(op, "u1").unwrap_or(1.0),
                                json_f32(op, "v0").unwrap_or(0.0),
                                json_f32(op, "v1").unwrap_or(1.0),
                            ],
                            color,
                        );
                    } else if let Some(texture) = op.get("texture").and_then(|v| v.as_str()) {
                        // A vanilla texture (a screen's background, a button, an item's icon):
                        // the GUI atlas already packs it, so its sprite rect is enough.
                        let Some(name) = atlas_name(texture) else {
                            continue;
                        };
                        let Some(sprite) = self.gui.atlas.sprites.get(&name).copied() else {
                            continue;
                        };
                        let [u0, u1, v0, v1] = [
                            json_f32(op, "u0").unwrap_or(0.0),
                            json_f32(op, "u1").unwrap_or(1.0),
                            json_f32(op, "v0").unwrap_or(0.0),
                            json_f32(op, "v1").unwrap_or(1.0),
                        ];
                        let rect = Rect {
                            u0: sprite.u0 + (sprite.u1 - sprite.u0) * u0,
                            u1: sprite.u0 + (sprite.u1 - sprite.u0) * u1,
                            v0: sprite.v0 + (sprite.v1 - sprite.v0) * v0,
                            v1: sprite.v0 + (sprite.v1 - sprite.v0) * v1,
                            w: sprite.w,
                            h: sprite.h,
                        };
                        batch.rect_uv(x0, y0, width, height, rect, color);
                    }
                }
                Some("fill") | Some("rect") => {
                    let color = json_color(op, "color");
                    if let Some((x0, y0, x1, y1)) = op_rect(op) {
                        let (width, height) = (x1 - x0, y1 - y0);
                        if width > 0.0 && height > 0.0 {
                            batch.fill(&self.gui.atlas, x0, y0, width, height, color);
                        }
                    } else if let Some(corners) = op_corners(op) {
                        batch.fill_quad(&self.gui.atlas, corners, color);
                    }
                }
                Some("gradient") => {
                    let (Some(top), Some(bottom)) =
                        (json_color_opt(op, "top"), json_color_opt(op, "bottom"))
                    else {
                        continue;
                    };
                    if let Some((x0, y0, x1, y1)) = op_rect(op) {
                        let (width, height) = (x1 - x0, y1 - y0);
                        if width > 0.0 && height > 0.0 {
                            batch.fill_gradient(
                                &self.gui.atlas,
                                (x0, y0, width, height),
                                top,
                                bottom,
                            );
                        }
                    } else if let Some(corners) = op_corners(op) {
                        batch.fill_quad(&self.gui.atlas, corners, top);
                    }
                }
                Some("sprite") => {
                    let Some((x0, y0, x1, y1)) = op_rect(op) else {
                        continue;
                    };
                    let (width, height) = (x1 - x0, y1 - y0);
                    if width <= 0.0 || height <= 0.0 {
                        continue;
                    }
                    let Some(texture) = op.get("texture").and_then(|v| v.as_str()) else {
                        continue;
                    };
                    let Some(name) = atlas_name(texture) else {
                        continue;
                    };
                    batch.sprite_scaled(
                        &self.gui.atlas,
                        &name,
                        x0,
                        y0,
                        width,
                        height,
                        json_color(op, "color"),
                    );
                }
                Some("text") => {
                    let Some(text) = json_text(op) else {
                        continue;
                    };
                    let (Some(x), Some(y)) = (json_f32(op, "x"), json_f32(op, "y")) else {
                        continue;
                    };
                    let shadow = op.get("shadow").and_then(|v| v.as_bool()).unwrap_or(false);
                    let color = json_color(op, "color");
                    match java_pose(op) {
                        None => {
                            batch.text(&self.gui.atlas, &text, x, y, color, shadow);
                        }
                        Some([m00, m01, m10, m11, m20, m21])
                            if m01.abs() <= 1e-4
                                && m10.abs() <= 1e-4
                                && m00 > 0.0
                                && m11 > 0.0 =>
                        {
                            // A scaled text is drawn at its pre-scale place and the glyphs are
                            // scaled about the origin, which leaves translation to the place.
                            let start = batch.vertices.len();
                            batch.text(
                                &self.gui.atlas,
                                &text,
                                x + m20 / m00,
                                y + m21 / m11,
                                color,
                                shadow,
                            );
                            batch.scale_since(start, 0.0, 0.0, m00, m11);
                        }
                        Some(_) => {}
                    }
                }
                Some("scissor") => {
                    // An unreadable rectangle still closes at its unscissor: a missing
                    // push would make the next one clip the wrong range.
                    let (x0, y0, x1, y1) = op_rect(op).unwrap_or((0.0, 0.0, batch.width, batch.height));
                    scissors.push((batch.vertices.len(), [x0, y0, x1, y1]));
                }
                Some("unscissor") => {
                    if let Some((start, [x0, y0, x1, y1])) = scissors.pop() {
                        batch.clip_since(start, x0, y0, x1, y1);
                    }
                }
                Some("decorations") => {
                    let count = op.get("count").and_then(|v| v.as_u64()).unwrap_or(0);
                    if count < 2 {
                        continue;
                    }
                    let (Some(x), Some(y)) = (json_f32(op, "x"), json_f32(op, "y")) else {
                        continue;
                    };
                    let text = count.to_string();
                    let width = HudBatch::text_width(&self.gui.atlas, &text);
                    batch.text(
                        &self.gui.atlas,
                        &text,
                        x + 17.0 - width,
                        y + 9.0,
                        horizon_client::hud::rgba(255, 255, 255, 255),
                        true,
                    );
                }
                Some("tooltip") => {
                    let Some(lines) = op.get("lines").and_then(|v| v.as_array()) else {
                        continue;
                    };
                    let texts: Vec<String> = lines.iter().filter_map(json_component).collect();
                    if texts.is_empty() {
                        continue;
                    }
                    let (Some(x), Some(y)) = (json_f32(op, "x"), json_f32(op, "y")) else {
                        continue;
                    };
                    let line_height = 10.0;
                    let pad = 4.0;
                    let width = texts
                        .iter()
                        .map(|text| HudBatch::text_width(&self.gui.atlas, text))
                        .fold(0.0, f32::max)
                        + pad * 2.0;
                    let height = texts.len() as f32 * line_height + pad * 2.0;
                    let x = if x + width > batch.width {
                        (x - width - 12.0).max(0.0)
                    } else {
                        x
                    };
                    let y = y.min((batch.height - height).max(0.0));
                    batch.fill(
                        &self.gui.atlas,
                        x - 1.0,
                        y - 1.0,
                        width + 2.0,
                        height + 2.0,
                        horizon_client::hud::rgba(80, 0, 255, 255),
                    );
                    batch.fill(
                        &self.gui.atlas,
                        x,
                        y,
                        width,
                        height,
                        horizon_client::hud::rgba(16, 0, 16, 240),
                    );
                    for (line, text) in texts.iter().enumerate() {
                        batch.text(
                            &self.gui.atlas,
                            text,
                            x + pad,
                            y + pad + line as f32 * line_height,
                            horizon_client::hud::rgba(255, 255, 255, 255),
                            false,
                        );
                    }
                }
                _ => {}
            }
        }
        for (start, [x0, y0, x1, y1]) in scissors {
            batch.clip_since(start, x0, y0, x1, y1);
        }
    }

    /// The player's Java screen opened or closed (Natives.clientScreen): its taps, drags,
    /// wheel, keys and typed text are the screen's until it closes.
    pub(in crate::game) fn java_client_screen(&mut self, uuid: &str, open: bool) {
        if open {
            self.java_screen = Some(uuid.to_owned());
            self.java_screen_cursor = (-1.0, -1.0);
            self.java_screen_down = false;
            let framebuffer = self.java_framebuffer();
            self.java_screen_size(uuid, framebuffer);
        } else if self.java_screen.as_deref() == Some(uuid) {
            self.java_screen = None;
            self.java_screen_down = false;
        }
    }

    fn java_framebuffer(&self) -> [u32; 2] {
        self.renderer
            .as_ref()
            .map_or([1280, 720], |renderer| {
                [renderer.config.width, renderer.config.height]
            })
    }

    /// The GUI size of a framebuffer: what the Java screen lays itself out in, and the units
    /// its taps arrive in.
    fn java_screen_size(&self, uuid: &str, framebuffer: [u32; 2]) {
        let batch = HudBatch::new(framebuffer, self.settings.gui_scale_inputs());
        let json = java_screen_size_json(
            [batch.width as u32, batch.height as u32],
            batch.scale as u32,
            framebuffer,
        );
        java_server_tick::screen_input(uuid, &json);
    }

    /// Whether a window event is an open Java screen's, sent there by this call.
    pub(in crate::game) fn java_screen_event(&mut self, event: &winit::event::WindowEvent) -> bool {
        let Some(uuid) = self.java_screen.clone() else {
            return false;
        };
        use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent};
        match event {
            WindowEvent::Resized(size) => {
                self.java_screen_size(&uuid, [size.width, size.height]);
                false
            }
            WindowEvent::CursorMoved { position, .. } => {
                let batch =
                    HudBatch::new(self.java_framebuffer(), self.settings.gui_scale_inputs());
                let (x, y) = (
                    position.x as f32 / batch.scale,
                    position.y as f32 / batch.scale,
                );
                let first = self.java_screen_cursor.0 < 0.0;
                let (dx, dy) = (x - self.java_screen_cursor.0, y - self.java_screen_cursor.1);
                self.java_screen_cursor = (x, y);
                self.cursor = (x, y);
                let json = if self.java_screen_down && !first {
                    format!(
                        "{{\"kind\":\"drag\",\"x\":{x:.2},\"y\":{y:.2},\"dx\":{dx:.2},\"dy\":{dy:.2},\"button\":0,\"mods\":0}}"
                    )
                } else {
                    format!("{{\"kind\":\"move\",\"x\":{x:.2},\"y\":{y:.2}}}")
                };
                java_server_tick::screen_input(&uuid, &json);
                true
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let (x, y) = self.cursor;
                let button = match button {
                    MouseButton::Left => 0,
                    MouseButton::Right => 1,
                    MouseButton::Middle => 2,
                    _ => 5,
                };
                let kind = if *state == ElementState::Pressed {
                    "press"
                } else {
                    "release"
                };
                self.java_screen_down = *state == ElementState::Pressed;
                let json = format!(
                    "{{\"kind\":\"{kind}\",\"x\":{x:.2},\"y\":{y:.2},\"button\":{button},\"mods\":0,\"double\":false}}"
                );
                java_server_tick::screen_input(&uuid, &json);
                true
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let vertical = match delta {
                    MouseScrollDelta::LineDelta(_, y) => *y,
                    MouseScrollDelta::PixelDelta(position) => position.y as f32 / 50.0,
                };
                let (x, y) = self.cursor;
                let json = format!(
                    "{{\"kind\":\"scroll\",\"x\":{x:.2},\"y\":{y:.2},\"h\":0.0,\"v\":{vertical:.2}}}"
                );
                java_server_tick::screen_input(&uuid, &json);
                true
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                if let Some((key, keycode)) = sdl_key(event.physical_key) {
                    let json = format!(
                        "{{\"kind\":\"key\",\"key\":{key},\"keycode\":{keycode},\"mods\":0}}"
                    );
                    java_server_tick::screen_input(&uuid, &json);
                }
                if let Some(text) = event.text.as_deref() {
                    java_screen_chars(&uuid, text);
                }
                true
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                java_screen_chars(&uuid, text);
                true
            }
            _ => false,
        }
    }


    /// A key while playing goes to the mods' own bindings (HorizonClient's `bind` input).
    pub(in crate::game) fn java_bound_key_event(&mut self, event: &winit::event::WindowEvent) {
        use winit::event::{ElementState, WindowEvent};
        let WindowEvent::KeyboardInput { event: key, .. } = event else {
            return;
        };
        if self.screen != Screen::Playing || self.title.is_some() {
            return;
        }
        if !java_server_tick::installed() {
            return;
        }
        let Some((scancode, keycode)) = sdl_key(key.physical_key) else {
            return;
        };
        if self.java_bound_keys.is_none() {
            self.java_bound_keys = Some(java_server_tick::bound_keys());
        }
        if !self
            .java_bound_keys
            .as_ref()
            .is_some_and(|keys| keys.contains(&scancode))
        {
            return;
        }
        if self.java_local_uuid.is_none() {
            self.java_local_uuid = java_server_tick::main_player();
        }
        let Some(uuid) = self.java_local_uuid.clone() else {
            return;
        };
        let down = key.state == ElementState::Pressed;
        let json = format!(
            "{{\"kind\":\"bind\",\"key\":{scancode},\"keycode\":{keycode},\"down\":{down},\"mods\":0}}"
        );
        java_server_tick::screen_input(&uuid, &json);
    }


    /// The online player with that hyphenated UUID.
    fn java_player(&self, uuid: &str) -> Option<mod_api::PlayerRef> {
        let wanted = u128::from_str_radix(&uuid.replace('-', ""), 16).ok()?;
        self.native_server_players()
            .into_iter()
            .find(|player| player.uuid() == wanted)
    }
}

fn json_u32(value: &serde_json::Value, key: &str) -> Option<u32> {
    value.get(key)?.as_u64().and_then(|v| u32::try_from(v).ok())
}

fn json_f32(value: &serde_json::Value, key: &str) -> Option<f32> {
    value.get(key)?.as_f64().map(|v| v as f32)
}

fn json_color_opt(value: &serde_json::Value, key: &str) -> Option<u32> {
    let argb = value.get(key)?.as_i64()? as i32 as u32;
    Some(horizon_client::hud::rgba(
        ((argb >> 16) & 255) as u8,
        ((argb >> 8) & 255) as u8,
        (argb & 255) as u8,
        ((argb >> 24) & 255) as u8,
    ))
}

fn json_color(value: &serde_json::Value, key: &str) -> u32 {
    json_color_opt(value, key).unwrap_or(u32::MAX)
}

/// The GUI atlas's key for a texture path: "minecraft:textures/gui/sprites/x.png"
/// is packed as "gui/sprites/x", another namespace keeps its prefix.
fn atlas_name(texture: &str) -> Option<String> {
    let (namespace, path) = texture.split_once(':').unwrap_or(("minecraft", texture));
    let path = path.strip_prefix("textures/")?.strip_suffix(".png")?;
    Some(if namespace == "minecraft" {
        path.to_owned()
    } else {
        format!("{namespace}:{path}")
    })
}

/// An op's pose as [m00, m01, m10, m11, m20, m21], absent when it has none.
fn java_pose(op: &serde_json::Value) -> Option<[f32; 6]> {
    let pose = op.get("pose")?.as_array()?;
    let mut matrix = [0.0f32; 6];
    if pose.len() != matrix.len() {
        return None;
    }
    for (slot, value) in matrix.iter_mut().zip(pose) {
        *slot = value.as_f64()? as f32;
    }
    Some(matrix)
}

/// The op's rectangle after an axis-aligned pose; None when it is rotated or skewed.
fn op_rect(op: &serde_json::Value) -> Option<(f32, f32, f32, f32)> {
    let x0 = json_f32(op, "x0")?;
    let y0 = json_f32(op, "y0")?;
    let x1 = json_f32(op, "x1")?;
    let y1 = json_f32(op, "y1")?;
    let Some([m00, m01, m10, m11, m20, m21]) = java_pose(op) else {
        return Some((x0, y0, x1, y1));
    };
    if m01.abs() > 1e-4 || m10.abs() > 1e-4 || m00 <= 0.0 || m11 <= 0.0 {
        return None;
    }
    Some((
        m00 * x0 + m20,
        m11 * y0 + m21,
        m00 * x1 + m20,
        m11 * y1 + m21,
    ))
}

/// The op's rectangle's four corners under any pose.
fn op_corners(op: &serde_json::Value) -> Option<[[f32; 2]; 4]> {
    let x0 = json_f32(op, "x0")?;
    let y0 = json_f32(op, "y0")?;
    let x1 = json_f32(op, "x1")?;
    let y1 = json_f32(op, "y1")?;
    let Some([m00, m01, m10, m11, m20, m21]) = java_pose(op) else {
        return Some([[x0, y0], [x1, y0], [x1, y1], [x0, y1]]);
    };
    let at = |x: f32, y: f32| [m00 * x + m10 * y + m20, m01 * x + m11 * y + m21];
    Some([at(x0, y0), at(x1, y0), at(x1, y1), at(x0, y1)])
}

/// One tooltip line (a chat component or a plain string) as text.
fn json_component(value: &serde_json::Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        return Some(text.to_owned());
    }
    let mut out = String::new();
    collect_json_text(value, &mut out);
    (!out.is_empty()).then_some(out)
}


fn json_text(value: &serde_json::Value) -> Option<String> {
    if let Some(text) = value.get("text").and_then(|v| v.as_str()) {
        return Some(text.to_owned());
    }
    if let Some(component) = value.get("json") {
        let mut out = String::new();
        collect_json_text(component, &mut out);
        return Some(out);
    }
    None
}

fn collect_json_text(value: &serde_json::Value, out: &mut String) {
    match value {
        serde_json::Value::String(text) => out.push_str(text),
        serde_json::Value::Array(items) => {
            for item in items {
                collect_json_text(item, out);
            }
        }
        serde_json::Value::Object(map) => {
            if let Some(text) = map.get("text").and_then(|v| v.as_str()) {
                out.push_str(text);
            } else if let Some(key) = map.get("translate").and_then(|v| v.as_str()) {
                out.push_str(key);
            }
            for key in ["extra", "with"] {
                if let Some(value) = map.get(key) {
                    collect_json_text(value, out);
                }
            }
        }
        _ => {}
    }
}

fn decode_base64(text: &str) -> Option<Vec<u8>> {
    fn digit(byte: u8) -> Option<u8> {
        match byte {
            b'A'..=b'Z' => Some(byte - b'A'),
            b'a'..=b'z' => Some(byte - b'a' + 26),
            b'0'..=b'9' => Some(byte - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut bits = 0u32;
    let mut count = 0u32;
    for byte in text.bytes() {
        if byte == b'=' {
            break;
        }
        if byte.is_ascii_whitespace() {
            continue;
        }
        bits = (bits << 6) | u32::from(digit(byte)?);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push(((bits >> count) & 255) as u8);
        }
    }
    Some(out)
}


/// One line of a Java screen's size input: its GUI size, GUI scale and pixel size.
fn java_screen_size_json(size: [u32; 2], scale: u32, framebuffer: [u32; 2]) -> String {
    format!(
        "{{\"kind\":\"size\",\"width\":{},\"height\":{},\"scale\":{},\"px_w\":{},\"px_h\":{}}}",
        size[0], size[1], scale, framebuffer[0], framebuffer[1]
    )
}

/// Typed text as char inputs (a codepoint each); control characters do not type.
fn java_screen_chars(uuid: &str, text: &str) {
    for c in text.chars().filter(|c| !c.is_control()) {
        let json = format!("{{\"kind\":\"char\",\"char\":{}}}", c as u32);
        java_server_tick::screen_input(uuid, &json);
    }
}

/// A key as SDL's scancode and keycode, which the headless client reads (its screens and
/// the mods' bindings): letters, digits, function keys, punctuation and the editing and
/// navigation keys.
fn sdl_key(physical: winit::keyboard::PhysicalKey) -> Option<(i32, i32)> {
    use winit::keyboard::{KeyCode, PhysicalKey};
    let PhysicalKey::Code(code) = physical else {
        return None;
    };
    Some(match code {
        KeyCode::KeyA => (4, 97),
        KeyCode::KeyB => (5, 98),
        KeyCode::KeyC => (6, 99),
        KeyCode::KeyD => (7, 100),
        KeyCode::KeyE => (8, 101),
        KeyCode::KeyF => (9, 102),
        KeyCode::KeyG => (10, 103),
        KeyCode::KeyH => (11, 104),
        KeyCode::KeyI => (12, 105),
        KeyCode::KeyJ => (13, 106),
        KeyCode::KeyK => (14, 107),
        KeyCode::KeyL => (15, 108),
        KeyCode::KeyM => (16, 109),
        KeyCode::KeyN => (17, 110),
        KeyCode::KeyO => (18, 111),
        KeyCode::KeyP => (19, 112),
        KeyCode::KeyQ => (20, 113),
        KeyCode::KeyR => (21, 114),
        KeyCode::KeyS => (22, 115),
        KeyCode::KeyT => (23, 116),
        KeyCode::KeyU => (24, 117),
        KeyCode::KeyV => (25, 118),
        KeyCode::KeyW => (26, 119),
        KeyCode::KeyX => (27, 120),
        KeyCode::KeyY => (28, 121),
        KeyCode::KeyZ => (29, 122),
        KeyCode::Digit1 => (30, 49),
        KeyCode::Digit2 => (31, 50),
        KeyCode::Digit3 => (32, 51),
        KeyCode::Digit4 => (33, 52),
        KeyCode::Digit5 => (34, 53),
        KeyCode::Digit6 => (35, 54),
        KeyCode::Digit7 => (36, 55),
        KeyCode::Digit8 => (37, 56),
        KeyCode::Digit9 => (38, 57),
        KeyCode::Digit0 => (39, 48),
        KeyCode::F1 => (58, 0x4000_003A),
        KeyCode::F2 => (59, 0x4000_003B),
        KeyCode::F3 => (60, 0x4000_003C),
        KeyCode::F4 => (61, 0x4000_003D),
        KeyCode::F5 => (62, 0x4000_003E),
        KeyCode::F6 => (63, 0x4000_003F),
        KeyCode::F7 => (64, 0x4000_0040),
        KeyCode::F8 => (65, 0x4000_0041),
        KeyCode::F9 => (66, 0x4000_0042),
        KeyCode::F10 => (67, 0x4000_0043),
        KeyCode::F11 => (68, 0x4000_0044),
        KeyCode::F12 => (69, 0x4000_0045),
        KeyCode::Minus => (45, 45),
        KeyCode::Equal => (46, 61),
        KeyCode::BracketLeft => (47, 91),
        KeyCode::BracketRight => (48, 93),
        KeyCode::Backslash => (49, 92),
        KeyCode::Semicolon => (51, 59),
        KeyCode::Quote => (52, 39),
        KeyCode::Backquote => (53, 96),
        KeyCode::Comma => (54, 44),
        KeyCode::Period => (55, 46),
        KeyCode::Slash => (56, 47),
        KeyCode::Escape => (41, 27),
        KeyCode::Enter => (40, 13),
        KeyCode::Backspace => (42, 8),
        KeyCode::Tab => (43, 9),
        KeyCode::Space => (44, 32),
        KeyCode::Delete => (76, 0x4000_004C),
        KeyCode::End => (77, 0x4000_004D),
        KeyCode::Home => (74, 0x4000_004A),
        KeyCode::PageDown => (78, 0x4000_004E),
        KeyCode::PageUp => (75, 0x4000_004B),
        KeyCode::ArrowRight => (79, 0x4000_004F),
        KeyCode::ArrowLeft => (80, 0x4000_0050),
        KeyCode::ArrowDown => (81, 0x4000_0051),
        KeyCode::ArrowUp => (82, 0x4000_0052),
        _ => return None,
    })
}


#[cfg(test)]
mod java_hud_ops_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn vanilla_texture_paths_map_to_gui_atlas_keys() {
        assert_eq!(
            atlas_name("minecraft:textures/gui/sprites/widget/button.png").as_deref(),
            Some("gui/sprites/widget/button")
        );
        assert_eq!(
            atlas_name("appleskin:textures/icons.png").as_deref(),
            Some("appleskin:icons")
        );
        assert_eq!(
            atlas_name("minecraft:textures/block/stone.png").as_deref(),
            Some("block/stone")
        );
        assert_eq!(atlas_name("minecraft:gui/sprites/x.png"), None);
    }

    #[test]
    fn poses_place_rects_and_keep_rotations_out_of_rects() {
        let plain = json!({"x0": 0, "y0": 0, "x1": 10, "y1": 4});
        assert_eq!(op_rect(&plain), Some((0.0, 0.0, 10.0, 4.0)));
        let scaled = json!({
            "x0": 1, "y0": 2, "x1": 3, "y1": 5,
            "pose": [2.0, 0.0, 0.0, 3.0, 10.0, 20.0]
        });
        assert_eq!(op_rect(&scaled), Some((12.0, 26.0, 16.0, 35.0)));
        let turned = json!({
            "x0": 0, "y0": 0, "x1": 1, "y1": 1,
            "pose": [0.0, 1.0, -1.0, 0.0, 0.0, 0.0]
        });
        assert_eq!(op_rect(&turned), None);
        assert_eq!(
            op_corners(&turned),
            Some([[0.0, 0.0], [0.0, 1.0], [-1.0, 1.0], [-1.0, 0.0]])
        );
    }

    #[test]
    fn tooltip_lines_read_components_and_plain_strings() {
        let line = json!({"text": "Hello", "extra": [{"text": ", world"}]});
        assert_eq!(json_component(&line).as_deref(), Some("Hello, world"));
        assert_eq!(json_component(&json!("plain")).as_deref(), Some("plain"));
    }
}

#[cfg(test)]
mod java_screen_tests {
    use super::*;

    #[test]
    fn size_input_names_gui_and_pixel_sizes() {
        let value: serde_json::Value =
            serde_json::from_str(&java_screen_size_json([427, 240], 3, [1281, 720])).unwrap();
        assert_eq!(value["kind"], "size");
        assert_eq!(value["width"], 427);
        assert_eq!(value["height"], 240);
        assert_eq!(value["scale"], 3);
        assert_eq!(value["px_w"], 1281);
        assert_eq!(value["px_h"], 720);
    }

    #[test]
    fn editing_and_navigation_keys_use_sdl_codes() {
        use winit::keyboard::{KeyCode, PhysicalKey};
        assert_eq!(sdl_key(PhysicalKey::Code(KeyCode::Escape)), Some((41, 27)));
        assert_eq!(sdl_key(PhysicalKey::Code(KeyCode::Backspace)), Some((42, 8)));
        assert_eq!(
            sdl_key(PhysicalKey::Code(KeyCode::ArrowUp)),
            Some((82, 0x4000_0052))
        );
        assert_eq!(sdl_key(PhysicalKey::Code(KeyCode::KeyA)), Some((4, 97)));
        assert_eq!(sdl_key(PhysicalKey::Code(KeyCode::F1)), Some((58, 0x4000_003A)));
        assert_eq!(sdl_key(PhysicalKey::Code(KeyCode::Slash)), Some((56, 47)));
    }
}

