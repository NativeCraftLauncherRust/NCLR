use super::*;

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
        if horizon_client::java_server_tick::installed() && self.java_chat.len() < 256 {
            self.java_chat.push((hyphenated(sender), text.to_owned()));
        }
    }

    /// Hands the tick to the Java mod bridge, if one is installed: every placed
    /// player as the mods see them, then the lines the mods sent. Called after the
    /// last level ticked, inside the server thread; no bridge means one check.
    pub(in crate::game) fn java_server_tick(&mut self, server: bool, running: bool) {
        if !server || !horizon_client::java_server_tick::installed() {
            return;
        }
        let players: Vec<horizon_client::java_server_tick::JavaPlayer> = self
            .lan
            .as_ref()
            .map(|host| {
                host.hub
                    .online_players()
                    .map(|guest| horizon_client::java_server_tick::JavaPlayer {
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
                    })
                    .collect()
            })
            .unwrap_or_default();
        if !running && players.is_empty() {
            return;
        }
        self.java_tick = self.java_tick.wrapping_add(1);
        let tick = horizon_client::java_server_tick::JavaTick {
            number: self.java_tick,
            dedicated: self.is_dedicated_server(),
            world: self.world_root.clone(),
            players,
            chat: std::mem::take(&mut self.java_chat),
        };
        // The bridge's own lock is released when `tick` returns: what it asked for
        // reaches the game here.
        for line in horizon_client::java_server_tick::tick(tick) {
            self.java_line(line);
        }
    }

    /// Delivers one line a mod sent.
    fn java_line(&mut self, line: horizon_client::java_server_tick::JavaLine) {
        use horizon_client::java_server_tick::JavaLine;
        use horizon_client::text::Text;
        match line {
            JavaLine::Broadcast(text) => self.native_broadcast(Text::literal(text)),
            JavaLine::Tell { uuid, text } => {
                let Some(player) = self.java_player(&uuid) else {
                    return;
                };
                self.player_tell(player, Text::literal(text));
            }
            JavaLine::Overlay { uuid, text } => {
                let Some(player) = self.java_player(&uuid) else {
                    return;
                };
                self.player_action_bar(player, Text::literal(text));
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
