use std::collections::BTreeMap;

use village_sim::{
    ClientIntention, ClientPerception, ClientPlayerTaskSnapshot, ClientPlayerTaskState,
    ClientResidentSnapshot, DefinitionId, PlayerCommand, PlayerCommandRejection, PlayerTaskId,
    ScenarioContent, SimId, Simulation, TilePosition, TimeOfDay, WorldEvent, WorldEventKind,
};

use super::{
    CancelBinding, CancellationOutcome, CottageCamera, FloorVisual, OrderState, PendingAction,
    PendingOrder, ResidentVisual, SelectedResident, SelectedResidentMarker, SemanticEventFeed,
    UiAudioVariation, apply_floor_focus, bounded_zoom, cancellable_tasks, consume_order_receipt,
    consume_semantic_events, content_root, deferred_receipt, floor_offset, followed_floor,
    format_clock, furniture_atlas_index, next_ui_pitch, resident_status_text, rotate_hue,
    selected_status_text, tile_to_world, update_selected_resident_marker,
};
use bevy::prelude::{App, GlobalTransform, Transform, Update, Visibility};

#[test]
fn furniture_index_distinguishes_the_bar_from_the_toilet() {
    assert_eq!(
        furniture_atlas_index(&DefinitionId::new("object_type.bar")),
        108
    );
    assert_eq!(
        furniture_atlas_index(&DefinitionId::new("object_type.toilet")),
        144
    );
}

#[test]
fn clock_formats_as_zero_padded_hours_and_minutes() {
    assert_eq!(
        format_clock(TimeOfDay {
            hour: 16,
            minute: 5
        }),
        "16:05"
    );
    assert_eq!(format_clock(TimeOfDay { hour: 9, minute: 0 }), "09:00");
}

#[test]
fn semantic_feed_narrates_the_pargeter_seat_moment() {
    let snapshot = village_sim::CottageSnapshot {
        tick: 60,
        time_of_day: TimeOfDay {
            hour: 17,
            minute: 0,
        },
        household_knows_pargeter_custom: true,
        floors: Vec::new(),
        objects: Vec::new(),
        residents: vec![
            ClientResidentSnapshot {
                id: SimId(1),
                definition_id: DefinitionId::new("person.newcomer_a"),
                display_name: "Rowan Bell".to_owned(),
                position: TilePosition {
                    floor: 0,
                    x: 22,
                    y: 20,
                },
                toilet_need: Some(0),
                autonomous_intention: None,
                player_tasks: Vec::new(),
                recent_perception: Some(ClientPerception::TookPargeterSeat),
                attending_quiz: false,
            },
            ClientResidentSnapshot {
                id: SimId(2),
                definition_id: DefinitionId::new("person.newcomer_b"),
                display_name: "Mara Bell".to_owned(),
                position: TilePosition {
                    floor: 0,
                    x: 25,
                    y: 18,
                },
                toilet_need: None,
                autonomous_intention: None,
                player_tasks: Vec::new(),
                recent_perception: Some(ClientPerception::WitnessedPargeterSeat),
                attending_quiz: false,
            },
        ],
    };
    let events = [WorldEvent {
        tick: 60,
        kind: WorldEventKind::PargeterSeatTaken {
            participant: SimId(1),
            witnessed_by: vec![SimId(2)],
        },
    }];
    let mut feed = SemanticEventFeed::default();
    let mut outcomes = BTreeMap::new();

    consume_semantic_events(&mut feed, &events, &snapshot, &mut outcomes);

    assert_eq!(
        feed.entries,
        [
            "Rowan Bell took Mr Pargeter's corner seat. Mara Bell tuts. The household now know it is his."
        ]
    );
}

