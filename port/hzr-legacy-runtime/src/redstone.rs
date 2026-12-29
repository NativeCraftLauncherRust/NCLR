//! 1.12.2 redstone signal propagation for levers, buttons, redstone blocks,
//! redstone torches, redstone wire, lamps, doors/trapdoors/gates and pistons.

use crate::registry::BlockStateId;
use crate::world::{BlockPos, World};
use std::collections::{HashMap, VecDeque};

fn block_name(world: &mut World, pos: BlockPos) -> String {
    let state = world.get_block(pos);
    world.registry.block_name(state.block_id()).unwrap_or("").to_string()
}

fn block_meta(world: &mut World, pos: BlockPos) -> u8 {
    world.get_block(pos).meta()
}

/// Whether `pos` holds a 15-strength redstone power source.
pub fn is_power_source(world: &mut World, pos: BlockPos) -> bool {
    let state = world.get_block(pos);
    let Some(name) = world.registry.block_name(state.block_id()).map(|s| s.to_string()) else { return false; };
    match name.as_str() {
        "lever" => state.meta() & 8 != 0,
        "redstone_block" | "redstone_torch" => true,
        "stone_button" | "wooden_button" => state.meta() & 8 != 0,
        _ => false,
    }
}

fn is_wire_name(name: &str) -> bool {
    name == "redstone_wire"
}

fn is_mechanism_name(name: &str) -> bool {
    matches!(name,
        "piston" | "sticky_piston" | "redstone_lamp" | "lit_redstone_lamp" | "wooden_door" | "iron_door"
            | "trapdoor" | "iron_trapdoor" | "fence_gate")
}

const NEIGHBORS_6: [[i32; 3]; 6] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];
const NEIGHBORS_4: [[i32; 3]; 4] = [[1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1]];

fn offset(pos: BlockPos, delta: [i32; 3]) -> BlockPos {
    BlockPos::new(pos.x + delta[0], pos.y + delta[1], pos.z + delta[2])
}

fn piston_direction(facing: u8) -> [i32; 3] {
    match facing & 7 {
        0 => [0, -1, 0],
        1 => [0, 1, 0],
        2 => [0, 0, -1],
        3 => [0, 0, 1],
        4 => [-1, 0, 0],
        _ => [1, 0, 0],
    }
}

fn is_pushable(name: &str) -> bool {
    !name.is_empty() && !matches!(name,
        "air" | "bedrock" | "obsidian" | "end_portal" | "end_portal_frame" | "end_gateway" | "portal"
            | "piston" | "sticky_piston" | "piston_head" | "piston_extension"
            | "chest" | "trapped_chest" | "ender_chest" | "furnace" | "lit_furnace" | "brewing_stand"
            | "sign" | "wall_sign" | "standing_banner" | "wall_banner" | "enchanting_table" | "anvil"
            | "command_block" | "repeating_command_block" | "chain_command_block" | "structure_block")
}

fn extend_piston(world: &mut World, pos: BlockPos, state: BlockStateId, sticky: bool) -> bool {
    let facing = state.meta() & 7;
    let dir = piston_direction(facing);
    let front = offset(pos, dir);
    let mut line: Vec<BlockPos> = Vec::new();
    let mut cursor = front;
    loop {
        if line.len() >= 12 {
            return false;
        }
        let name = block_name(world, cursor);
        if name.is_empty() || name == "air" {
            break;
        }
        if !is_pushable(&name) {
            return false;
        }
        line.push(cursor);
        cursor = offset(cursor, dir);
    }
    // Move the furthest block first, leaving room at the piston face.
    for &block_pos in line.iter().rev() {
        let moved = world.get_block(block_pos);
        let target = offset(block_pos, dir);
        world.set_block(target, moved);
        world.set_block(block_pos, BlockStateId::AIR);
    }
    let head_id = match world.registry.block_id("piston_head") { Some(id) => id, None => return false };
    let head_meta = facing | if sticky { 8 } else { 0 };
    let head_state = world.registry.state_for(head_id, head_meta);
    world.set_block(front, head_state);
    let extended = BlockStateId::from_parts(state.block_id(), facing | 8);
    world.set_block(pos, extended);
    true
}

fn retract_piston(world: &mut World, pos: BlockPos, state: BlockStateId, sticky: bool) {
    let facing = state.meta() & 7;
    let dir = piston_direction(facing);
    let front = offset(pos, dir);
    let front_name = block_name(world, front);
    if front_name == "piston_head" {
        world.set_block(front, BlockStateId::AIR);
        if sticky {
            let beyond = offset(front, dir);
            let beyond_name = block_name(world, beyond);
            if is_pushable(&beyond_name) {
                let pulled = world.get_block(beyond);
                world.set_block(front, pulled);
                world.set_block(beyond, BlockStateId::AIR);
            }
        }
    }
    let retracted = BlockStateId::from_parts(state.block_id(), facing);
    world.set_block(pos, retracted);
}

