use horizon_core::{position::BlockPos, random::LegacyRandom};
use horizon_world::{
    level::{flags, Behaviours, BlockEntityNeighbors, LevelAccess, Ticks},
    registry::{BlockRegistry, BlockStateId},
};
use std::collections::HashMap;

struct TestLevel {
    cells: HashMap<BlockPos, BlockStateId>,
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
        1234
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
    println!("PASS {version} liquid placement and blue ice neighbor updates");
}