#[test]
fn semantic_feed_announces_quiz_arrival() {
    let snapshot = village_sim::CottageSnapshot {
        tick: 200,
        time_of_day: TimeOfDay {
            hour: 19,
            minute: 20,
        },
        household_knows_pargeter_custom: false,
        floors: Vec::new(),
        objects: Vec::new(),
        residents: vec![ClientResidentSnapshot {
            id: SimId(2),
            definition_id: DefinitionId::new("person.newcomer_b"),
            display_name: "Mara Bell".to_owned(),
            position: TilePosition {
                floor: 0,
                x: 25,
                y: 18,
            },
            toilet_need: None,
            autonomous_intention: None,
            player_tasks: Vec::new(),
            recent_perception: None,
            attending_quiz: false,
        }],
    };
    let events = [WorldEvent {
        tick: 200,
        kind: WorldEventKind::QuizArrived { resident: SimId(2) },
    }];
    let mut feed = SemanticEventFeed::default();
    let mut outcomes = BTreeMap::new();

    consume_semantic_events(&mut feed, &events, &snapshot, &mut outcomes);

    assert_eq!(
        feed.entries,
        ["Mara Bell arrived at the King's Head for the quiz."]
    );
}

#[test]
fn semantic_feed_announces_a_neighbour_invitation() {
    let snapshot = village_sim::CottageSnapshot {
        tick: 30,
        time_of_day: TimeOfDay {
            hour: 16,
            minute: 30,
        },
        household_knows_pargeter_custom: false,
        floors: Vec::new(),
        objects: Vec::new(),
        residents: Vec::new(),
    };
    let events = [WorldEvent {
        tick: 30,
        kind: WorldEventKind::NeighbourInvitation {
            host: DefinitionId::new("person.neighbour"),
            event_at: TimeOfDay {
                hour: 19,
                minute: 0,
            },
        },
    }];
    let mut feed = SemanticEventFeed::default();
    let mut outcomes = BTreeMap::new();

    consume_semantic_events(&mut feed, &events, &snapshot, &mut outcomes);

    assert_eq!(
        feed.entries,
        ["A neighbour invited the household to the 19:00 quiz."]
    );
}

#[test]
fn tiles_project_to_their_pixel_centres() {
    assert_eq!(tile_to_world(0, 0).as_ivec2().to_array(), [16, 16]);
    assert_eq!(tile_to_world(3, 2).as_ivec2().to_array(), [112, 80]);
}

#[test]
fn hue_rotation_preserves_greyscale_shading() {
    assert_eq!(rotate_hue([37, 37, 37], 202.0), [37, 37, 37]);
}

#[test]
fn hue_rotation_changes_chromatic_clothing_pixels() {
    assert_eq!(rotate_hue([255, 0, 0], 120.0), [0, 255, 0]);
}

#[test]
fn resident_card_uses_only_projected_authoritative_status() {
    let resident = ClientResidentSnapshot {
        id: SimId(1),
        definition_id: DefinitionId::new("person.newcomer_a"),
        display_name: "Rowan Bell".to_owned(),
        position: TilePosition {
            floor: 0,
            x: 2,
            y: 3,
        },
        toilet_need: Some(50),
        autonomous_intention: Some(ClientIntention::Toilet),
        player_tasks: vec![
            ClientPlayerTaskSnapshot {
                id: PlayerTaskId(7),
                state: ClientPlayerTaskState::Active,
            },
            ClientPlayerTaskSnapshot {
                id: PlayerTaskId(8),
                state: ClientPlayerTaskState::Queued,
            },
            ClientPlayerTaskSnapshot {
                id: PlayerTaskId(9),
                state: ClientPlayerTaskState::Paused,
            },
        ],
        recent_perception: None,
        attending_quiz: false,
    };

    assert_eq!(
        resident_status_text(&resident),
        "Rowan Bell\nToilet need: 50\nIntention: Use toilet\nCurrent tasks:\n- #7 active\n- #8 queued\n- #9 paused"
    );
}

#[test]
fn resident_card_has_a_clear_no_selection_state() {
    let snapshot = village_sim::CottageSnapshot {
        tick: 0,
        time_of_day: village_sim::TimeOfDay { hour: 0, minute: 0 },
        household_knows_pargeter_custom: false,
        floors: Vec::new(),
        objects: Vec::new(),
        residents: Vec::new(),
    };

    assert_eq!(
        selected_status_text(None, &snapshot),
        "Select a newcomer to inspect them."
    );
}

