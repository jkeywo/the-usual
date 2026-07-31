use std::collections::BTreeMap;

use village_sim::{
    ClientMemorySnapshot, ClientPerception, ClientPlayerTaskSnapshot, ClientPlayerTaskState,
    ClientResidentSnapshot, DefinitionId, HouseholdPrivateSnapshot, NeedKind, PlayerCommand,
    PlayerCommandRejection, PlayerTaskId, RelationshipDimension, ScenarioContent, SimId,
    Simulation, TilePosition, TimeOfDay, WorldEvent, WorldEventKind,
};

use super::{
    CancelBinding, CancellationOutcome, ContextCommand, CottageCamera, OrderState, PendingAction,
    PendingOrder, PlaceVisual, ResidentVisual, SelectedResident, SelectedResidentMarker,
    SemanticEventFeed, UiAudioVariation, apply_floor_focus, bounded_zoom, cancellable_tasks,
    clamped_camera_centre, consume_order_receipt, consume_semantic_events, content_root,
    context_actions_at, deferred_receipt, followed_place, format_clock, furniture_atlas_index,
    next_ui_pitch, place_offset, remembered_text, resident_sprite_position, resident_status_text,
    rotate_hue, selected_status_text, tile_to_world, update_selected_resident_marker,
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
fn no_authored_fixture_is_drawn_as_the_toilet() {
    // Every fixture in the Cottage content must name its own atlas cell. Mr
    // Pargeter's corner seat fell through to the toilet's cell before, so the
    // socially loaded seat was drawn as a second lavatory.
    let content = ScenarioContent::load_cottage_arrival(content_root()).expect("fixture loads");
    for object in &content.objects.objects {
        if object.object_type == DefinitionId::new("object_type.toilet") {
            continue;
        }
        assert_ne!(
            furniture_atlas_index(&object.object_type),
            furniture_atlas_index(&DefinitionId::new("object_type.toilet")),
            "{:?} is drawn as the toilet",
            object.object_type
        );
    }
}

#[test]
fn clicking_a_pub_fixture_targets_its_authored_affordance() {
    let content = ScenarioContent::load_cottage_arrival(content_root()).expect("fixture loads");
    let snapshot = Simulation::from_content(content)
        .expect("fixture resolves")
        .cottage_snapshot();
    let bar = snapshot
        .objects
        .iter()
        .find(|object| object.id == DefinitionId::new("object.kings_head_bar"))
        .expect("the bar is placed");

    let (title, actions) =
        context_actions_at(&snapshot, bar.position).expect("the bar is a target");
    assert_eq!(title, "The bar");
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].label, "Order a drink");
    assert_eq!(
        actions[0].command,
        ContextCommand::Use {
            object: DefinitionId::new("object.kings_head_bar"),
            affordance: DefinitionId::new("affordance.order_drink"),
        }
    );
}

#[test]
fn the_neighbour_is_a_talk_target_rather_than_a_piece_of_furniture() {
    let content = ScenarioContent::load_cottage_arrival(content_root()).expect("fixture loads");
    let snapshot = Simulation::from_content(content)
        .expect("fixture resolves")
        .cottage_snapshot();
    let neighbour = snapshot
        .residents
        .iter()
        .find(|resident| !resident.household)
        .expect("the neighbour is spawned as a resident");

    // She is registered as an interaction target on her own tile, so clicking
    // her orders a conversation on the same terms as clicking the bar orders
    // a drink.
    let (title, actions) =
        context_actions_at(&snapshot, neighbour.position).expect("the neighbour is a target");
    assert_eq!(title, "Sylvia Prentice");
    assert_eq!(actions[0].label, "Have a word");
    assert!(matches!(
        &actions[0].command,
        ContextCommand::Use { object, .. } if *object == DefinitionId::new("person.neighbour")
    ));
}

