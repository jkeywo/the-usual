use bevy::input::{
    mouse::MouseWheel,
    touch::{Touch, Touches},
};
use bevy::prelude::*;

use crate::*;

/// All camera state is a client resource.  Neither following nor floor focus
/// is represented in, or fed back to, the deterministic simulation.
#[derive(Resource)]
pub(crate) struct CottageCamera {
    pub(crate) follow_selected: bool,
    pub(crate) focused_floor: u8,
    pub(crate) zoom: u8,
}

/// Pointer travel (in window pixels) beyond which a right-press or a touch is
/// treated as a drag rather than a click or tap.
pub(crate) const DRAG_SLOP: f32 = 6.0;

/// The maximum gap between two taps, in seconds, for a double-tap.
pub(crate) const DOUBLE_TAP_SECS: f32 = 0.35;

#[derive(Default, Resource)]
pub(crate) struct PanDrag {
    /// Last cursor position while the right button is held, for pan deltas.
    pub(crate) last: Option<Vec2>,
    /// Cursor position where the current right press began; fixed for the
    /// gesture so a pan can be told apart from a click.
    pub(crate) press_origin: Option<Vec2>,
    /// Whether the current right press has travelled far enough to be a pan.
    pub(crate) panned: bool,
}

/// Transient touch-gesture state: one-finger pan, two-finger pinch, and the
/// last tap for double-tap detection.
#[derive(Default, Resource)]
pub(crate) struct TouchInput {
    pub(crate) pan_last: Option<Vec2>,
    pub(crate) pinch_prev: Option<f32>,
    pub(crate) last_tap: Option<(f32, Vec2)>,
}

impl Default for CottageCamera {
    fn default() -> Self {
        Self {
            follow_selected: false,
            focused_floor: 0,
            // Start wide enough to read the cottage as a room rather than a
            // wall-to-wall field of 32px tiles.
            zoom: 1,
        }
    }
}

#[derive(Component)]
pub(crate) struct CottageCameraEntity;

pub(crate) fn update_camera_controls(
    mut controls: ResMut<CottageCamera>,
    buttons: Query<(&Interaction, &CameraControlButton), Changed<Interaction>>,
) {
    for (interaction, button) in &buttons {
        if *interaction != Interaction::Pressed {
            continue;
        }
        match *button {
            CameraControlButton::Follow => controls.follow_selected = !controls.follow_selected,
            CameraControlButton::Floor(floor) => {
                controls.focused_floor = floor;
                // A manual floor choice is an explicit request to explore,
                // rather than to remain locked onto the selected newcomer.
                controls.follow_selected = false;
            }
        }
    }
}

pub(crate) fn update_camera_control_labels(
    controls: Res<CottageCamera>,
    mut labels: Query<&mut Text, With<FollowButtonText>>,
) {
    if !controls.is_changed() {
        return;
    }
    for mut label in &mut labels {
        label.0 = format!(
            "Follow selected: {}",
            if controls.follow_selected {
                "on"
            } else {
                "off"
            }
        );
    }
}

/// Right-drag pans the view. The wheel moves through only integral display
/// magnifications (1x–4x), so a source pixel is never filtered into a partial
/// display pixel.
pub(crate) fn pan_and_zoom_camera(
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window>,
    mut wheel: MessageReader<MouseWheel>,
    mut drag: ResMut<PanDrag>,
    mut controls: ResMut<CottageCamera>,
    mut camera: Query<(&mut Transform, &mut Projection), With<CottageCameraEntity>>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let Ok((mut transform, mut projection)) = camera.single_mut() else {
        return;
    };

    let scroll: f32 = wheel.read().map(|event| event.y).sum();
    if scroll != 0.0 {
        controls.zoom = bounded_zoom(controls.zoom, scroll);
    }
    if let Projection::Orthographic(orthographic) = &mut *projection {
        orthographic.scale = 1.0 / f32::from(controls.zoom);
    }

    let cursor = window.cursor_position();
    if mouse.just_pressed(MouseButton::Right) {
        drag.last = cursor;
        drag.press_origin = cursor;
        drag.panned = false;
    }
    if mouse.pressed(MouseButton::Right)
        && let (Some(previous), Some(current)) = (drag.last, cursor)
    {
        let delta = current - previous;
        // Projection scale maps viewport pixels into world pixels here.
        transform.translation.x =
            (transform.translation.x - delta.x / f32::from(controls.zoom)).round();
        transform.translation.y =
            (transform.translation.y + delta.y / f32::from(controls.zoom)).round();
        drag.last = Some(current);
        // Compare against the fixed press origin, not the last frame, so any
        // real drag latches `panned` and suppresses the click-to-move.
        if let Some(origin) = drag.press_origin
            && origin.distance(current) > DRAG_SLOP
        {
            drag.panned = true;
            controls.follow_selected = false;
        }
    }
    if mouse.just_released(MouseButton::Right) {
        drag.last = None;
    }
}