#[test]
fn camera_zoom_is_bounded_to_integral_pixel_scales() {
    assert_eq!(bounded_zoom(1, -1.0), 1);
    assert_eq!(bounded_zoom(4, 1.0), 4);
    assert_eq!(bounded_zoom(2, 1.0), 3);
}

#[test]
fn follow_uses_authoritative_destination_floor() {
    assert_eq!(followed_floor(0), 0);
    assert_eq!(followed_floor(1), 1);
}

#[test]
fn focused_floor_visibility_updates_when_authoritative_floor_changes() {
    let mut app = App::new();
    app.insert_resource(CottageCamera {
        follow_selected: false,
        focused_floor: 1,
        zoom: 2,
    });
    app.add_systems(Update, apply_floor_focus);
    let resident = app
        .world_mut()
        .spawn((FloorVisual(0), Visibility::Visible))
        .id();

    // Establish the initial state, then change only the visual floor as
    // `update_resident_floor_layers` does after a simulation snapshot.
    app.update();
    app.world_mut().clear_trackers();
    app.world_mut()
        .entity_mut(resident)
        .get_mut::<FloorVisual>()
        .unwrap()
        .0 = 1;
    app.update();

    assert_eq!(
        *app.world().entity(resident).get::<Visibility>().unwrap(),
        Visibility::Visible
    );
}

#[test]
fn selected_marker_stays_hidden_when_its_floor_is_not_focused() {
    let mut app = App::new();
    app.insert_resource(CottageCamera {
        follow_selected: false,
        focused_floor: 0,
        zoom: 2,
    });
    app.insert_resource(SelectedResident(Some(SimId(1))));
    app.add_systems(Update, update_selected_resident_marker);
    app.world_mut().spawn((
        ResidentVisual { id: SimId(1) },
        GlobalTransform::from(Transform::from_xyz(16.0, floor_offset(1).y + 16.0, 1.0)),
        FloorVisual(1),
    ));
    let marker = app
        .world_mut()
        .spawn((
            Transform::default(),
            Visibility::Hidden,
            SelectedResidentMarker,
            FloorVisual(0),
        ))
        .id();

    app.update();

    assert_eq!(
        *app.world().entity(marker).get::<Visibility>().unwrap(),
        Visibility::Hidden
    );
}

#[test]
fn selected_marker_uses_authoritative_floor_during_stair_transition() {
    let mut app = App::new();
    // This is the focus a following camera adopts as soon as the current
    // snapshot reports the resident through the stair portal.
    app.insert_resource(CottageCamera {
        follow_selected: true,
        focused_floor: 1,
        zoom: 2,
    });
    app.insert_resource(SelectedResident(Some(SimId(1))));
    app.add_systems(Update, update_selected_resident_marker);
    // Interpolation is still visibly on the ground floor, but the
    // authoritative floor layer has already moved to the upper storey.
    app.world_mut().spawn((
        ResidentVisual { id: SimId(1) },
        GlobalTransform::from(Transform::from_xyz(16.0, 16.0, 1.0)),
        FloorVisual(1),
    ));
    let marker = app
        .world_mut()
        .spawn((
            Transform::default(),
            Visibility::Hidden,
            SelectedResidentMarker,
            FloorVisual(0),
        ))
        .id();

    app.update();

    assert_eq!(
        app.world().entity(marker).get::<FloorVisual>().unwrap().0,
        1
    );
    assert_eq!(
        *app.world().entity(marker).get::<Visibility>().unwrap(),
        Visibility::Visible
    );

    // Manually returning focus to the ground floor must hide the same
    // upper-storey marker, rather than leaving a stale visual behind.
    app.world_mut()
        .resource_mut::<CottageCamera>()
        .focused_floor = 0;
    app.update();

    assert_eq!(
        app.world().entity(marker).get::<FloorVisual>().unwrap().0,
        1
    );
    assert_eq!(
        *app.world().entity(marker).get::<Visibility>().unwrap(),
        Visibility::Hidden
    );
}