#[test]
fn a_threshold_offers_the_crossing_named_for_the_end_you_asked_from() {
    let content = ScenarioContent::load_cottage_arrival(content_root()).expect("fixture loads");
    let snapshot = Simulation::from_content(content)
        .expect("fixture resolves")
        .cottage_snapshot();
    let stairs = snapshot
        .portals
        .iter()
        .find(|portal| portal.id == DefinitionId::new("portal.cottage_stairs"))
        .expect("the stairs are authored");

    // The same stair reads as up from below and down from above. A place index
    // carries no ordering, so this can only come from the authored labels.
    let (title, up) = context_actions_at(&snapshot, stairs.from).expect("the stairs are a target");
    assert_eq!(title, "The stairs");
    assert_eq!(up[0].label, "Go upstairs");
    assert_eq!(
        up[0].command,
        ContextCommand::Cross {
            destination: stairs.to
        }
    );

    let (_, down) = context_actions_at(&snapshot, stairs.to).expect("the stairs are a target");
    assert_eq!(down[0].label, "Go downstairs");
    assert_eq!(
        down[0].command,
        ContextCommand::Cross {
            destination: stairs.from
        }
    );
}

#[test]
fn a_door_offers_leaving_from_inside_and_entering_from_outside() {
    let content = ScenarioContent::load_cottage_arrival(content_root()).expect("fixture loads");
    let snapshot = Simulation::from_content(content)
        .expect("fixture resolves")
        .cottage_snapshot();
    let door = snapshot
        .portals
        .iter()
        .find(|portal| portal.id == DefinitionId::new("portal.cottage_front_door"))
        .expect("the front door is authored");

    let (title, out) = context_actions_at(&snapshot, door.from).expect("the door is a target");
    assert_eq!(title, "The front door");
    assert_eq!(out[0].label, "Leave");

    let (_, inside) = context_actions_at(&snapshot, door.to).expect("the door is a target");
    assert_eq!(inside[0].label, "Enter");
}

#[test]
fn decorative_furniture_is_not_a_click_target() {
    let content = ScenarioContent::load_cottage_arrival(content_root()).expect("fixture loads");
    let snapshot = Simulation::from_content(content)
        .expect("fixture resolves")
        .cottage_snapshot();
    let table = snapshot
        .objects
        .iter()
        .find(|object| object.id == DefinitionId::new("object.cottage_table"))
        .expect("the table is placed");

    // The table is placed and drawn but answers no need, so clicking it must
    // not produce an order the simulation would only reject. The sofa, by
    // contrast, now offers a sit down.
    assert_eq!(context_actions_at(&snapshot, table.position), None);
}

#[test]
fn a_resident_sprite_is_lifted_clear_of_the_tile_it_stands_on() {
    let tile = TilePosition {
        place: 0,
        x: 4,
        y: 6,
    };
    let ground = tile_to_world(tile.x, tile.y) + place_offset(tile.place);
    let sprite = resident_sprite_position(tile);

    // People are drawn from 32px cells at 2x, so a sprite centred on the tile
    // centre puts their feet a tile south of where they are standing.
    assert_eq!(sprite.x, ground.x);
    assert_eq!(sprite.y, ground.y + 16.0);
}

#[test]
fn the_camera_always_keeps_a_tile_of_the_place_on_screen() {
    // A place larger than the viewport: panning far away is pulled back so at
    // least one tile's worth of it stays visible on each axis.
    let rect = (
        bevy::prelude::Vec2::new(0.0, 0.0),
        bevy::prelude::Vec2::new(2_000.0, 2_000.0),
    );
    let half = bevy::prelude::Vec2::new(320.0, 240.0);

    let far_away = clamped_camera_centre(bevy::prelude::Vec2::new(99_000.0, 99_000.0), half, rect);
    assert_eq!(far_away.x, 2_000.0 - 32.0 + 320.0);
    assert_eq!(far_away.y, 2_000.0 - 32.0 + 240.0);

    let far_back =
        clamped_camera_centre(bevy::prelude::Vec2::new(-99_000.0, -99_000.0), half, rect);
    assert_eq!(far_back.x, 32.0 - 320.0);
    assert_eq!(far_back.y, 32.0 - 240.0);

    // Somewhere inside the bounds is left exactly where the player put it.
    let inside = bevy::prelude::Vec2::new(1_000.0, 900.0);
    assert_eq!(clamped_camera_centre(inside, half, rect), inside);
}