fn apply_mechanism(world: &mut World, pos: BlockPos, powered: bool) {
    let state = world.get_block(pos);
    let Some(name) = world.registry.block_name(state.block_id()).map(|s| s.to_string()) else { return; };
    match name.as_str() {
        "piston" | "sticky_piston" => {
            let sticky = name == "sticky_piston";
            let extended = state.meta() & 8 != 0;
            if powered && !extended {
                let _ = extend_piston(world, pos, state, sticky);
            } else if !powered && extended {
                retract_piston(world, pos, state, sticky);
            }
        }
        "redstone_lamp" | "lit_redstone_lamp" => {
            let want = if powered { "lit_redstone_lamp" } else { "redstone_lamp" };
            if name != want {
                if let Some(id) = world.registry.block_id(want) {
                    let next = world.registry.state_for(id, state.meta() & 7);
                    world.set_block(pos, next);
                }
            }
        }
        "wooden_door" | "iron_door" => {
            // Both halves share block id; bit 8 distinguishes upper half.
            let lower = if state.meta() & 8 != 0 { offset(pos, [0, -1, 0]) } else { pos };
            let upper = offset(lower, [0, 1, 0]);
            for half in [lower, upper] {
                let half_state = world.get_block(half);
                if half_state.block_id() == state.block_id() {
                    let meta = if powered { half_state.meta() | 4 } else { half_state.meta() & !4 };
                    world.set_block(half, BlockStateId::from_parts(state.block_id(), meta));
                }
            }
        }
        "trapdoor" | "iron_trapdoor" | "fence_gate" => {
            let meta = if powered { state.meta() | 4 } else { state.meta() & !4 };
            world.set_block(pos, BlockStateId::from_parts(state.block_id(), meta));
        }
        _ => {}
    }
}

fn mechanism_powered(world: &mut World, pos: BlockPos, wire_power: &HashMap<BlockPos, i32>, origin: BlockPos) -> bool {
    for delta in NEIGHBORS_6 {
        let neighbor = offset(pos, delta);
        if wire_power.get(&neighbor).copied().unwrap_or(0) > 0 {
            return true;
        }
        if neighbor == origin && is_power_source(world, origin) {
            return true;
        }
        if is_power_source(world, neighbor) {
            return true;
        }
    }
    false
}

/// Recompute the redstone wire network containing/adjacent to `origin` and
/// update every powered mechanism around it (pistons, lamps, doors, gates).
pub fn refresh(world: &mut World, origin: BlockPos) {
    let origin_name = block_name(world, origin);
    let mut wire_nodes: Vec<BlockPos> = Vec::new();
    let mut visited: HashMap<BlockPos, bool> = HashMap::new();
    let mut queue: VecDeque<BlockPos> = VecDeque::new();
    let mut seeds: Vec<BlockPos> = Vec::new();
    if is_wire_name(&origin_name) {
        seeds.push(origin);
    } else {
        for delta in NEIGHBORS_6 {
            let n = offset(origin, delta);
            if is_wire_name(&block_name(world, n)) {
                seeds.push(n);
            }
        }
    }
    for seed in seeds {
        if visited.insert(seed, true).is_none() {
            queue.push_back(seed);
        }
    }
    while let Some(pos) = queue.pop_front() {
        wire_nodes.push(pos);
        if wire_nodes.len() >= 1024 { break; }
        for delta in NEIGHBORS_4 {
            let n = offset(pos, delta);
            if visited.contains_key(&n) { continue; }
            if is_wire_name(&block_name(world, n)) {
                visited.insert(n, true);
                queue.push_back(n);
            }
        }
    }

    // Multi-source BFS on the wire graph: sources give 15, each wire step -1.
    let mut power: HashMap<BlockPos, i32> = HashMap::new();
    let mut power_queue: VecDeque<(BlockPos, i32)> = VecDeque::new();
    for &pos in &wire_nodes {
        let mut sourced = false;
        for delta in NEIGHBORS_6 {
            if is_power_source(world, offset(pos, delta)) {
                sourced = true;
                break;
            }
        }
        if sourced {
            power.insert(pos, 15);
            power_queue.push_back((pos, 15));
        } else {
            power.insert(pos, 0);
        }
    }
    while let Some((pos, level)) = power_queue.pop_front() {
        if level <= 1 { continue; }
        for delta in NEIGHBORS_4 {
            let n = offset(pos, delta);
            if !visited.contains_key(&n) { continue; }
            let next_level = level - 1;
            if power.get(&n).copied().unwrap_or(0) < next_level {
                power.insert(n, next_level);
                power_queue.push_back((n, next_level));
            }
        }
    }
    // Write wire metadata (0..15 = signal strength).
    for (&pos, &level) in &power {
        let state = world.get_block(pos);
        let meta = level.clamp(0, 15) as u8;
        if state.meta() != meta {
            world.set_block(pos, BlockStateId::from_parts(state.block_id(), meta));
        }
    }

    // Update mechanisms adjacent to wires or to the changed source block.
    let mut mechanisms: Vec<BlockPos> = Vec::new();
    let mut seen: HashMap<BlockPos, bool> = HashMap::new();
    let mut consider = |pos: BlockPos| {
        let name = block_name(world, pos);
        if is_mechanism_name(&name) && seen.insert(pos, true).is_none() {
            mechanisms.push(pos);
        }
    };
    for delta in NEIGHBORS_6 { consider(offset(origin, delta)); }
    if is_mechanism_name(&origin_name) { consider(origin); }
    for &wire in &wire_nodes {
        for delta in NEIGHBORS_6 { consider(offset(wire, delta)); }
    }
    for pos in mechanisms {
        let powered = mechanism_powered(world, pos, &power, origin);
        apply_mechanism(world, pos, powered);
    }
}