#[test]
fn pending_order_consumes_only_its_own_deferred_receipt() {
    let task = PlayerTaskId(12);
    let events = [
        WorldEvent {
            tick: 4,
            kind: WorldEventKind::PlayerCommandAccepted {
                task: PlayerTaskId(11),
            },
        },
        WorldEvent {
            tick: 4,
            kind: WorldEventKind::PlayerCommandAccepted { task },
        },
    ];

    assert_eq!(
        deferred_receipt(
            PendingOrder {
                task,
                action: PendingAction::Order,
                receipt_start: 0,
            },
            &events
        ),
        Some("Order #12 accepted.".to_owned())
    );
}

#[test]
fn cancellation_receipt_is_named_as_a_cancellation() {
    let task = PlayerTaskId(27);
    let events = [WorldEvent {
        tick: 8,
        kind: WorldEventKind::PlayerCommandAccepted { task },
    }];

    assert_eq!(
        deferred_receipt(
            PendingOrder {
                task,
                action: PendingAction::Cancellation(CancellationOutcome::Queued),
                receipt_start: 0,
            },
            &events,
        ),
        Some("Cancellation #27 accepted.".to_owned())
    );
}

#[test]
fn cancellation_receipt_ignores_the_orders_earlier_receipt() {
    let task = PlayerTaskId(271);
    let events = [
        WorldEvent {
            tick: 8,
            kind: WorldEventKind::PlayerCommandAccepted { task },
        },
        WorldEvent {
            tick: 9,
            kind: WorldEventKind::PlayerCommandAccepted { task },
        },
    ];

    assert_eq!(
        deferred_receipt(
            PendingOrder {
                task,
                action: PendingAction::Cancellation(CancellationOutcome::Active),
                receipt_start: 1,
            },
            &events,
        ),
        Some("Cancellation #271 accepted.".to_owned())
    );
}

#[test]
fn semantic_event_feed_consumes_wait_and_active_cancellation_once() {
    let task = PlayerTaskId(28);
    let snapshot = village_sim::CottageSnapshot {
        tick: 8,
        time_of_day: village_sim::TimeOfDay {
            hour: 20,
            minute: 15,
        },
        household_knows_pargeter_custom: false,
        floors: Vec::new(),
        objects: Vec::new(),
        residents: Vec::new(),
    };
    let events = [
        WorldEvent {
            tick: 8,
            kind: WorldEventKind::ObjectUseWaited {
                resident: SimId(1),
                object: DefinitionId::new("object.cottage_toilet"),
                affordance: DefinitionId::new("affordance.use_toilet"),
                blocked_by: SimId(2),
            },
        },
        WorldEvent {
            tick: 8,
            kind: WorldEventKind::TaskCancelled {
                task,
                resident: SimId(2),
                object: DefinitionId::new("object.cottage_toilet"),
                affordance: DefinitionId::new("affordance.use_toilet"),
            },
        },
    ];
    let mut feed = SemanticEventFeed::default();
    let mut outcomes = BTreeMap::from([(task, CancellationOutcome::Active)]);

    consume_semantic_events(&mut feed, &events, &snapshot, &mut outcomes);
    consume_semantic_events(&mut feed, &events, &snapshot, &mut outcomes);

    assert_eq!(feed.entries.len(), 2);
    assert_eq!(feed.entries[0], "A newcomer is waiting for the toilet.");
    assert_eq!(
        feed.entries[1],
        "Order #28 for A newcomer cancelled; toilet released."
    );
    assert!(outcomes.is_empty());
}

#[test]
fn semantic_event_feed_labels_a_queued_cancellation_as_removed_from_queue() {
    let task = PlayerTaskId(30);
    let snapshot = village_sim::CottageSnapshot {
        tick: 8,
        time_of_day: village_sim::TimeOfDay {
            hour: 20,
            minute: 15,
        },
        household_knows_pargeter_custom: false,
        floors: Vec::new(),
        objects: Vec::new(),
        residents: Vec::new(),
    };
    let events = [WorldEvent {
        tick: 8,
        kind: WorldEventKind::TaskCancelled {
            task,
            resident: SimId(2),
            object: DefinitionId::new("object.cottage_toilet"),
            affordance: DefinitionId::new("affordance.use_toilet"),
        },
    }];
    let mut feed = SemanticEventFeed::default();
    let mut outcomes = BTreeMap::from([(task, CancellationOutcome::Queued)]);

    consume_semantic_events(&mut feed, &events, &snapshot, &mut outcomes);

    assert_eq!(
        feed.entries,
        ["Order #30 for A newcomer cancelled; removed from queue."],
    );
    assert!(outcomes.is_empty());
}