#[test]
fn a_place_smaller_than_the_viewport_is_centred_rather_than_clamped() {
    // The cottage is 16x12 tiles, far smaller than a desktop window, so its
    // bounds cross and the only sensible answer is its middle.
    let rect = (
        bevy::prelude::Vec2::new(0.0, 0.0),
        bevy::prelude::Vec2::new(512.0, 384.0),
    );
    let half = bevy::prelude::Vec2::new(640.0, 400.0);

    let centred = clamped_camera_centre(bevy::prelude::Vec2::new(9_000.0, -9_000.0), half, rect);
    assert_eq!(centred, bevy::prelude::Vec2::new(256.0, 192.0));
}

#[test]
fn the_status_card_shows_what_a_newcomer_still_carries() {
    let memories = [ClientMemorySnapshot {
        perception: ClientPerception::WitnessedPargeterSeat,
        about: "Rowan Bell".to_owned(),
        salience: 64,
        standing: vec![
            (RelationshipDimension::Respect, -6),
            (RelationshipDimension::Familiarity, 5),
        ],
    }];

    // Salience is shown, because the whole point of it is that it fades. A
    // memory near lapsing should not read like a permanent mark.
    assert_eq!(
        remembered_text(&memories),
        "\nRemembers:\n- tutting at the corner seat (64) — Rowan Bell: respect -6, familiarity +5"
    );
}

#[test]
fn the_card_for_an_outsider_reports_only_what_the_player_could_know() {
    let stranger = ClientResidentSnapshot {
        id: SimId(3),
        definition_id: DefinitionId::new("person.neighbour"),
        display_name: "Sylvia Prentice".to_owned(),
        position: TilePosition {
            place: 0,
            x: 11,
            y: 1,
        },
        household: false,
        private: None,
    };

    // No blanked-out needs, no empty task list — there is simply nothing of
    // her inner life to render, which is the whole point of the boundary.
    let text = resident_status_text(&stranger);
    assert_eq!(
        text,
        "Sylvia Prentice\nSomeone from the village.\nYou know them by sight, no more."
    );
    assert!(!text.contains("Toilet need"));
    assert!(!text.contains("Remembers"));
}

