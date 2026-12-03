//! Built-in original maps (text grids, SPEC §5.2).

use crate::map::MapDef;

pub const MAP_SOURCES: &[&str] = &[
    include_str!("../maps/01_bunker.map"),
    include_str!("../maps/02_crossroads.map"),
    include_str!("../maps/03_foundry.map"),
    include_str!("../maps/04_long_hall.map"),
    include_str!("../maps/05_courtyard.map"),
    include_str!("../maps/06_labyrinth.map"),
];

pub fn count() -> usize {
    MAP_SOURCES.len()
}

pub fn load(i: usize) -> MapDef {
    MapDef::parse(MAP_SOURCES[i % MAP_SOURCES.len()]).expect("built-in map parses")
}

pub fn name(i: usize) -> String {
    load(i).name
}