#[test]
fn cancellable_tasks_project_the_whole_queue_head_first() {
    let snapshot = village_sim::CottageSnapshot {
        tick: 0,
        time_of_day: village_sim::TimeOfDay { hour: 0, minute: 0 },
        household_knows_pargeter_custom: false,
        floors: Vec::new(),
        objects: Vec::new(),
        residents: vec![ClientResidentSnapshot {
            id: SimId(3),
            definition_id: DefinitionId::new("person.newcomer_a"),
            display_name: "Rowan Bell".to_owned(),
            position: TilePosition {
                floor: 0,
                x: 0,
                y: 0,
            },
            toilet_need: Some(50),
            autonomous_intention: None,
            player_tasks: vec![
                ClientPlayerTaskSnapshot {
                    id: PlayerTaskId(29),
                    state: ClientPlayerTaskState::Active,
                },
                ClientPlayerTaskSnapshot {
                    id: PlayerTaskId(31),
                    state: ClientPlayerTaskState::Paused,
                },
            ],
            recent_perception: None,
            attending_quiz: false,
        }],
    };

    assert_eq!(
        cancellable_tasks(Some(SimId(3)), &snapshot),
        vec![
            CancelBinding {
                task: PlayerTaskId(29),
                outcome: CancellationOutcome::Active,
            },
            CancelBinding {
                task: PlayerTaskId(31),
                outcome: CancellationOutcome::Paused,
            },
        ]
    );
    assert!(cancellable_tasks(Some(SimId(4)), &snapshot).is_empty());
    assert!(cancellable_tasks(None, &snapshot).is_empty());
}

#[test]
fn deferred_rejection_has_a_player_readable_reason() {
    let task = PlayerTaskId(19);
    let events = [WorldEvent {
        tick: 5,
        kind: WorldEventKind::PlayerCommandRejected {
            task,
            reason: PlayerCommandRejection::ResidentBusy,
        },
    }];

    assert_eq!(
        deferred_receipt(
            PendingOrder {
                task,
                action: PendingAction::Order,
                receipt_start: 0,
            },
            &events
        ),
        Some("Order #19 rejected: resident busy.".to_owned())
    );
}

#[test]
fn order_feedback_uses_the_receipt_published_on_its_next_client_advance() {
    let content = ScenarioContent::load_cottage_arrival(content_root()).expect("fixture loads");
    let mut simulation = Simulation::from_content(content).expect("fixture resolves");
    let resident = simulation.cottage_snapshot().residents[0].id;
    let task = PlayerTaskId(44);
    let mut order = OrderState {
        next_task_id: 45,
        pending: Some(PendingOrder {
            task,
            action: PendingAction::Order,
            receipt_start: 0,
        }),
        receipt: None,
        ..OrderState::default()
    };

    simulation.submit_player_command(PlayerCommand::QueueUseToilet {
        task,
        resident,
        object: DefinitionId::new("object.cottage_toilet"),
        affordance: DefinitionId::new("affordance.use_toilet"),
        priority: 100,
    });

    // The receipt is not published until the client performs its next
    // simulation advance.
    consume_order_receipt(&mut order, simulation.event_ledger());
    assert!(order.receipt.is_none());
    assert!(order.pending.is_some());

    simulation.advance_tick();
    consume_order_receipt(&mut order, simulation.event_ledger());

    assert_eq!(order.receipt, Some("Order #44 accepted.".to_owned()));
    assert!(order.pending.is_none());
}

#[test]
fn ui_pitch_variation_is_bounded_and_client_local() {
    let mut variation = UiAudioVariation(7);
    for _ in 0..32 {
        assert!((0.94..=1.06).contains(&next_ui_pitch(&mut variation)));
    }
}