pub(crate) fn bounded_zoom(current: u8, scroll: f32) -> u8 {
    let step = if scroll.is_sign_positive() { 1 } else { -1 };
    (i16::from(current) + step).clamp(1, 4) as u8
}

/// The authoritative current position, rather than an interpolated render
/// coordinate, determines which storey a following camera presents.
pub(crate) fn followed_floor(authoritative_floor: u8) -> u8 {
    authoritative_floor.min(1)
}

pub(crate) fn follow_selected_resident(
    mut controls: ResMut<CottageCamera>,
    selected: Res<SelectedResident>,
    driver: Res<SimulationDriver>,
    residents: Query<(&ResidentVisual, &GlobalTransform)>,
    mut camera: Query<&mut Transform, With<CottageCameraEntity>>,
) {
    if !controls.follow_selected {
        return;
    }
    let Some(id) = selected.0 else {
        return;
    };
    let Some(snapshot) = driver
        .current
        .residents
        .iter()
        .find(|resident| resident.id == id)
    else {
        return;
    };
    // A selected resident changes the visible storey as soon as their
    // authoritative snapshot reports arrival through the stair portal.
    controls.focused_floor = followed_floor(snapshot.position.floor);
    let Some((_, resident)) = residents.iter().find(|(visual, _)| visual.id == id) else {
        return;
    };
    let Ok(mut camera) = camera.single_mut() else {
        return;
    };
    camera.translation.x = resident.translation().x.round();
    camera.translation.y = resident.translation().y.round();
}

pub(crate) fn update_resident_floor_layers(
    driver: Res<SimulationDriver>,
    mut layers: Query<(&ResidentVisual, &mut FloorVisual)>,
) {
    for (visual, mut floor) in &mut layers {
        if let Some(resident) = driver
            .current
            .residents
            .iter()
            .find(|resident| resident.id == visual.id)
        {
            floor.0 = resident.position.floor;
        }
    }
}

pub(crate) fn apply_floor_focus(
    controls: Res<CottageCamera>,
    mut visuals: Query<(Ref<FloorVisual>, &mut Visibility)>,
) {
    // A resident's authoritative snapshot can move it through a stair portal
    // while camera focus itself remains unchanged (for example, when follow
    // is off). In that case its `FloorVisual` changes and must immediately
    // receive the current focus visibility as well.
    let floor_changed = visuals.iter().any(|(floor, _)| floor.is_changed());
    if !controls.is_changed() && !floor_changed {
        return;
    }
    for (floor, mut visibility) in &mut visuals {
        *visibility = if floor.0 == controls.focused_floor {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
}

/// One-finger drag pans the view; two-finger pinch steps the integer zoom.
pub(crate) fn touch_pan_and_zoom(
    touches: Res<Touches>,
    mut state: ResMut<TouchInput>,
    mut controls: ResMut<CottageCamera>,
    mut camera: Query<&mut Transform, With<CottageCameraEntity>>,
) {
    let points = touches.iter().map(Touch::position).collect::<Vec<_>>();
    match points.len() {
        1 => {
            state.pinch_prev = None;
            let position = points[0];
            if let Some(previous) = state.pan_last
                && let Ok(mut transform) = camera.single_mut()
            {
                let delta = position - previous;
                let zoom = f32::from(controls.zoom);
                transform.translation.x = (transform.translation.x - delta.x / zoom).round();
                transform.translation.y = (transform.translation.y + delta.y / zoom).round();
                controls.follow_selected = false;
            }
            state.pan_last = Some(position);
        }
        2 => {
            state.pan_last = None;
            let distance = points[0].distance(points[1]);
            match state.pinch_prev {
                None => state.pinch_prev = Some(distance),
                Some(previous) if previous > 0.0 => {
                    let ratio = distance / previous;
                    if ratio > 1.2 {
                        controls.zoom = bounded_zoom(controls.zoom, 1.0);
                        controls.follow_selected = false;
                        state.pinch_prev = Some(distance);
                    } else if ratio < 1.0 / 1.2 {
                        controls.zoom = bounded_zoom(controls.zoom, -1.0);
                        controls.follow_selected = false;
                        state.pinch_prev = Some(distance);
                    }
                }
                Some(_) => state.pinch_prev = Some(distance),
            }
        }
        _ => {
            state.pan_last = None;
            state.pinch_prev = None;
        }
    }
}
