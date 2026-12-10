use super::*;
use horizon_client::hud::HudBatch;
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
        }
    }

    pub(in crate::game) fn draw_java_hud(&self, batch: &mut HudBatch) {
        let Some(frame) = self.java_hud_frame.as_deref() else {
            return;
        };
        let Ok(ops) = serde_json::from_str::<Vec<serde_json::Value>>(frame) else {
            return;
        };
        for op in ops {
            match op.get("op").and_then(|v| v.as_str()) {
                Some("blit") => {
                    let Some(name) = op.get("image").and_then(|v| v.as_str()) else {
                        continue;
                    };
                    let Some((width, height, pixels)) = self.java_hud_images.get(name) else {
                        continue;
                    };
                    let (Some(x0), Some(y0), Some(x1), Some(y1)) = (
                        json_f32(&op, "x0"),
                        json_f32(&op, "y0"),
                        json_f32(&op, "x1"),
                        json_f32(&op, "y1"),
                    ) else {
                        continue;
                    };
                    if x1 <= x0 || y1 <= y0 {
                        continue;
                    }
                    batch.picture_rgba(
                        &self.gui.atlas,
                        name,
                        *width,
                        *height,
                        pixels,
                        x0,
                        y0,
                        x1 - x0,
                        y1 - y0,
                        [
                            json_f32(&op, "u0").unwrap_or(0.0),
                            json_f32(&op, "u1").unwrap_or(1.0),
                            json_f32(&op, "v0").unwrap_or(0.0),
                            json_f32(&op, "v1").unwrap_or(1.0),
                        ],
                        json_color(&op, "color"),
                    );
                }
                Some("rect") => {
                    let (Some(x0), Some(y0), Some(x1), Some(y1)) = (
                        json_f32(&op, "x0"),
                        json_f32(&op, "y0"),
                        json_f32(&op, "x1"),
                        json_f32(&op, "y1"),
                    ) else {
                        continue;
                    };
                    let width = x1 - x0;
                    let height = y1 - y0;
                    if width <= 0.0 || height <= 0.0 {
                        continue;
                    }
                    if let (Some(top), Some(bottom)) =
                        (json_color_opt(&op, "top"), json_color_opt(&op, "bottom"))
                    {
                        batch.fill_gradient(&self.gui.atlas, (x0, y0, width, height), top, bottom);
                    } else {
                        batch.fill(
                            &self.gui.atlas,
                            x0,
                            y0,
                            width,
                            height,
                            json_color(&op, "color"),
                        );
                    }
                }
                Some("text") => {
                    let Some(text) = json_text(&op) else {
                        continue;
                    };
                    let Some(x) = json_f32(&op, "x") else {
                        continue;
                    };
                    let Some(y) = json_f32(&op, "y") else {
                        continue;
                    };
                    let shadow = op.get("shadow").and_then(|v| v.as_bool()).unwrap_or(false);
                    batch.text(
                        &self.gui.atlas,
                        &text,
                        x,
                        y,
                        json_color(&op, "color"),
                        shadow,
                    );
                }
                _ => {}
            }
        }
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
