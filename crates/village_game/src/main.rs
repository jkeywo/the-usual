//! Read-only Bevy presentation for the Cottage Contention fixture.

use bevy::asset::{AssetMetaCheck, AssetPlugin};
use bevy::prelude::*;

mod camera;
mod driver;
mod orders;
mod scene;
mod ui;

pub(crate) use camera::*;
pub(crate) use driver::*;
pub(crate) use orders::*;
pub(crate) use scene::*;
pub(crate) use ui::*;

fn main() {
    App::new()
        .add_plugins(
            DefaultPlugins
                .set(ImagePlugin::default_nearest())
                .set(AssetPlugin {
                    file_path: asset_root(),
                    // This project ships no `.meta` sidecars — sampling is set
                    // globally by `ImagePlugin::default_nearest()`. Bevy still
                    // probes for one beside every asset, and a web server that
                    // answers a missing path with the index page and a 200
                    // hands back HTML where RON was expected. Bevy then treats
                    // the asset itself as unloadable, so the whole village
                    // renders without sprites, fonts or UI images.
                    meta_check: AssetMetaCheck::Never,
                    ..default()
                })
                // On the web, size Bevy's canvas to its parent (the page body)
                // instead of the winit default 300x150. No-op on desktop.
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        fit_canvas_to_parent: true,
                        ..default()
                    }),
                    ..default()
                }),
        )
        .add_systems(Startup, setup_cottage)
        .add_systems(
            Update,
            (
                (
                    bake_clothing_hues,
                    toggle_omniscient_mode,
                    save_and_load,
                    advance_simulation,
                    interpolate_residents,
                    animate_walking,
                    select_resident_from_sprite,
                    select_resident_from_card,
                    queue_selected_go_to,
                    touch_select_and_move,
                    activate_context_menu_action,
                    dismiss_context_menu,
                    submit_selected_task_cancellation,
                )
                    .chain(),
                (
                    update_camera_controls,
                    update_camera_control_labels,
                    recentre_camera_on_place_change,
                    pan_and_zoom_camera,
                    touch_pan_and_zoom,
                    follow_selected_resident,
                    constrain_camera_to_focused_place,
                    update_resident_floor_layers,
                    update_selected_resident_marker,
                    apply_floor_focus,
                )
                    .chain(),
                (
                    update_clock_text,
                    update_status_card,
                    update_order_feedback,
                    update_order_feedback_text,
                    correct_pending_action_feedback_text,
                    update_cancel_slots,
                    update_semantic_event_feed,
                    update_semantic_event_feed_text,
                    update_context_menu_ui,
                )
                    .chain(),
            )
                .chain(),
        )
        .run();
}

#[cfg(test)]
mod tests;
