//! Common interaction methods for both native clients. Keep the upstream calls in order.
macro_rules! shared_start {
    () => {
        pub fn start(&mut self, w: &mut impl HandWorld<Held = H>, pos: [i32; 3], face: u8) -> bool {
            if w.block_action_restricted(pos) || !w.within_border(pos) {
                return false;
            }
            if w.instabuild() {
                if w.destroy_block(pos) {
                    crate::hunger::baseline_rules::observe("block.break", pos);
                }
                self.delay = 5;
            } else if !self.active || !self.same_target(w, pos) {
                let not_air = !w.is_air(pos);
                if not_air && self.progress == 0.0 {
                    w.attack_block(pos);
                }
                if not_air && w.destroy_progress(pos) >= 1.0 {
                    if w.destroy_block(pos) {
                        crate::hunger::baseline_rules::observe("block.break", pos);
                    }
                } else {
                    self.active = true;
                    self.pos = pos;
                    self.face = face;
                    self.item = w.main_hand_key();
                    self.progress = 0.0;
                    self.ticks = 0.0;
                    w.destroy_stage(pos, Some(self.stage()));
                }
            }
            true
        }
    };
}
pub(super) use shared_start;
macro_rules! shared_continue_destroy {
    () => {
        pub fn continue_destroy(
            &mut self,
            w: &mut impl HandWorld<Held = H>,
            pos: [i32; 3],
            face: u8,
        ) -> bool {
            if self.delay > 0 {
                self.delay -= 1;
                return true;
            }
            if w.instabuild() && w.within_border(pos) {
                self.delay = 5;
                if w.destroy_block(pos) {
                    crate::hunger::baseline_rules::observe("block.break", pos);
                }
                return true;
            }
            if !self.same_target(w, pos) {
                return self.start(w, pos, face);
            }
            if w.is_air(pos) {
                self.active = false;
                return false;
            }
            self.progress += w.destroy_progress(pos);
            self.ticks += 1.0;
            if self.progress >= 1.0 {
                self.active = false;
                if w.destroy_block(pos) {
                    crate::hunger::baseline_rules::observe("block.break", pos);
                }
                self.progress = 0.0;
                self.ticks = 0.0;
                self.delay = 5;
            } else if self.face != face {
                self.face = face;
            }
            w.destroy_stage(self.pos, Some(self.stage()));
            true
        }
    };
}
pub(super) use shared_continue_destroy;
macro_rules! shared_start_attack {
    () => {
        pub fn start_attack(&mut self, w: &mut impl HandWorld<Held = H>) -> bool {
            if self.miss_time > 0 || w.hands_busy() {
                return false;
            }
            if w.spectator() {
                return true;
            }
            if !w.item_enabled(Hand::Main) || w.cannot_attack() {
                return false;
            }
            let animation = w.attack_animation();
            if w.piercing_weapon() {
                w.piercing_attack(animation);
                return true;
            }
            let mut end = false;
            let mut miss = false;
            match w.hit() {
                // MultiPlayerGameMode.attack.
                Hit::Entity => {
                    if w.attack_entity() {
                        crate::hunger::baseline_rules::observe("entity.attack", [0; 3]);
                        w.reset_attack_strength();
                        if w.instabuild() {
                            self.destroying.delay = 5;
                        }
                    }
                }
                Hit::Block { pos, face } if !w.is_air(pos) => {
                    self.destroying.start(w, pos, face);
                    end = w.is_air(pos);
                }
                Hit::Block { .. } | Hit::Miss => miss = true,
            }
            if miss {
                if !w.creative() {
                    self.miss_time = 10;
                }
                w.reset_attack_strength();
            }
            w.swing(Hand::Main, animation);
            end
        }
    };
}
pub(super) use shared_start_attack;
macro_rules! shared_start_use_item {
    () => {
        pub fn start_use_item(&mut self, w: &mut impl HandWorld<Held = H>) {
            if self.destroying.active {
                return;
            }
            self.right_click_delay = 4;
            if w.hands_busy() {
                return;
            }
            for hand in Hand::BOTH {
                if !w.item_enabled(hand) {
                    return;
                }
                let animation = w.interact_animation(hand);
                match w.hit() {
                    Hit::Entity => {
                        if !w.entity_within_border() {
                            return;
                        }
                        if let Some(UseResult::Success { swing }) = w.use_on_entity(hand) {
                            if swing {
                                w.swing(hand, animation);
                            }
                            return;
                        }
                    }
                    Hit::Block { .. } => {
                        let count = w.held_count(hand);
                        match w.use_on_block(hand) {
                            UseResult::Success { swing } => {
                                if swing {
                                    w.swing(hand, animation);
                                    if !w.held_empty(hand)
                                        && (w.held_count(hand) != count || w.infinite_materials())
                                    {
                                        w.item_used(hand);
                                        crate::hunger::baseline_rules::observe(
                                            "item.use",
                                            [i32::from(hand == Hand::Off), 0, 0],
                                        );
                                    }
                                }
                                return;
                            }
                            UseResult::Fail => return,
                            UseResult::Pass => {}
                        }
                    }
                    Hit::Miss => {}
                }
                if !w.held_empty(hand)
                    && let UseResult::Success { swing } = w.use_item(hand)
                {
                    if swing {
                        w.swing(hand, animation);
                    }
                    w.item_used(hand);
                    crate::hunger::baseline_rules::observe(
                        "item.use",
                        [i32::from(hand == Hand::Off), 0, 0],
                    );
                    return;
                }
            }
        }
    };
}
pub(super) use shared_start_use_item;
