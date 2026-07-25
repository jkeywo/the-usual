use std::collections::BTreeMap;

use bevy::input::touch::Touches;
use bevy::prelude::*;
use village_sim::{
    ClientPlayerTaskState, CottageSnapshot, DefinitionId, PlayerCommand, PlayerCommandRejection,
    PlayerTaskId, SimId, TilePosition, WorldEvent, WorldEventKind,
};

use crate::camera::TouchInput;
use crate::*;

/// Selection is presentation-only. The simulation remains unaware of it.
#[derive(Default, Resource)]
pub(crate) struct SelectedResident(pub(crate) Option<SimId>);

/// Allocates task IDs in the client only. An allocated ID is retained by the
/// pending order until the simulation publishes its immutable receipt.
#[derive(Default, Resource)]
pub(crate) struct OrderState {
    pub(crate) next_task_id: u64,
    pub(crate) pending: Option<PendingOrder>,
    pub(crate) receipt: Option<String>,
    /// Cancellation outcomes must be remembered after the deferred command
    /// receipt has cleared `pending`: `TaskCancelled` is the semantic event
    /// which tells the player what was actually released.
    pub(crate) cancellation_outcomes: BTreeMap<PlayerTaskId, CancellationOutcome>,
}

#[derive(Clone, Copy)]
pub(crate) struct PendingOrder {
    pub(crate) task: PlayerTaskId,
    pub(crate) action: PendingAction,
    /// The immutable ledger length at submission. A cancellation shares its
    /// task ID with its already accepted order, so only later events can be
    /// its own deferred receipt.
    pub(crate) receipt_start: usize,
}

#[derive(Clone, Copy)]
pub(crate) enum PendingAction {
    Order,
    Cancellation(CancellationOutcome),
}

/// The authoritative task state at the instant the player asked to cancel.
/// It is presentation context only; the cancel command still goes through the
/// simulation and is validated there on its next tick.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CancellationOutcome {
    Queued,
    Active,
    Paused,
}

/// The Cottage fixture contains one authored toilet. This control is
/// agent-first: it never turns the object into a client-side click target.
pub(crate) fn submit_selected_toilet_order(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut buttons: Query<&Interaction, (With<UseToiletButton>, Changed<Interaction>)>,
    selected: Res<SelectedResident>,
    mut driver: ResMut<SimulationDriver>,
    mut order: ResMut<OrderState>,
    mut audio_variation: ResMut<UiAudioVariation>,
) {
    if !buttons
        .iter_mut()
        .any(|interaction| *interaction == Interaction::Pressed)
    {
        return;
    }
    let Some(resident) = selected.0 else {
        order.receipt = Some("Select a newcomer before ordering.".to_owned());
        return;
    };
    if order.pending.is_some() {
        order.receipt = Some("An order is already pending; wait for its receipt.".to_owned());
        return;
    }

    let task = PlayerTaskId(order.next_task_id);
    order.next_task_id += 1;
    driver
        .simulation
        .submit_player_command(PlayerCommand::QueueUseToilet {
            task,
            resident,
            object: DefinitionId::new("object.cottage_toilet"),
            affordance: DefinitionId::new("affordance.use_toilet"),
            priority: 100,
        });
    order.pending = Some(PendingOrder {
        task,
        action: PendingAction::Order,
        receipt_start: driver.simulation.event_ledger().len(),
    });
    order.receipt = None;
    play_ui_click(&mut commands, &asset_server, &mut audio_variation);
}

/// Cancels only work that the immutable snapshot identifies as queued or
/// active for the selected resident.
pub(crate) fn submit_selected_task_cancellation(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    slots: Query<(&Interaction, &CancelTaskSlot), Changed<Interaction>>,
    bindings: Res<CancelBindings>,
    mut driver: ResMut<SimulationDriver>,
    mut order: ResMut<OrderState>,
    mut audio_variation: ResMut<UiAudioVariation>,
) {
    if order.pending.is_some() {
        return;
    }
    let Some(binding) = slots.iter().find_map(|(interaction, slot)| {
        (*interaction == Interaction::Pressed)
            .then(|| bindings.0.get(slot.index).copied().flatten())
            .flatten()
    }) else {
        return;
    };
    driver
        .simulation
        .submit_player_command(PlayerCommand::CancelPlayerTask { task: binding.task });
    order.pending = Some(PendingOrder {
        task: binding.task,
        action: PendingAction::Cancellation(binding.outcome),
        receipt_start: driver.simulation.event_ledger().len(),
    });
    order
        .cancellation_outcomes
        .insert(binding.task, binding.outcome);
    order.receipt = None;
    play_ui_click(&mut commands, &asset_server, &mut audio_variation);
}

