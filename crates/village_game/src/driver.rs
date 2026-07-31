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

/// The one save slot the Cottage fixture uses.
pub(crate) const SAVE_SLOT: &str = "cottage";

/// Where saves are kept. Native writes a file beside the executable's data
/// directory; the web build uses localStorage, which is all it has.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn save_store() -> vellum_save::FileStore {
    vellum_save::FileStore::new(save_root())
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn save_root() -> std::path::PathBuf {
    std::env::var_os("THE_USUAL_SAVE_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| workspace_root().join("saves"))
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn save_store() -> vellum_save::LocalStorage {
    vellum_save::LocalStorage::new("the-usual")
}

/// F5 saves the evening, F9 restores it. Both report through the ordinary
/// order-feedback line, so a refusal is read the same way a rejected order is.
pub(crate) fn save_and_load(
    keys: Res<ButtonInput<KeyCode>>,
    omniscient: Res<OmniscientMode>,
    mut driver: ResMut<SimulationDriver>,
    mut order: ResMut<OrderState>,
) {
    if keys.just_pressed(KeyCode::F5) {
        let outcome = vellum_save::save(&save_store(), SAVE_SLOT, &driver.simulation.save());
        order.receipt = Some(match outcome {
            Ok(()) => "Saved.".to_owned(),
            Err(error) => format!("Could not save: {error}"),
        });
        return;
    }
    if !keys.just_pressed(KeyCode::F9) {
        return;
    }
    order.receipt = Some(match load_saved_village() {
        Ok(Some(simulation)) => {
            driver.current = project(&simulation, omniscient.0);
            driver.previous = driver.current.clone();
            driver.simulation = simulation;
            "Loaded.".to_owned()
        }
        Ok(None) => "There is no saved evening yet.".to_owned(),
        Err(message) => message,
    });
}

/// Reads the slot and rebuilds a village from it. Content is loaded fresh and
/// checked against the save's digest, so a save made against a different
/// cottage is refused with a reason rather than restored into walls.
fn load_saved_village() -> Result<Option<Simulation>, String> {
    let stored: Option<village_sim::CottageSave> = vellum_save::load(&save_store(), SAVE_SLOT)
        .map_err(|error| match error {
            Ok(load) => format!("Could not read the save: {load}"),
            Err(store) => format!("Could not reach the save: {store}"),
        })?;
    let Some(stored) = stored else {
        return Ok(None);
    };
    Simulation::restore(cottage_content(), stored)
        .map(Some)
        .map_err(|error| format!("Could not load: {error}"))
}

/// Whether the client is showing the omniscient developer view. Presentation
/// state: it selects which projection to ask for, and never reaches the
/// simulation.
#[derive(Default, Resource)]
pub(crate) struct OmniscientMode(pub(crate) bool);

/// F3 toggles the developer view. Switching re-projects immediately rather
/// than waiting for the next simulation tick, so the change is visible at once.
pub(crate) fn toggle_omniscient_mode(
    keys: Res<ButtonInput<KeyCode>>,
    mut omniscient: ResMut<OmniscientMode>,
    mut driver: ResMut<SimulationDriver>,
) {
    if !keys.just_pressed(KeyCode::F3) {
        return;
    }
    omniscient.0 = !omniscient.0;
    driver.current = project(&driver.simulation, omniscient.0);
}

/// Asks the simulation for whichever projection the client is entitled to.
/// These are two distinct methods on the simulation, so an ordinary frame has
/// no way to reach the omniscient one by accident.
fn project(simulation: &Simulation, omniscient: bool) -> CottageSnapshot {
    if omniscient {
        simulation.developer_snapshot()
    } else {
        simulation.cottage_snapshot()
    }
}

pub(crate) fn advance_simulation(
    time: Res<Time>,
    omniscient: Res<OmniscientMode>,
    mut driver: ResMut<SimulationDriver>,
) {
    driver.tick_timer.tick(time.delta());
    // `just_finished()` remains true until the next `tick` call. A `while`
    // around it therefore never exits on the first 250 ms simulation tick.
    // Bevy records exactly how many intervals elapsed in this frame instead.
    for _ in 0..driver.tick_timer.times_finished_this_tick() {
        driver.previous = driver.current.clone();
        driver.simulation.advance_tick();
        driver.current = project(&driver.simulation, omniscient.0);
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
            + place_offset(previous.position.place);
        let to = tile_to_world(current.position.x, current.position.y)
            + place_offset(current.position.place);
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
