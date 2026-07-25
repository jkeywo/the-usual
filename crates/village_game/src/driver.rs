use bevy::prelude::*;
use village_sim::{CottageSnapshot, ScenarioContent, Simulation};

use crate::*;

#[derive(Resource)]
pub(crate) struct SimulationDriver {
    pub(crate) simulation: Simulation,
    pub(crate) previous: CottageSnapshot,
    pub(crate) current: CottageSnapshot,
    pub(crate) tick_timer: Timer,
}

pub(crate) fn advance_simulation(time: Res<Time>, mut driver: ResMut<SimulationDriver>) {
    driver.tick_timer.tick(time.delta());
    // `just_finished()` remains true until the next `tick` call. A `while`
    // around it therefore never exits on the first 250 ms simulation tick.
    // Bevy records exactly how many intervals elapsed in this frame instead.
    for _ in 0..driver.tick_timer.times_finished_this_tick() {
        driver.previous = driver.current.clone();
        driver.simulation.advance_tick();
        driver.current = driver.simulation.cottage_snapshot();
    }
}

pub(crate) fn interpolate_residents(
    driver: Res<SimulationDriver>,
    mut residents: Query<(&ResidentVisual, &mut Transform)>,
) {
    let alpha = driver.tick_timer.fraction();
    for (visual, mut transform) in &mut residents {
        let Some(previous) = driver
            .previous
            .residents
            .iter()
            .find(|resident| resident.id == visual.id)
        else {
            continue;
        };
        let Some(current) = driver
            .current
            .residents
            .iter()
            .find(|resident| resident.id == visual.id)
        else {
            continue;
        };
        let from = tile_to_world(previous.position.x, previous.position.y)
            + floor_offset(previous.position.floor);
        let to = tile_to_world(current.position.x, current.position.y)
            + floor_offset(current.position.floor);
        let position = from.lerp(to, alpha);
        transform.translation.x = position.x;
        transform.translation.y = position.y;
    }
}

pub(crate) fn animate_walking(
    time: Res<Time>,
    driver: Res<SimulationDriver>,
    mut layers: Query<(&ResidentVisual, &WalkFrames, &mut Sprite)>,
) {
    let frame = ((time.elapsed_secs() * 8.0) as usize) % 8;
    for (resident, walk, mut sprite) in &mut layers {
        let Some(previous) = driver
            .previous
            .residents
            .iter()
            .find(|candidate| candidate.id == resident.id)
        else {
            continue;
        };
        let Some(current) = driver
            .current
            .residents
            .iter()
            .find(|candidate| candidate.id == resident.id)
        else {
            continue;
        };
        if previous.position != current.position
            && let Some(atlas) = &mut sprite.texture_atlas
        {
            atlas.index = walk.first_index + frame;
        }
    }
}

/// The authoritative scenario content for the Cottage. On the web there is no
/// filesystem, so the content is compiled in; native builds read the authored
/// files so they can be edited without recompiling the simulation.
#[cfg(target_arch = "wasm32")]
pub(crate) fn cottage_content() -> ScenarioContent {
    ScenarioContent::embedded_cottage_arrival().expect("embedded Cottage content resolves")
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn cottage_content() -> ScenarioContent {
    ScenarioContent::load_cottage_arrival(content_root()).expect("Cottage content loads")
}

/// The Bevy asset root. On the web this is a relative path served alongside the
/// page; native builds point at the workspace `assets` directory.
#[cfg(target_arch = "wasm32")]
pub(crate) fn asset_root() -> String {
    "assets".to_owned()
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn asset_root() -> String {
    workspace_root()
        .join("assets")
        .to_string_lossy()
        .into_owned()
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn content_root() -> std::path::PathBuf {
    workspace_root().join("assets/content")
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn workspace_root() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}
