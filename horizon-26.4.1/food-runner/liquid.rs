use horizon_core::{position::BlockPos, random::LegacyRandom};
use horizon_world::{
    level::{flags, Behaviours, BlockEntityNeighbors, LevelAccess, Ticks},
    registry::{BlockRegistry, BlockStateId},
};
use std::collections::HashMap;

#[path = "structure_water.rs"]
pub mod structure_water;

struct TestLevel {
    cells: HashMap<BlockPos, BlockStateId>,
    time: i64,
    air: BlockStateId,
    random: LegacyRandom,
}

impl BlockEntityNeighbors for TestLevel {}
impl LevelAccess for TestLevel {
    fn block_state(&self, pos: BlockPos) -> BlockStateId {
        self.cells.get(&pos).copied().unwrap_or(self.air)
    }

    fn set_raw(&mut self, pos: BlockPos, state: BlockStateId) -> Option<BlockStateId> {
        if !self.is_loaded(pos) || self.block_state(pos) == state {
            return None;
        }
        Some(self.cells.insert(pos, state).unwrap_or(self.air))
    }

    fn is_loaded(&self, pos: BlockPos) -> bool {
        pos.chunk() == BlockPos::new(8, 64, 8).chunk()
    }

    fn random(&mut self) -> &mut LegacyRandom {
        &mut self.random
    }

    fn game_time(&self) -> i64 {
        self.time
    }
}

pub fn check(sim: &Behaviours, registry: &BlockRegistry, version: &str) {
    let id = |name: &str| {
        registry
            .default_state(&format!("minecraft:{name}"))
            .unwrap()
    };
    let pos = BlockPos::new(8, 64, 8);
    for neighbor in ["stone", "blue_ice"] {
        let mut ticks = Ticks::new(1234);
        ticks.add_empty_chunk(pos.chunk()).unwrap();
        let mut level = TestLevel {
            time: 1234,
            air: id("air"),
            random: LegacyRandom::new(1234),
            cells: HashMap::from([
                (BlockPos::new(8, 63, 8), id("stone")),
                (BlockPos::new(9, 64, 8), id(neighbor)),
            ]),
        };
        assert!(sim.set_block(&mut level, &mut ticks, pos, id("water"), flags::UPDATE_ALL));
        let expected = if version == "26.4.1" && neighbor == "blue_ice" {
            "brittle_ice"
        } else {
            "water"
        };
        assert_eq!(
            level.block_state(pos),
            id(expected),
            "{version} water next to {neighbor}"
        );
    }
    let custom = std::env::var_os("NCLR_CUSTOM_FLUID_TEST").is_some();
    let expected = match (custom, version) {
        (true, "26.3") => [3, 11, 6],
        (true, "26.4.1") => [7, 15, 8],
        _ => [5, 30, 10],
    };
    assert_eq!(crate::baseline_rules::fluid_ticks(), expected);
    // A horizontal neighbour update schedules a water tick on a bubble column.
    // Inspect the serialized queue, including the delay relative to game time.
    {
        let mut ticks = Ticks::new(1234);
        ticks.add_empty_chunk(pos.chunk()).unwrap();
        let mut level = TestLevel {
            time: 1234,
            air: id("air"),
            random: LegacyRandom::new(1234),
            cells: HashMap::from([
                (pos, id("bubble_column")),
                (BlockPos::new(8, 63, 8), id("soul_sand")),
            ]),
        };
        let side = BlockPos::new(9, 64, 8);
        assert!(sim.set_block(&mut level, &mut ticks, side, id("stone"), flags::UPDATE_ALL));
        let queued = ticks.remove_chunk(pos.chunk()).1.unwrap().pack(level.time);
        let water = queued.iter().find(|tick| tick.pos == pos).expect("missing bubble column update");
        assert_eq!(water.delay, i32::from(expected[0]));
        println!("PASS {version} saved bubble column water delay {}", water.delay);
    }
    assert_eq!(
        horizon_world::level::fluid_tick_delay(sim.fluid(id("lava")).kind(), true, || None),
        i32::from(expected[2])
    );
    for (name, delay) in [("water", expected[0]), ("lava", expected[1])] {
        let mut ticks = Ticks::new(1234);
        ticks.add_empty_chunk(pos.chunk()).unwrap();
        let mut level = TestLevel {
            time: 1234,
            air: id("air"),
            random: LegacyRandom::new(1234),
            cells: HashMap::new(),
        };
        let below = BlockPos::new(8, 63, 8);
        assert!(sim.set_block(&mut level, &mut ticks, pos, id(name), flags::UPDATE_ALL));
        for elapsed in 1..=delay {
            level.time += 1;
            ticks.begin_handling_tick();
            sim.tick_scheduled(&mut level, &mut ticks);
            sim.run_block_events(&mut level, &mut ticks);
            ticks.end_handling_tick();
            if elapsed < delay {
                assert_eq!(level.block_state(below), level.air, "{name} flowed early");
            }
        }
        let flow = sim.fluid(level.block_state(below));
        assert!(
            flow.falling(),
            "{version} {name} did not flow after {delay} ticks"
        );
        assert!(flow.kind().same_family(sim.fluid(id(name)).kind()));
    }
    println!("PASS {version} scheduled fluid ticks {expected:?}");
    println!("PASS {version} liquid placement and blue ice neighbor updates");
}