#[test]
fn a_newcomer_carrying_nothing_shows_no_memory_section() {
    assert_eq!(remembered_text(&[]), "");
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
        places: Vec::new(),
        portals: Vec::new(),
        notices: Vec::new(),
        objects: Vec::new(),
        residents: vec![
            ClientResidentSnapshot {
                id: SimId(1),
                definition_id: DefinitionId::new("person.newcomer_a"),
                display_name: "Rowan Bell".to_owned(),
                position: TilePosition {
                    place: 0,
                    x: 22,
                    y: 20,
                },
                household: true,
                private: Some(HouseholdPrivateSnapshot {
                    needs: vec![(NeedKind::Toilet, 0)],
                    autonomous_intention: None,
                    player_tasks: Vec::new(),
                    recent_perception: Some(ClientPerception::TookPargeterSeat),
                    attending_quiz: false,
                    memories: Vec::new(),
                    labels: Vec::new(),
                    carrying: None,
                    role: None,
                }),
            },
            ClientResidentSnapshot {
                id: SimId(2),
                definition_id: DefinitionId::new("person.newcomer_b"),
                display_name: "Mara Bell".to_owned(),
                position: TilePosition {
                    place: 0,
                    x: 25,
                    y: 18,
                },
                household: true,
                private: Some(HouseholdPrivateSnapshot {
                    needs: Vec::new(),
                    autonomous_intention: None,
                    player_tasks: Vec::new(),
                    recent_perception: Some(ClientPerception::WitnessedPargeterSeat),
                    attending_quiz: false,
                    memories: Vec::new(),
                    labels: Vec::new(),
                    carrying: None,
                    role: None,
                }),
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
        places: Vec::new(),
        portals: Vec::new(),
        notices: Vec::new(),
        objects: Vec::new(),
        residents: vec![ClientResidentSnapshot {
            id: SimId(2),
            definition_id: DefinitionId::new("person.newcomer_b"),
            display_name: "Mara Bell".to_owned(),
            position: TilePosition {
                place: 0,
                x: 25,
                y: 18,
            },
            household: true,
            private: Some(HouseholdPrivateSnapshot {
                needs: Vec::new(),
                autonomous_intention: None,
                player_tasks: Vec::new(),
                recent_perception: None,
                attending_quiz: false,
                memories: Vec::new(),
                labels: Vec::new(),
                carrying: None,
                role: None,
            }),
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
        places: Vec::new(),
        portals: Vec::new(),
        notices: Vec::new(),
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
        ["The neighbour on the doorstep invites the household to the 19:00 quiz."]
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
            place: 0,
            x: 2,
            y: 3,
        },
        household: true,
        private: Some(HouseholdPrivateSnapshot {
            needs: vec![(NeedKind::Toilet, 50)],
            autonomous_intention: Some("Use toilet".to_owned()),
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
            memories: Vec::new(),
            labels: Vec::new(),
            carrying: None,
            role: None,
        }),
    };

    assert_eq!(
        resident_status_text(&resident),
        "Rowan Bell\nNeeds:\n  toilet: 50\nIntention: Use toilet\nCurrent tasks:\n- #7 active\n- #8 queued\n- #9 paused"
    );
}

#[test]
fn resident_card_has_a_clear_no_selection_state() {
    let snapshot = village_sim::CottageSnapshot {
        tick: 0,
        time_of_day: village_sim::TimeOfDay { hour: 0, minute: 0 },
        household_knows_pargeter_custom: false,
        places: Vec::new(),
        portals: Vec::new(),
        notices: Vec::new(),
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
    assert_eq!(followed_place(0), 0);
    assert_eq!(followed_place(1), 1);
}

#[test]
fn focused_floor_visibility_updates_when_authoritative_floor_changes() {
    let mut app = App::new();
    app.insert_resource(CottageCamera {
        follow_selected: false,
        focused_place: 1,
        zoom: 2,
    });
    app.add_systems(Update, apply_floor_focus);
    let resident = app
        .world_mut()
        .spawn((PlaceVisual(0), Visibility::Visible))
        .id();

    // Establish the initial state, then change only the visual place as
    // `update_resident_floor_layers` does after a simulation snapshot.
    app.update();
    app.world_mut().clear_trackers();
    app.world_mut()
        .entity_mut(resident)
        .get_mut::<PlaceVisual>()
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
        focused_place: 0,
        zoom: 2,
    });
    app.insert_resource(SelectedResident(Some(SimId(1))));
    app.add_systems(Update, update_selected_resident_marker);
    app.world_mut().spawn((
        ResidentVisual { id: SimId(1) },
        GlobalTransform::from(Transform::from_xyz(16.0, place_offset(1).y + 16.0, 1.0)),
        PlaceVisual(1),
    ));
    let marker = app
        .world_mut()
        .spawn((
            Transform::default(),
            Visibility::Hidden,
            SelectedResidentMarker,
            PlaceVisual(0),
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
        focused_place: 1,
        zoom: 2,
    });
    app.insert_resource(SelectedResident(Some(SimId(1))));
    app.add_systems(Update, update_selected_resident_marker);
    // Interpolation is still visibly on the ground place, but the
    // authoritative place layer has already moved to the upper storey.
    app.world_mut().spawn((
        ResidentVisual { id: SimId(1) },
        GlobalTransform::from(Transform::from_xyz(16.0, 16.0, 1.0)),
        PlaceVisual(1),
    ));
    let marker = app
        .world_mut()
        .spawn((
            Transform::default(),
            Visibility::Hidden,
            SelectedResidentMarker,
            PlaceVisual(0),
        ))
        .id();

    app.update();

    assert_eq!(
        app.world().entity(marker).get::<PlaceVisual>().unwrap().0,
        1
    );
    assert_eq!(
        *app.world().entity(marker).get::<Visibility>().unwrap(),
        Visibility::Visible
    );

    // Manually returning focus to the ground place must hide the same
    // upper-storey marker, rather than leaving a stale visual behind.
    app.world_mut()
        .resource_mut::<CottageCamera>()
        .focused_place = 0;
    app.update();

    assert_eq!(
        app.world().entity(marker).get::<PlaceVisual>().unwrap().0,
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
        places: Vec::new(),
        portals: Vec::new(),
        notices: Vec::new(),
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
        places: Vec::new(),
        portals: Vec::new(),
        notices: Vec::new(),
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
        places: Vec::new(),
        portals: Vec::new(),
        notices: Vec::new(),
        objects: Vec::new(),
        residents: vec![ClientResidentSnapshot {
            id: SimId(3),
            definition_id: DefinitionId::new("person.newcomer_a"),
            display_name: "Rowan Bell".to_owned(),
            position: TilePosition {
                place: 0,
                x: 0,
                y: 0,
            },
            household: true,
            private: Some(HouseholdPrivateSnapshot {
                needs: vec![(NeedKind::Toilet, 50)],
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
                memories: Vec::new(),
                labels: Vec::new(),
                carrying: None,
                role: None,
            }),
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

    simulation.submit_player_command(PlayerCommand::QueueUseObject {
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

#[test]
fn the_card_says_what_somebody_is_holding_and_what_they_were_asked_to_do() {
    // Both were exposed on the simulation and neither reached the player, so
    // a resident could be carrying supper and holding a job with the card
    // reporting only an intention.
    let resident = ClientResidentSnapshot {
        id: SimId(2),
        definition_id: DefinitionId::new("person.newcomer_b"),
        display_name: "Mara Bell".to_owned(),
        position: TilePosition {
            place: 2,
            x: 8,
            y: 6,
        },
        household: true,
        private: Some(HouseholdPrivateSnapshot {
            needs: Vec::new(),
            autonomous_intention: Some("Do your bit".to_owned()),
            player_tasks: Vec::new(),
            recent_perception: None,
            attending_quiz: false,
            memories: Vec::new(),
            labels: Vec::new(),
            carrying: Some("a plate of supper".to_owned()),
            role: Some("Get the corner seat before anybody else does".to_owned()),
        }),
    };

    let card = resident_status_text(&resident);
    assert!(card.contains("Carrying: a plate of supper"), "{card}");
    // "Asked to" rather than "Doing": a role is a request that a more pressing
    // need can still beat.
    assert!(
        card.contains("Asked to: Get the corner seat before anybody else does"),
        "{card}"
    );
}

#[test]
fn an_outsider_carries_nothing_the_player_can_read() {
    let stranger = ClientResidentSnapshot {
        id: SimId(3),
        definition_id: DefinitionId::new("person.landlord"),
        display_name: "Gerald Wickes".to_owned(),
        position: TilePosition {
            place: 2,
            x: 9,
            y: 8,
        },
        household: false,
        private: None,
    };

    let card = resident_status_text(&stranger);
    assert!(!card.contains("Carrying"), "{card}");
    assert!(!card.contains("Asked to"), "{card}");
}