/// Projects the selected resident's cancellable player tasks, head first, each
/// paired with the snapshot state that decides its cancellation wording.
pub(crate) fn cancellable_tasks(
    selected: Option<SimId>,
    snapshot: &CottageSnapshot,
) -> Vec<CancelBinding> {
    selected
        .and_then(|id| snapshot.residents.iter().find(|resident| resident.id == id))
        .map(|resident| {
            resident
                .player_tasks
                .iter()
                .map(|task| CancelBinding {
                    task: task.id,
                    outcome: match task.state {
                        ClientPlayerTaskState::Queued => CancellationOutcome::Queued,
                        ClientPlayerTaskState::Active => CancellationOutcome::Active,
                        ClientPlayerTaskState::Paused => CancellationOutcome::Paused,
                    },
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Consumes an immutable receipt exactly once from the simulation's published
/// ledger. The ledger records the receipt in the same advance that validates
/// the command, while simulation systems still observe it next tick through
/// their deferred event path. Receipt handling never changes simulation state.
pub(crate) fn update_order_feedback(mut order: ResMut<OrderState>, driver: Res<SimulationDriver>) {
    consume_order_receipt(&mut order, driver.simulation.event_ledger());
}

pub(crate) fn consume_order_receipt(order: &mut OrderState, events: &[WorldEvent]) {
    let Some(pending) = order.pending else {
        return;
    };
    let Some(receipt) = deferred_receipt(pending, events) else {
        return;
    };
    order.pending = None;
    order.receipt = Some(receipt);
}

pub(crate) fn deferred_receipt(pending: PendingOrder, events: &[WorldEvent]) -> Option<String> {
    events
        .iter()
        .skip(pending.receipt_start)
        .find_map(|event| match &event.kind {
            WorldEventKind::PlayerCommandAccepted { task } if *task == pending.task => {
                Some(format!(
                    "{} #{} accepted.",
                    pending_action_label(pending.action),
                    pending.task.0
                ))
            }
            WorldEventKind::PlayerCommandRejected {
                task: received,
                reason,
            } if *received == pending.task => Some(format!(
                "{} #{} rejected: {reason}.",
                pending_action_label(pending.action),
                pending.task.0,
                reason = rejection_label(*reason)
            )),
            _ => None,
        })
}

pub(crate) fn pending_action_label(action: PendingAction) -> &'static str {
    match action {
        PendingAction::Order => "Order",
        PendingAction::Cancellation(_) => "Cancellation",
    }
}

pub(crate) fn rejection_label(reason: PlayerCommandRejection) -> &'static str {
    match reason {
        PlayerCommandRejection::DuplicateTask => "duplicate task",
        PlayerCommandRejection::InvalidMoveTarget => "unreachable tile",
        PlayerCommandRejection::InvalidUseTarget => "invalid fixture",
        PlayerCommandRejection::ResidentBusy => "resident busy",
        PlayerCommandRejection::UnknownResident => "unknown resident",
        PlayerCommandRejection::UnknownTask => "unknown task",
        PlayerCommandRejection::TaskNotCancellable => "task cannot be cancelled",
    }
}

pub(crate) fn update_order_feedback_text(
    order: Res<OrderState>,
    mut text: Query<&mut Text, With<OrderFeedbackText>>,
) {
    if !order.is_changed() {
        return;
    }
    let Ok(mut text) = text.single_mut() else {
        return;
    };
    text.0 = order.pending.map_or_else(
        || order.receipt.clone().unwrap_or_default(),
        |pending| format!("Order #{} pending…", pending.task.0),
    );
}

pub(crate) fn update_cancel_slots(
    selected: Res<SelectedResident>,
    driver: Res<SimulationDriver>,
    order: Res<OrderState>,
    mut bindings: ResMut<CancelBindings>,
    mut slots: Query<(&CancelTaskSlot, &mut Visibility)>,
    mut labels: Query<(&CancelSlotText, &mut Text)>,
) {
    if !selected.is_changed() && !driver.is_changed() && !order.is_changed() {
        return;
    }
    // A cancel is only offered while no command is already in flight.
    let tasks = if order.pending.is_some() {
        Vec::new()
    } else {
        cancellable_tasks(selected.0, &driver.current)
    };
    bindings.0 = std::array::from_fn(|index| tasks.get(index).copied());
    for (slot, mut visibility) in &mut slots {
        *visibility = if bindings.0.get(slot.index).copied().flatten().is_some() {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
    for (label, mut text) in &mut labels {
        text.0 = bindings.0.get(label.index).copied().flatten().map_or_else(
            || "Cancel task".to_owned(),
            |binding| {
                format!(
                    "Cancel #{} {}",
                    binding.task.0,
                    cancel_state_word(binding.outcome)
                )
            },
        );
    }
}

pub(crate) fn cancel_state_word(outcome: CancellationOutcome) -> &'static str {
    match outcome {
        CancellationOutcome::Queued => "queued",
        CancellationOutcome::Active => "active",
        CancellationOutcome::Paused => "paused",
    }
}

/// `update_order_feedback_text` owns the established order copy. Override
/// only the in-flight cancellation wording so the same task ID is not
/// misleadingly presented as a second order.
pub(crate) fn correct_pending_action_feedback_text(
    order: Res<OrderState>,
    mut text: Query<&mut Text, With<OrderFeedbackText>>,
) {
    let Some(PendingOrder {
        task,
        action: PendingAction::Cancellation(outcome),
        ..
    }) = order.pending
    else {
        return;
    };
    let Ok(mut text) = text.single_mut() else {
        return;
    };
    text.0 = match outcome {
        CancellationOutcome::Queued => format!("Removing queued order #{}...", task.0),
        CancellationOutcome::Active => format!("Cancelling active order #{}...", task.0),
        CancellationOutcome::Paused => format!("Removing paused order #{}...", task.0),
    };
}

pub(crate) fn select_resident_from_card(
    mut selected: ResMut<SelectedResident>,
    selectors: Query<(&Interaction, &ResidentSelector), Changed<Interaction>>,
) {
    for (interaction, selector) in &selectors {
        if *interaction == Interaction::Pressed {
            selected.0 = Some(selector.0);
        }
    }
}

pub(crate) fn select_resident_from_sprite(
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window>,
    camera: Query<(&Camera, &GlobalTransform), With<Camera2d>>,
    residents: Query<(&ResidentVisual, &GlobalTransform, &Visibility)>,
    mut selected: ResMut<SelectedResident>,
) {
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    let Ok(window) = windows.single() else {
        return;
    };
    let Some(cursor) = window.cursor_position() else {
        return;
    };
    let Ok((camera, camera_transform)) = camera.single() else {
        return;
    };
    let Ok(world) = camera.viewport_to_world_2d(camera_transform, cursor) else {
        return;
    };
    if let Some(id) = nearest_resident(world, &residents) {
        selected.0 = Some(id);
    }
}

/// Right click-to-move fires on button release and is cancelled if the press
/// became a drag (a pan). Reading `panned` rather than comparing to the last
/// drag frame is what keeps panning from also issuing a move.
#[allow(clippy::too_many_arguments)] // Input, camera, simulation, and UI state stay separate resources.
pub(crate) fn queue_selected_go_to(
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window>,
    camera: Query<(&Camera, &GlobalTransform), With<CottageCameraEntity>>,
    drag: Res<PanDrag>,
    controls: Res<CottageCamera>,
    selected: Res<SelectedResident>,
    mut driver: ResMut<SimulationDriver>,
    mut order: ResMut<OrderState>,
) {
    if !mouse.just_released(MouseButton::Right) || drag.panned || order.pending.is_some() {
        return;
    }
    let Some(resident) = selected.0 else {
        return;
    };
    let Ok(window) = windows.single() else {
        return;
    };
    let Some(cursor) = window.cursor_position() else {
        return;
    };
    let Ok((camera, camera_transform)) = camera.single() else {
        return;
    };
    let Ok(world) = camera.viewport_to_world_2d(camera_transform, cursor) else {
        return;
    };
    submit_go_to(
        &mut driver,
        &mut order,
        resident,
        ground_tile(world, controls.focused_floor),
    );
}

/// Projects a world position onto a tile of the focused floor.
pub(crate) fn ground_tile(world: Vec2, focused_floor: u8) -> TilePosition {
    let local = world - floor_offset(focused_floor);
    TilePosition {
        floor: focused_floor,
        x: (local.x / TILE_PIXELS).floor() as i32,
        y: (local.y / TILE_PIXELS).floor() as i32,
    }
}

/// Submits a typed ground-move order and records it as the pending order.
pub(crate) fn submit_go_to(
    driver: &mut SimulationDriver,
    order: &mut OrderState,
    resident: SimId,
    destination: TilePosition,
) {
    let task = PlayerTaskId(order.next_task_id);
    order.next_task_id += 1;
    driver
        .simulation
        .submit_player_command(PlayerCommand::QueueGoTo {
            task,
            resident,
            destination,
            priority: 100,
        });
    order.pending = Some(PendingOrder {
        task,
        action: PendingAction::Order,
        receipt_start: driver.simulation.event_ledger().len(),
    });
    order.receipt = None;
}

/// The nearest visible resident sprite to a world position, within a tap
/// radius. Shared by mouse selection and touch selection.
pub(crate) fn nearest_resident(
    world: Vec2,
    residents: &Query<(&ResidentVisual, &GlobalTransform, &Visibility)>,
) -> Option<SimId> {
    residents
        .iter()
        .filter_map(|(resident, transform, visibility)| {
            if *visibility != Visibility::Visible {
                return None;
            }
            let distance = transform.translation().truncate().distance(world);
            (distance <= TILE_PIXELS * 0.65).then_some((resident.id, distance))
        })
        .min_by(|left, right| left.1.total_cmp(&right.1))
        .map(|(id, _)| id)
}

/// A single tap selects a newcomer; a double tap on the ground moves the
/// selected newcomer. Drags (pans) are ignored here.
#[allow(clippy::too_many_arguments)] // Input, camera, simulation, and UI state stay separate resources.
pub(crate) fn touch_select_and_move(
    touches: Res<Touches>,
    time: Res<Time>,
    camera: Query<(&Camera, &GlobalTransform), With<CottageCameraEntity>>,
    residents: Query<(&ResidentVisual, &GlobalTransform, &Visibility)>,
    controls: Res<CottageCamera>,
    mut selected: ResMut<SelectedResident>,
    mut driver: ResMut<SimulationDriver>,
    mut order: ResMut<OrderState>,
    mut state: ResMut<TouchInput>,
) {
    let Ok((camera, camera_transform)) = camera.single() else {
        return;
    };
    for touch in touches.iter_just_released() {
        // A finger that travelled was a pan, not a tap.
        if touch.start_position().distance(touch.position()) > DRAG_SLOP {
            continue;
        }
        let position = touch.position();
        let Ok(world) = camera.viewport_to_world_2d(camera_transform, position) else {
            continue;
        };
        let now = time.elapsed_secs();
        if let Some((last_time, last_position)) = state.last_tap
            && now - last_time < DOUBLE_TAP_SECS
            && position.distance(last_position) < TILE_PIXELS
        {
            state.last_tap = None;
            if order.pending.is_none()
                && let Some(resident) = selected.0
            {
                submit_go_to(
                    &mut driver,
                    &mut order,
                    resident,
                    ground_tile(world, controls.focused_floor),
                );
            }
            continue;
        }
        if let Some(id) = nearest_resident(world, &residents) {
            selected.0 = Some(id);
        }
        state.last_tap = Some((now, position));
    }
}

#[allow(clippy::type_complexity)] // The ParamSet guarantees the marker write is disjoint.
pub(crate) fn update_selected_resident_marker(
    selected: Res<SelectedResident>,
    controls: Res<CottageCamera>,
    mut visuals: ParamSet<(
        Query<(&ResidentVisual, &GlobalTransform, &FloorVisual), Without<SelectedResidentMarker>>,
        Query<(&mut Transform, &mut Visibility, &mut FloorVisual), With<SelectedResidentMarker>>,
    )>,
) {
    let Some(id) = selected.0 else {
        if let Ok((_, mut visibility, _)) = visuals.p1().single_mut() {
            *visibility = Visibility::Hidden;
        }
        return;
    };
    let Some((_, resident_transform, resident_floor)) = visuals
        .p0()
        .iter()
        .find(|(resident, _, _)| resident.id == id)
        .map(|(resident, transform, floor)| (resident.id, transform.compute_transform(), floor.0))
    else {
        if let Ok((_, mut visibility, _)) = visuals.p1().single_mut() {
            *visibility = Visibility::Hidden;
        }
        return;
    };
    let mut markers = visuals.p1();
    let Ok((mut transform, mut visibility, mut floor)) = markers.single_mut() else {
        return;
    };
    transform.translation = resident_transform.translation;
    transform.translation.z = 3.0;
    // The transform is deliberately interpolated between snapshots, and can
    // therefore still be drawn on the old storey while a resident has already
    // crossed a stair portal. The resident visual floor is updated from the
    // authoritative snapshot before this system runs, so use it rather than
    // inferring a floor from rendered coordinates.
    floor.0 = resident_floor;
    // The marker is a separate visual from the resident layers, so it does
    // not inherit `apply_floor_focus`. Keep it on the same visible storey as
    // its resident; selecting someone on an unfocused floor must not reveal
    // a stray highlight through the house.
    *visibility = if floor.0 == controls.focused_floor {
        Visibility::Visible
    } else {
        Visibility::Hidden
    };
}
