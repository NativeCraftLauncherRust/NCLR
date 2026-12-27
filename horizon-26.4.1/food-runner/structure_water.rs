use horizon_core::nbt::Tag;
use horizon_world::{
    fluid::{FluidKind, FluidState},
    heightmap::HeightmapType,
    registry::{BlockRegistry, BlockStateId},
    worldgen::{
        anchor::WorldGenerationContext,
        feature::FeatureWorld,
        placement::{PlacementContext, PlacementQueryError},
        structure::{
            Rotation, StateTransforms, StructureResources,
            processor::{PlaceSettings, place_in_world},
            template::StructureTemplate,
        },
    },
};
use std::path::Path;

type Pos = [i32; 3];
const AT: Pos = [1, 64, 1];

struct Cell {
    state: BlockStateId,
    water: Option<Pos>,
    ticks: Vec<(Pos, FluidKind, i32)>,
}

impl FeatureWorld for Cell {
    type Error = ();
    fn block(&mut self, pos: Pos) -> Result<BlockStateId, ()> {
        assert_eq!(pos, AT);
        Ok(self.state)
    }
    fn set_block(&mut self, pos: Pos, state: BlockStateId, _: i32) -> Result<bool, ()> {
        assert_eq!(pos, AT);
        self.state = state;
        Ok(true)
    }
}

impl PlacementContext for Cell {
    fn generation(&self) -> WorldGenerationContext {
        WorldGenerationContext {
            min_y: -64,
            height: 384,
            sea_level: 63,
        }
    }
    fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
        Ok(-64)
    }
    fn height(&mut self, _: HeightmapType, _: i32, _: i32) -> Result<i32, PlacementQueryError> {
        Err(PlacementQueryError::Unavailable)
    }
    fn block_state(&mut self, pos: Pos) -> Result<BlockStateId, PlacementQueryError> {
        Ok(self.block(pos).unwrap())
    }
    fn fluid_state(&mut self, pos: Pos) -> Result<FluidState, PlacementQueryError> {
        Ok(if self.water == Some(pos) {
            FluidState::WATER
        } else {
            FluidState::EMPTY
        })
    }
    fn schedule_fluid_tick(
        &mut self,
        pos: Pos,
        kind: FluidKind,
        delay: i32,
    ) -> Result<(), PlacementQueryError> {
        self.ticks.push((pos, kind, delay));
        Ok(())
    }
}

pub fn check(path: &Path, registry: &'static BlockRegistry, version: &str) {
    let dir = path.join("worldgen");
    let data = std::fs::read_to_string(dir.join("blocks/structure-blocks.json")).unwrap();
    let transforms = StateTransforms::from_json(&data, registry.len()).unwrap();
    let xyz = |v| Tag::List(vec![Tag::Int(v); 3]);
    let block = Tag::Compound([("state".into(), Tag::Int(0)), ("pos".into(), xyz(0))].into());
    let palette =
        Tag::Compound([("Name".into(), Tag::String("minecraft:oak_fence".into()))].into());
    let nbt = Tag::Compound(
        [
            ("size".into(), xyz(1)),
            ("blocks".into(), Tag::List(vec![block])),
            ("palette".into(), Tag::List(vec![palette])),
        ]
        .into(),
    );
    let template = StructureTemplate::from_nbt(&nbt, registry, &transforms);
    let resources = StructureResources::new(
        registry,
        transforms,
        &dir.join("structure"),
        Default::default(),
        &Default::default(),
    );
    let delay = i32::from(crate::baseline_rules::fluid_ticks()[0]);
    for (water, enabled) in [
        (Some(AT), true),
        (Some([2, 64, 1]), true),
        (None, true),
        (Some(AT), false),
    ] {
        let mut cell = Cell {
            state: registry.default_state("minecraft:air").unwrap(),
            water,
            ticks: vec![],
        };
        let mut settings = PlaceSettings::new(Rotation::None);
        settings.known_shape = true;
        settings.waterlogging = enabled;
        assert!(
            place_in_world(
                &mut cell,
                &resources,
                &template,
                AT,
                AT,
                &mut settings,
                None,
                3
            )
            .unwrap()
        );
        let wet = water.is_some() && enabled;
        let state = registry.state(cell.state).unwrap();
        assert_eq!(state.name, "minecraft:oak_fence");
        assert_eq!(state.properties["waterlogged"], wet.to_string());
        assert_eq!(
            cell.ticks,
            if wet {
                vec![(AT, FluidKind::Water, delay)]
            } else {
                vec![]
            }
        );
    }
    println!("PASS {version} structure water direct, adjacent, dry and disabled delay {delay}");
}
