use std::collections::BTreeMap;
use std::path::PathBuf;

use super::*;

fn content_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/content")
}

fn load_simulation() -> Simulation {
    let content = ScenarioContent::load_cottage_arrival(content_root()).expect("fixture loads");
    Simulation::from_content(content).expect("fixture resolves")
}

fn load_simulation_with_seed(seed: u64) -> Simulation {
    let mut content = ScenarioContent::load_cottage_arrival(content_root()).expect("fixture loads");
    content.scenario.seed = seed;
    Simulation::from_content(content).expect("fixture resolves")
}

/// Holds every one of a resident's needs at nothing, so a test about
/// something else is not derailed by somebody wandering off to eat. Needs are
/// suppressed rather than removed, because removing them would also remove the
/// conduct plans the rest of the simulation resolves against.
fn hold_needs_at_bay(simulation: &mut Simulation, resident: SimId) {
    for (kind, _) in simulation.needs_of(resident) {
        simulation.set_need(resident, kind, 0);
    }
}

/// Advances until a player order has walked its resident to the fixture and
/// taken its slot. A use order is navigate-then-use, so the claim no longer
/// lands on the tick after the command is ingested.
///
/// The claimant's toilet need is held down for the walk. Without that, the
/// extra ticks let Rowan's decaying need activate and take the toilet on its
/// own account, and the test would be observing an autonomous use rather than
/// the player order it is about.
fn advance_until_slot_claimed(
    simulation: &mut Simulation,
    object: &DefinitionId,
    slot: &DefinitionId,
    claimant: SimId,
) {
    for _ in 0..64 {
        hold_needs_at_bay(simulation, claimant);
        simulation.advance_tick();
        if simulation.object_slot_claimant(object, slot) == Some(claimant) {
            return;
        }
    }
    panic!("{claimant:?} never claimed {slot:?} on {object:?}");
}

fn neighbour_ids() -> (DefinitionId, DefinitionId) {
    (
        DefinitionId::new("person.neighbour"),
        DefinitionId::new("affordance.talk"),
    )
}

/// Runs the evening up to the point the household has been invited: the
/// neighbour walks to the door, a newcomer is sent to talk to her, and the
/// invitation is delivered by that conversation.
fn answer_the_door(simulation: &mut Simulation) {
    let (neighbour, talk) = neighbour_ids();
    let answerer = SimId(2); // Mara, who has no toilet need to divert her.

    // Past 16:30, so Sylvia has set out for the doorstep. Needs are held down
    // throughout: this helper is about the invitation, not about whether
    // somebody got hungry on the way to the door.
    for _ in 0..31 {
        hold_needs_at_bay(simulation, answerer);
        simulation.advance_tick();
    }
    simulation.submit_player_command(PlayerCommand::QueueUseObject {
        task: PlayerTaskId(9_000),
        resident: answerer,
        object: neighbour,
        affordance: talk,
        priority: 0,
    });
    for _ in 0..96 {
        hold_needs_at_bay(simulation, answerer);
        simulation.advance_tick();
        if invitation_count(simulation) == 1 {
            return;
        }
    }
    panic!("the invitation was never delivered by talking to the neighbour");
}

fn add_non_toilet_object(simulation: &mut Simulation) -> DefinitionId {
    let id = DefinitionId::new("object.cottage_sink");
    simulation.objects.insert(
        id.clone(),
        SmartObjectDefinition {
            id: id.clone(),
            display_name: "The sink".to_owned(),
            object_type: DefinitionId::new("object_type.sink"),
            stocks: Vec::new(),
            solid: false,
            position: TilePosition {
                place: 0,
                x: 4,
                y: 2,
            },
            slots: vec![ObjectSlotDefinition {
                id: DefinitionId::new("slot.use"),
            }],
            affordances: vec![ObjectAffordanceDefinition {
                id: DefinitionId::new("affordance.wash_hands"),
                display_name: "Wash your hands".to_owned(),
                recovers: None,
                restocks: None,
                slot: DefinitionId::new("slot.use"),
                capability: Capability::Hands,
                duration_ticks: 1,
            }],
        },
    );
    id
}

#[test]
fn in_world_clock_advances_one_minute_per_tick_from_authored_start() {
    let mut simulation = load_simulation();
    assert_eq!(
        simulation.time_of_day(),
        TimeOfDay {
            hour: 16,
            minute: 0
        }
    );

    for _ in 0..30 {
        simulation.advance_tick();
    }
    let expected = TimeOfDay {
        hour: 16,
        minute: 30,
    };
    assert_eq!(simulation.time_of_day(), expected);
    assert_eq!(simulation.cottage_snapshot().time_of_day, expected);
}

fn invitation_count(simulation: &Simulation) -> usize {
    simulation
        .event_ledger()
        .iter()
        .filter(|event| matches!(event.kind, WorldEventKind::NeighbourInvitation { .. }))
        .count()
}

#[test]
fn the_neighbour_calls_round_but_says_nothing_until_spoken_to() {
    let mut simulation = load_simulation();
    let neighbour = simulation
        .resident_by_definition(&DefinitionId::new("person.neighbour"))
        .expect("the neighbour is a spawned resident");
    let doorstep = TilePosition {
        place: 0,
        x: 11,
        y: 1,
    };

    // The clock alone delivers nothing, however long the household waits.
    for _ in 0..90 {
        simulation.advance_tick();
    }
    assert_eq!(invitation_count(&simulation), 0);
    // She has, however, walked from the lane to the doorstep to wait.
    assert_eq!(simulation.resident_position(neighbour), Some(doorstep));
}

#[test]
fn talking_to_the_neighbour_delivers_the_invitation_exactly_once() {
    let mut simulation = load_simulation();

    answer_the_door(&mut simulation);
    assert!(simulation.event_ledger().iter().any(|event| {
        event.kind
            == WorldEventKind::NeighbourInvitation {
                host: DefinitionId::new("person.neighbour"),
                event_at: TimeOfDay {
                    hour: 19,
                    minute: 0,
                },
            }
    }));

    // It is never delivered a second time as the evening continues.
    for _ in 0..60 {
        simulation.advance_tick();
    }
    assert_eq!(invitation_count(&simulation), 1);
}

#[test]
fn the_snapshot_withholds_an_outsiders_inner_life() {
    let mut simulation = load_simulation();
    // Give the neighbour something worth hiding, then let her walk to the door.
    for _ in 0..90 {
        simulation.advance_tick();
    }
    let neighbour = simulation
        .resident_by_definition(&DefinitionId::new("person.neighbour"))
        .expect("the neighbour is a spawned resident");

    let seen = resident_snapshot(&simulation, neighbour);
    // The player sees where she is and what she is called, and nothing else.
    assert_eq!(seen.display_name, "Sylvia Prentice");
    assert!(!seen.household);
    assert!(
        seen.private.is_none(),
        "an outsider's private state must be absent, not blank"
    );

    // The household, by contrast, is fully visible to the player.
    assert!(resident_snapshot(&simulation, SimId(1)).private.is_some());
}

#[test]
fn the_developer_projection_shows_everyone() {
    let mut simulation = load_simulation();
    for _ in 0..90 {
        simulation.advance_tick();
    }
    let neighbour = simulation
        .resident_by_definition(&DefinitionId::new("person.neighbour"))
        .expect("the neighbour is a spawned resident");

    let developer = simulation.developer_snapshot();
    let seen = developer
        .residents
        .iter()
        .find(|resident| resident.id == neighbour)
        .expect("the neighbour is in the developer projection");
    assert!(
        seen.private.is_some(),
        "the developer view exists precisely to show what the player may not"
    );
    // It is still a separate projection: the ordinary one is unchanged.
    assert!(
        resident_snapshot(&simulation, neighbour).private.is_none(),
        "the developer view must not affect the ordinary projection"
    );
}

#[test]
fn the_neighbour_takes_no_player_orders() {
    let simulation = load_simulation();
    let neighbour = simulation
        .resident_by_definition(&DefinitionId::new("person.neighbour"))
        .expect("the neighbour is a spawned resident");

    // She is a resident of the village, not of the player's household.
    assert!(
        !resident_snapshot(&simulation, neighbour).household,
        "the neighbour must not be presented as household"
    );
}

/// The private half of a household member's snapshot. Panics for an outsider,
/// which is the point: their private state is absent rather than blank.
fn private_snapshot(simulation: &Simulation, resident: SimId) -> HouseholdPrivateSnapshot {
    resident_snapshot(simulation, resident)
        .private
        .expect("household residents project their private state")
}

fn resident_snapshot(simulation: &Simulation, resident: SimId) -> ClientResidentSnapshot {
    simulation
        .cottage_snapshot()
        .residents
        .into_iter()
        .find(|candidate| candidate.id == resident)
        .expect("resident is present in the snapshot")
}

#[test]
fn the_invitation_commits_the_household_and_they_attend_after_it_starts() {
    let mut simulation = load_simulation();
    let attendee = SimId(2); // Mara has no toilet need to divert her.

    // Answering the door is what commits the household.
    answer_the_door(&mut simulation);
    assert!(private_snapshot(&simulation, attendee).attending_quiz);

    // The commitment is dormant until the 19:00 event time: she is still at
    // the cottage rather than on her way to the King's Head.
    assert_eq!(
        simulation
            .resident_position(attendee)
            .map(|tile| tile.place),
        Some(0)
    );

    // Advance to and past 19:00; the committed resident travels to the pub.
    // Appetite is held down so the subject stays the commitment.
    for _ in 0..220 {
        hold_needs_at_bay(&mut simulation, attendee);
        simulation.advance_tick();
        if simulation
            .event_ledger()
            .iter()
            .any(|event| event.kind == WorldEventKind::QuizArrived { resident: attendee })
        {
            break;
        }
    }
    // Reaching the quiz means crossing the cottage, the front door, the lane
    // and the pub door under ordinary navigation. The plan does not stop at
    // the threshold either: it goes on to the bar, which is why this asserts
    // she is in the King's Head rather than standing on one particular tile.
    assert_eq!(
        simulation
            .resident_position(attendee)
            .map(|tile| tile.place),
        Some(2)
    );
    assert!(
        simulation
            .event_ledger()
            .iter()
            .any(|event| { event.kind == WorldEventKind::QuizArrived { resident: attendee } })
    );
    // Fulfilled commitments clear.
    assert!(!private_snapshot(&simulation, attendee).attending_quiz);
}

#[test]
fn a_player_order_takes_precedence_over_the_quiz_commitment() {
    let mut simulation = load_simulation();
    let resident = SimId(2);
    let elsewhere = TilePosition {
        place: 0,
        x: 10,
        y: 8,
    };

    // Take the invitation, then run on to just before the quiz starts, so the
    // player order is the in-flight work when the commitment tries to
    // activate.
    answer_the_door(&mut simulation);
    while simulation.time_of_day()
        < (TimeOfDay {
            hour: 18,
            minute: 50,
        })
    {
        simulation.advance_tick();
    }
    assert!(private_snapshot(&simulation, resident).attending_quiz);
    let task = PlayerTaskId(900);
    simulation.submit_player_command(PlayerCommand::QueueGoTo {
        task,
        resident,
        destination: elsewhere,
        priority: 0,
    });

    // The commitment activates at 19:00 but yields to the player order, so
    // the resident goes where the player sent them.
    for _ in 0..40 {
        hold_needs_at_bay(&mut simulation, resident);
        simulation.advance_tick();
        if simulation.resident_position(resident) == Some(elsewhere) {
            break;
        }
    }
    assert!(simulation.time_of_day() >= PUB_OPENS_AT);
    assert_eq!(simulation.resident_position(resident), Some(elsewhere));
    // The commitment was never overridden away — it is still held, ready to
    // resume now the player queue is empty.
    assert!(private_snapshot(&simulation, resident).attending_quiz);
}

#[test]
fn time_of_day_maps_and_wraps_across_a_day() {
    assert_eq!(
        TimeOfDay::from_minute_of_day(0),
        TimeOfDay { hour: 0, minute: 0 }
    );
    assert_eq!(
        TimeOfDay::from_minute_of_day(23 * 60 + 59),
        TimeOfDay {
            hour: 23,
            minute: 59
        }
    );
    // A full day plus 90 minutes wraps to 01:30.
    assert_eq!(
        TimeOfDay::from_minute_of_day(24 * 60 + 90),
        TimeOfDay {
            hour: 1,
            minute: 30
        }
    );
    let quiz = TimeOfDay {
        hour: 19,
        minute: 0,
    };
    assert_eq!(TimeOfDay::from_minute_of_day(quiz.minute_of_day()), quiz);
}

#[test]
fn embedded_content_matches_the_on_disk_fixture() {
    let on_disk =
        ScenarioContent::load_cottage_arrival(content_root()).expect("fixture loads from disk");
    let embedded =
        ScenarioContent::embedded_cottage_arrival().expect("fixture loads from embedded RON");
    assert_eq!(
        on_disk, embedded,
        "compiled-in content must match the authored files"
    );
}

#[test]
fn cottage_fixture_assigns_readable_definitions_and_monotonic_sim_ids() {
    let simulation = load_simulation();

    assert_eq!(simulation.seed(), 4_243);
    assert_eq!(
        simulation.residents(),
        vec![
            (SimId(1), DefinitionId::new("person.newcomer_a")),
            (SimId(2), DefinitionId::new("person.newcomer_b")),
            // The neighbour is an ordinary resident, spawned in scenario
            // order after the household she calls on, and the landlord after
            // her.
            (SimId(3), DefinitionId::new("person.neighbour")),
            (SimId(4), DefinitionId::new("person.landlord")),
        ]
    );
}

#[test]
fn duplicate_initial_placements_are_rejected() {
    let mut content = ScenarioContent::load_cottage_arrival(content_root()).expect("fixture loads");
    content.scenario.placements[1].position = content.scenario.placements[0].position;

    assert!(matches!(
        Simulation::from_content(content),
        Err(ContentError::DuplicatePlacement {
            person,
            occupied_by,
            position: TilePosition {
                place: 0,
                x: 1,
                y: 1,
            },
        }) if person == DefinitionId::new("person.newcomer_b")
            && occupied_by == DefinitionId::new("person.newcomer_a")
    ));
}

#[test]
fn published_events_are_only_observable_on_the_next_tick() {
    let mut simulation = load_simulation();

    simulation.advance_tick();
    assert!(simulation.ingested_events().is_empty());
    assert_eq!(simulation.event_ledger().len(), 1);

    simulation.advance_tick();
    assert_eq!(
        simulation.ingested_events(),
        &[WorldEvent {
            tick: 1,
            kind: WorldEventKind::TickCompleted {
                keyed_marker: keyed_draw(4_243, 1, 1, 0),
            },
        }]
    );
}

#[test]
fn fixed_seed_fixture_has_repeatable_seed_derived_events() {
    let mut first = load_simulation();
    let mut second = load_simulation();
    let mut different_seed = load_simulation_with_seed(8_484);

    for _ in 0..3 {
        first.advance_tick();
        second.advance_tick();
        different_seed.advance_tick();
    }

    assert_eq!(first.seed(), second.seed());
    assert_eq!(first.residents(), second.residents());
    assert_eq!(first.event_ledger(), second.event_ledger());
    assert_eq!(first.ingested_events(), second.ingested_events());
    assert_ne!(first.event_ledger(), different_seed.event_ledger());
}

#[test]
fn a_resident_can_travel_from_the_cottage_to_the_kings_head_bar() {
    let mut simulation = load_simulation();
    let resident = SimId(1);
    let bar = TilePosition {
        place: 2,
        x: 8,
        y: 8,
    };
    // The bar is an authored object inside the King's Head, which is its own
    // place rather than a corner of the cottage's ground floor. It is solid,
    // so it is stood at rather than stood on.
    assert!(simulation.cottage_snapshot().objects.iter().any(|object| {
        object.id == DefinitionId::new("object.kings_head_bar")
            && object.position == bar
            && object.solid
    }));
    let at_the_bar = TilePosition {
        place: 2,
        x: 7,
        y: 8,
    };

    // Getting there crosses three places and two doors, so the walk is longer
    // than the single open field it replaced.
    assert!(simulation.begin_go_to(resident, at_the_bar));
    for _ in 0..120 {
        hold_needs_at_bay(&mut simulation, resident);
        simulation.advance_tick();
        if simulation.resident_position(resident) == Some(at_the_bar) {
            break;
        }
    }
    assert_eq!(simulation.resident_position(resident), Some(at_the_bar));
    simulation.advance_tick();
    assert!(simulation.event_ledger().iter().any(|event| {
        event.kind
            == WorldEventKind::GoToArrived {
                resident,
                destination: at_the_bar,
            }
    }));
}

#[test]
fn a_solid_fixture_cannot_be_walked_through_or_stood_on() {
    let mut simulation = load_simulation();
    let bar = TilePosition {
        place: 2,
        x: 8,
        y: 8,
    };
    // Walking onto solid furniture is not a route the simulation will plan.
    assert!(!simulation.is_walkable_tile(bar));

    // Ordering a drink still works: the approach lands next to the bar rather
    // than on top of it.
    let resident = SimId(2);
    simulation.submit_player_command(PlayerCommand::QueueUseObject {
        task: PlayerTaskId(8_100),
        resident,
        object: DefinitionId::new("object.kings_head_bar"),
        affordance: DefinitionId::new("affordance.order_drink"),
        priority: 0,
    });
    for _ in 0..160 {
        simulation.advance_tick();
        if simulation.object_slot_claimant(
            &DefinitionId::new("object.kings_head_bar"),
            &DefinitionId::new("slot.serve"),
        ) == Some(resident)
        {
            break;
        }
    }
    let standing = simulation
        .resident_position(resident)
        .expect("the resident is somewhere");
    assert_ne!(standing, bar, "nobody stands on the bar");
    assert_eq!(standing.place, bar.place, "but they are at it, in the pub");
    assert_eq!(
        (standing.x - bar.x).abs() + (standing.y - bar.y).abs(),
        1,
        "and adjacent to it"
    );
}

#[test]
fn solid_furniture_may_not_block_a_threshold() {
    let mut content = ScenarioContent::load_cottage_arrival(content_root()).expect("fixture loads");
    // Shove the stove into the cottage's front door.
    let door = content
        .map
        .portals
        .iter()
        .find(|portal| portal.id == DefinitionId::new("portal.cottage_front_door"))
        .expect("the front door is authored")
        .from;
    for object in &mut content.objects.objects {
        if object.id == DefinitionId::new("object.cottage_stove") {
            object.position = door;
        }
    }

    assert!(matches!(
        Simulation::from_content(content),
        Err(ContentError::SolidFixtureBlocksAThreshold { .. })
    ));
}

#[test]
fn two_residents_travel_to_the_pub_and_contend_for_the_single_bar_slot() {
    let mut simulation = load_simulation();
    let bar = DefinitionId::new("object.kings_head_bar");
    let serve = DefinitionId::new("slot.serve");
    let order = DefinitionId::new("affordance.order_drink");
    let first = SimId(1);
    let second = SimId(2);
    let near_first = TilePosition {
        place: 2,
        x: 7,
        y: 8,
    };
    let near_second = TilePosition {
        place: 2,
        x: 8,
        y: 7,
    };
    // Keep the walk free of autonomous diversions so the test isolates pub
    // travel and service contention.
    hold_needs_at_bay(&mut simulation, first);
    hold_needs_at_bay(&mut simulation, second);

    assert!(simulation.begin_go_to(first, near_first));
    assert!(simulation.begin_go_to(second, near_second));
    for _ in 0..80 {
        simulation.advance_tick();
        if simulation.resident_position(first) == Some(near_first)
            && simulation.resident_position(second) == Some(near_second)
        {
            break;
        }
    }
    assert_eq!(simulation.resident_position(first), Some(near_first));
    assert_eq!(simulation.resident_position(second), Some(near_second));

    // Both order at the one-slot bar; no slot is claimed before execution.
    assert!(simulation.set_need(first, NeedKind::Toilet, 0));
    assert!(simulation.begin_use_object(first, &bar, &order, 1));
    assert!(simulation.begin_use_object(second, &bar, &order, 0));
    assert_eq!(simulation.object_slot_claimant(&bar, &serve), None);

    // Higher priority is served first; the other waits without reservation.
    simulation.advance_tick();
    assert_eq!(simulation.object_slot_claimant(&bar, &serve), Some(first));
    simulation.advance_tick();
    assert!(simulation.event_ledger().iter().any(|event| {
        event.kind
            == WorldEventKind::ObjectUseWaited {
                resident: second,
                object: bar.clone(),
                affordance: order.clone(),
                blocked_by: first,
            }
    }));

    // After the first is served and releases, the waiting order proceeds.
    for _ in 0..6 {
        simulation.advance_tick();
    }
    assert_eq!(simulation.object_slot_claimant(&bar, &serve), None);
    let started = simulation
        .event_ledger()
        .iter()
        .filter(|event| {
            matches!(
                &event.kind,
                WorldEventKind::ObjectUseStarted { object, .. } if *object == bar
            )
        })
        .count();
    assert_eq!(started, 2, "both residents are eventually served");
}

#[test]
fn taking_the_pargeter_seat_while_open_yields_distinct_perceptions_and_knowledge() {
    let mut simulation = load_simulation();
    let seat = DefinitionId::new("object.pargeter_seat");
    let take = DefinitionId::new("affordance.take_seat");
    let participant = SimId(1);
    let witness = SimId(2);
    // Both tiles are inside the King's Head, so the witness is co-present by
    // being in the same place rather than within some radius of the seat.
    let participant_tile = TilePosition {
        place: 2,
        x: 2,
        y: 10,
    };
    let witness_tile = TilePosition {
        place: 2,
        x: 7,
        y: 8,
    };

    assert!(simulation.begin_go_to(participant, participant_tile));
    assert!(simulation.begin_go_to(witness, witness_tile));
    // Advance into the pub and past opening time (17:00), keeping the
    // participant's toilet need suppressed so the walk is not diverted.
    for _ in 0..120 {
        hold_needs_at_bay(&mut simulation, participant);
        hold_needs_at_bay(&mut simulation, witness);
        simulation.advance_tick();
        let both_arrived = simulation.resident_position(participant) == Some(participant_tile)
            && simulation.resident_position(witness) == Some(witness_tile);
        if both_arrived && simulation.time_of_day() >= PUB_OPENS_AT {
            break;
        }
    }
    assert!(simulation.time_of_day() >= PUB_OPENS_AT);
    assert_eq!(
        simulation.resident_position(participant),
        Some(participant_tile)
    );

    simulation.set_need(participant, NeedKind::Toilet, 0);
    assert!(simulation.begin_use_object(participant, &seat, &take, 0));
    simulation.advance_tick();

    // Everyone in the room sees it, which by now includes the landlord
    // standing at his own bar — so this asserts the witness is among them
    // rather than pinning the whole company.
    assert!(simulation.event_ledger().iter().any(|event| {
        matches!(
            &event.kind,
            WorldEventKind::PargeterSeatTaken {
                participant: who,
                witnessed_by,
            } if *who == participant && witnessed_by.contains(&witness)
        )
    }));
    let snapshot = simulation.cottage_snapshot();
    assert!(snapshot.household_knows_pargeter_custom);
    let perception = |id: SimId| {
        snapshot
            .residents
            .iter()
            .find(|resident| resident.id == id)
            .and_then(|resident| resident.private.as_ref())
            .and_then(|private| private.recent_perception)
    };
    assert_eq!(
        perception(participant),
        Some(ClientPerception::TookPargeterSeat)
    );
    assert_eq!(
        perception(witness),
        Some(ClientPerception::WitnessedPargeterSeat)
    );
}

/// Drives a resident into the corner seat while the pub is open, returning the
/// participant and the witness.
fn stage_the_corner_seat_moment(simulation: &mut Simulation) -> (SimId, SimId) {
    let seat = DefinitionId::new("object.pargeter_seat");
    let take = DefinitionId::new("affordance.take_seat");
    let participant = SimId(1);
    let witness = SimId(2);
    let participant_tile = TilePosition {
        place: 2,
        x: 2,
        y: 10,
    };
    let witness_tile = TilePosition {
        place: 2,
        x: 7,
        y: 8,
    };

    assert!(simulation.begin_go_to(participant, participant_tile));
    assert!(simulation.begin_go_to(witness, witness_tile));
    for _ in 0..120 {
        hold_needs_at_bay(simulation, participant);
        hold_needs_at_bay(simulation, witness);
        simulation.advance_tick();
        if simulation.resident_position(participant) == Some(participant_tile)
            && simulation.resident_position(witness) == Some(witness_tile)
            && simulation.time_of_day() >= PUB_OPENS_AT
        {
            break;
        }
    }
    assert!(simulation.begin_use_object(participant, &seat, &take, 0));
    simulation.advance_tick();
    (participant, witness)
}

#[test]
fn a_witnessed_slight_is_remembered_and_moves_the_witness_against_the_participant() {
    let mut simulation = load_simulation();
    let (participant, witness) = stage_the_corner_seat_moment(&mut simulation);

    // The witness remembers tutting, and the memory is about the man who sat
    // down rather than about themselves.
    let remembered = simulation.memories(witness);
    assert_eq!(remembered.len(), 1);
    assert_eq!(
        remembered[0].perception,
        ClientPerception::WitnessedPargeterSeat
    );
    assert_eq!(remembered[0].about, participant);

    // The entry is directional: the witness thinks less of him, while he holds
    // nothing at all about them.
    let held = simulation
        .relationship(witness, participant)
        .expect("the witness now holds something about the participant");
    assert_eq!(held.get(&RelationshipDimension::Respect), Some(&-6));
    assert_eq!(held.get(&RelationshipDimension::Grievance), Some(&4));
    assert!(
        simulation.relationship(participant, witness).is_none(),
        "the participant should hold nothing about the witness"
    );

    // He does, however, remember his own gaffe and feel less comfortable for it.
    let own = simulation.memories(participant);
    assert_eq!(own[0].perception, ClientPerception::TookPargeterSeat);
    assert_eq!(
        simulation
            .relationship(participant, participant)
            .and_then(|held| held.get(&RelationshipDimension::Comfort)),
        Some(&-8)
    );
}

#[test]
fn a_village_saved_mid_plan_reloads_into_the_same_evening() {
    let mut original = load_simulation();
    // Get the evening genuinely under way: an invitation accepted, a walk in
    // flight, and an order queued behind it, so the save has live plan state
    // rather than a fresh world.
    answer_the_door(&mut original);
    original.submit_player_command(PlayerCommand::QueueUseObject {
        task: PlayerTaskId(7_001),
        resident: SimId(1),
        object: DefinitionId::new("object.cottage_toilet"),
        affordance: DefinitionId::new("affordance.use_toilet"),
        priority: 0,
    });
    original.advance_tick();
    assert!(!original.memories(SimId(1)).is_empty() || original.tick() > 0);

    let save = original.save();
    let mut restored = Simulation::restore(
        ScenarioContent::load_cottage_arrival(content_root()).expect("fixture loads"),
        save,
    )
    .expect("a save of this village restores into it");

    // The restored village must be at the same instant.
    assert_eq!(restored.tick(), original.tick());
    assert_eq!(restored.time_of_day(), original.time_of_day());
    assert_eq!(
        restored.event_ledger().len(),
        original.event_ledger().len(),
        "the ledger travels with the save"
    );

    // And must go on to have the same evening. This is the whole claim of
    // deterministic continuation, and it is cheap to make here because
    // keyed_draw has no stream cursor to restore wrongly.
    let mark = original.event_ledger().len();
    for _ in 0..120 {
        original.advance_tick();
        restored.advance_tick();
    }
    assert_eq!(restored.tick(), original.tick());
    assert_eq!(
        &restored.event_ledger()[mark..],
        &original.event_ledger()[mark..],
        "a restored village must continue identically, not merely start identically"
    );
}

#[test]
fn a_save_refuses_content_it_was_not_played_against() {
    let mut simulation = load_simulation();
    simulation.advance_tick();
    let mut save = simulation.save();
    // Somebody edited the cottage between saving and loading.
    save.content_digest ^= 0xFFFF;

    let outcome = Simulation::restore(
        ScenarioContent::load_cottage_arrival(content_root()).expect("fixture loads"),
        save,
    );
    assert!(
        matches!(outcome, Err(RestoreError::Content(_))),
        "a save must refuse content it was not played against rather than \
         restoring residents into walls"
    );
}

#[test]
fn a_save_round_trips_through_its_stored_text() {
    let mut simulation = load_simulation();
    answer_the_door(&mut simulation);
    let text = vellum_save::encode::<_, std::convert::Infallible>(&simulation.save())
        .expect("a village serialises");
    // The envelope is the fleet's: a format number, a self-hash, and a payload
    // a human can open.
    assert!(text.contains("format: 1"));
    assert!(text.contains("hash:"));

    let decoded: CottageSave = vellum_save::decode(&text).expect("its own text decodes");
    let restored = Simulation::restore(
        ScenarioContent::load_cottage_arrival(content_root()).expect("fixture loads"),
        decoded,
    )
    .expect("and restores");
    assert_eq!(restored.tick(), simulation.tick());
}

#[test]
fn a_corrupted_save_is_refused_rather_than_half_loaded() {
    let simulation = load_simulation();
    let text = vellum_save::encode::<_, std::convert::Infallible>(&simulation.save())
        .expect("a village serialises");
    // Truncate the payload without touching the recorded hash.
    let damaged = text.replacen("start_minute_of_day:960", "start_minute_of_day:1", 1);
    assert_ne!(damaged, text, "the test needs to actually damage something");

    assert!(matches!(
        vellum_save::decode::<CottageSave>(&damaged),
        Err(vellum_save::LoadError::Corrupt { .. })
    ));
}

#[test]
fn the_most_pressing_need_wins_and_then_keeps_its_resident() {
    let mut simulation = load_simulation();
    let resident = SimId(2);
    hold_needs_at_bay(&mut simulation, resident);

    // Hunger past its threshold, cold not quite.
    simulation.set_need(resident, NeedKind::Hunger, 75);
    simulation.set_need(resident, NeedKind::Warmth, 40);
    simulation.advance_tick();
    assert_eq!(
        simulation.intention(resident),
        Some(DefinitionId::new("intention.eat"))
    );

    // Cold now edges ahead of hunger on the raw curves, but hunger holds its
    // resident: reconsidering from scratch every tick would have them trading
    // between the stove and the hearth while neither got answered. The margin
    // is deliberately narrow, because hysteresis is for near ties — a
    // genuinely more pressing need is still meant to win.
    simulation.set_need(resident, NeedKind::Warmth, 82);
    simulation.advance_tick();
    assert_eq!(
        simulation.intention(resident),
        Some(DefinitionId::new("intention.eat"))
    );

    // Only once hunger falls away does the cold take over.
    simulation.set_need(resident, NeedKind::Hunger, 10);
    simulation.advance_tick();
    assert_eq!(
        simulation.intention(resident),
        Some(DefinitionId::new("intention.warm_up"))
    );
}

#[test]
fn a_far_more_pressing_need_still_overrides_what_somebody_started() {
    let mut simulation = load_simulation();
    let resident = SimId(2);
    hold_needs_at_bay(&mut simulation, resident);

    simulation.set_need(resident, NeedKind::Hunger, 75);
    simulation.advance_tick();
    assert_eq!(
        simulation.intention(resident),
        Some(DefinitionId::new("intention.eat"))
    );

    // Hysteresis holds a near tie, not a rout. A bladder at 95 is the only
    // thing in the world, and no amount of already having started lunch
    // should keep somebody at the stove.
    simulation.set_need(resident, NeedKind::Toilet, 95);
    simulation.advance_tick();
    assert_eq!(
        simulation.intention(resident),
        Some(DefinitionId::new("intention.relieve_yourself"))
    );
}

fn pub_hours() -> DefinitionId {
    DefinitionId::new("initiative.pub_hours")
}

/// Sends a household member to have a word with whoever is named, and runs on
/// until they have. Used to voice a view on the landlord's application.
fn have_a_word_with(simulation: &mut Simulation, speaker: SimId, person: &str, task: u64) {
    simulation.submit_player_command(PlayerCommand::QueueUseObject {
        task: PlayerTaskId(task),
        resident: speaker,
        object: DefinitionId::new(person),
        affordance: DefinitionId::new(if person == "person.landlord" {
            "affordance.talk_to_landlord"
        } else {
            "affordance.talk"
        }),
        priority: 0,
    });
    for _ in 0..200 {
        hold_needs_at_bay(simulation, speaker);
        simulation.advance_tick();
        if simulation
            .event_ledger()
            .iter()
            .any(|event| matches!(&event.kind, WorldEventKind::PlayerCommandAccepted { task: t } if t.0 == task))
            && !simulation.resident_has_open_task(speaker)
        {
            return;
        }
    }
}

#[test]
fn an_initiative_is_posted_but_unknown_until_somebody_reads_the_board() {
    let simulation = load_simulation();

    // The application is public from the start — it is on the board.
    assert!(
        simulation
            .notices()
            .iter()
            .any(|(id, notice)| *id == pub_hours() && notice.contains("later hours"))
    );
    // But the household have not read it, so it is not theirs to know.
    assert!(!simulation.household_knows_of(&pub_hours()));
}

#[test]
fn reading_the_board_is_how_the_household_learn_of_it() {
    let mut simulation = load_simulation();
    let reader = SimId(2);
    simulation.submit_player_command(PlayerCommand::QueueUseObject {
        task: PlayerTaskId(4_100),
        resident: reader,
        object: DefinitionId::new("object.village_noticeboard"),
        affordance: DefinitionId::new("affordance.read_the_board"),
        priority: 0,
    });
    for _ in 0..300 {
        hold_needs_at_bay(&mut simulation, reader);
        simulation.advance_tick();
        if simulation.household_knows_of(&pub_hours()) {
            break;
        }
    }

    assert!(simulation.household_knows_of(&pub_hours()));
    assert!(simulation.event_ledger().iter().any(|event| {
        matches!(&event.kind, WorldEventKind::NoticeRead { initiative, .. } if *initiative == pub_hours())
    }));
}

#[test]
fn a_stance_comes_from_what_somebody_already_holds() {
    let mut simulation = load_simulation();
    let villager = SimId(2);
    let landlord = simulation
        .resident_by_definition(&DefinitionId::new("person.landlord"))
        .expect("the landlord is spawned");

    // Having met nobody involved is having nothing to say, rather than being
    // neutral and still counting as a body in the room.
    assert_eq!(simulation.stance_of(villager, &pub_hours()), None);

    // Thinking well of him is being for it.
    simulation.set_relationship(villager, landlord, RelationshipDimension::Respect, 20);
    assert_eq!(
        simulation.stance_of(villager, &pub_hours()),
        Some(Stance::For)
    );

    // A settled bad opinion outweighs the arithmetic that produced it.
    for _ in 0..4 {
        simulation.record_belief_evidence(
            villager,
            landlord,
            BeliefTopic::Inconsiderate,
            ClientPerception::WitnessedPargeterSeat,
        );
    }
    simulation.advance_tick();
    assert!(simulation.holds_label(villager, landlord, BeliefTopic::Inconsiderate));
    assert_eq!(
        simulation.stance_of(villager, &pub_hours()),
        Some(Stance::Against)
    );
}

#[test]
fn enough_voices_carry_the_application() {
    let mut simulation = load_simulation();
    let landlord = simulation
        .resident_by_definition(&DefinitionId::new("person.landlord"))
        .expect("the landlord is spawned");
    // Both newcomers think well of him.
    for villager in [SimId(1), SimId(2)] {
        simulation.set_relationship(villager, landlord, RelationshipDimension::Respect, 20);
    }

    have_a_word_with(&mut simulation, SimId(2), "person.landlord", 4_200);
    assert_eq!(simulation.voices(&pub_hours()), (1, 0));
    // One voice is not enough; the stage holds.
    assert_eq!(
        simulation.initiative_stage(&pub_hours()),
        Some(DefinitionId::new("stage.gathering_support"))
    );

    have_a_word_with(&mut simulation, SimId(1), "person.landlord", 4_201);
    assert_eq!(
        simulation.initiative_stage(&pub_hours()),
        Some(DefinitionId::new("stage.granted")),
        "two villagers speaking for it should carry it"
    );
    // And the board says so now, without anybody rewriting it.
    assert!(
        simulation
            .notices()
            .iter()
            .any(|(_, notice)| notice.contains("has its later hours"))
    );
}

#[test]
fn a_meeting_nobody_spoke_at_lets_the_application_lapse() {
    let mut simulation = load_simulation();
    // Nobody has any view of the landlord, so nobody says anything.
    for _ in 0..400 {
        simulation.advance_tick();
        if simulation.time_of_day()
            >= (TimeOfDay {
                hour: 21,
                minute: 0,
            })
        {
            break;
        }
    }

    // Neglect is an outcome. The date arriving settles it as surely as a
    // campaign would have.
    assert_eq!(
        simulation.initiative_stage(&pub_hours()),
        Some(DefinitionId::new("stage.lapsed"))
    );
}

#[test]
fn somebody_hungry_cooks_the_best_thing_the_larder_can_supply() {
    let mut simulation = load_simulation();
    let resident = SimId(2);
    let larder = DefinitionId::new("object.cottage_larder");
    hold_needs_at_bay(&mut simulation, resident);
    simulation.set_need(resident, NeedKind::Hunger, 90);

    for _ in 0..400 {
        simulation.advance_tick();
        if simulation.need(resident, NeedKind::Hunger).unwrap_or(255) < 30 {
            break;
        }
    }

    // Pasta is the best thing in, so pasta is what gets made — and the cheese
    // goes in with it, because it was there.
    assert!(simulation.event_ledger().iter().any(|event| {
        matches!(
            &event.kind,
            WorldEventKind::MealPrepared { recipe, extras, .. }
                if *recipe == DefinitionId::new("recipe.supper") && *extras == 1
        )
    }));
    // The ingredients came out of the cupboard.
    assert_eq!(
        simulation.stock_of(&larder, &DefinitionId::new("item.pasta")),
        1
    );
    assert_eq!(
        simulation.stock_of(&larder, &DefinitionId::new("item.cheese")),
        0
    );
    // And it was eaten rather than carried about.
    assert!(simulation.carrying(resident).is_none());
}

#[test]
fn an_empty_cupboard_sends_somebody_to_the_next_best_thing() {
    let mut content = ScenarioContent::load_cottage_arrival(content_root()).expect("fixture loads");
    // Clear out everything a proper supper needs, leaving only bread.
    for object in &mut content.objects.objects {
        if object.id == DefinitionId::new("object.cottage_larder") {
            object
                .stocks
                .retain(|stack| stack.item == DefinitionId::new("item.bread"));
        }
    }
    let mut simulation = Simulation::from_content(content).expect("fixture resolves");
    let resident = SimId(2);
    hold_needs_at_bay(&mut simulation, resident);
    simulation.set_need(resident, NeedKind::Hunger, 90);

    for _ in 0..400 {
        simulation.advance_tick();
        if simulation.need(resident, NeedKind::Hunger).unwrap_or(255) < 50 {
            break;
        }
    }

    // The conduct stack passes over the supper it cannot make and falls to
    // toast — somebody makes toast because there is bread.
    assert!(simulation.event_ledger().iter().any(|event| {
        matches!(
            &event.kind,
            WorldEventKind::MealPrepared { recipe, .. }
                if *recipe == DefinitionId::new("recipe.toast")
        )
    }));
    assert!(!simulation.event_ledger().iter().any(|event| {
        matches!(
            &event.kind,
            WorldEventKind::MealPrepared { recipe, .. }
                if *recipe == DefinitionId::new("recipe.supper")
        )
    }));
}

#[test]
fn cheese_makes_it_a_better_supper() {
    // The same dish answers more hunger when the optional ingredient was in.
    let with_cheese = hunger_answered_by_supper(true);
    let without = hunger_answered_by_supper(false);
    assert!(
        with_cheese > without,
        "cheese should make it a better supper: {with_cheese} vs {without}"
    );
}

/// Runs one supper and reports how much hunger it answered.
fn hunger_answered_by_supper(cheese: bool) -> u8 {
    let mut content = ScenarioContent::load_cottage_arrival(content_root()).expect("fixture loads");
    for object in &mut content.objects.objects {
        if object.id == DefinitionId::new("object.cottage_larder") && !cheese {
            object
                .stocks
                .retain(|stack| stack.item != DefinitionId::new("item.cheese"));
        }
    }
    let mut simulation = Simulation::from_content(content).expect("fixture resolves");
    let resident = SimId(2);
    hold_needs_at_bay(&mut simulation, resident);
    simulation.set_need(resident, NeedKind::Hunger, 90);

    for _ in 0..400 {
        simulation.advance_tick();
        if let Some(WorldEventKind::NeedRecovered { value, .. }) = simulation
            .event_ledger()
            .iter()
            .rev()
            .find(|event| matches!(event.kind, WorldEventKind::NeedRecovered { .. }))
            .map(|event| event.kind.clone())
        {
            return 90 - value.min(90);
        }
    }
    0
}

#[test]
fn an_affordance_answers_the_need_it_declares() {
    let mut simulation = load_simulation();
    let resident = SimId(2);
    hold_needs_at_bay(&mut simulation, resident);
    simulation.set_need(resident, NeedKind::Hygiene, 90);

    // Nothing in the simulation knows a sink serves Hygiene; the affordance
    // says so, and the conduct is resolved by that declaration.
    for _ in 0..200 {
        simulation.advance_tick();
        if simulation.need(resident, NeedKind::Hygiene) == Some(10) {
            break;
        }
    }
    assert_eq!(
        simulation.need(resident, NeedKind::Hygiene),
        Some(10),
        "washing should have answered the need it declares"
    );
    assert!(simulation.event_ledger().iter().any(|event| {
        matches!(
            event.kind,
            WorldEventKind::NeedRecovered {
                need: NeedKind::Hygiene,
                ..
            }
        )
    }));
}

#[test]
fn an_intention_nobody_can_answer_is_refused_at_load() {
    let mut content = ScenarioContent::load_cottage_arrival(content_root()).expect("fixture loads");
    // Strip the conduct method that answers hunger, leaving a person who can
    // want something their conduct cannot deliver.
    for conduct in &mut content.conducts {
        conduct
            .methods
            .retain(|method| method.slot != DefinitionId::new("conduct.eat"));
    }

    // Conducts are resolved at runtime so context can change the answer, which
    // would otherwise turn this into a resident who silently never acts. It is
    // asked once at load instead, while there is somebody to tell.
    assert!(matches!(
        Simulation::from_content(content),
        Err(ContentError::NoConductAnswersIntention { .. })
    ));
}

#[test]
fn a_label_needs_a_higher_bar_to_apply_than_to_keep() {
    let belief = BeliefDefinition {
        confidence_per_evidence: 25,
        confidence_decay_per_tick: 1,
        enter_at: 60,
        exit_at: 35,
    };

    // Below the entry threshold it is not applied at all.
    assert!(!label_applies(59, false, &belief));
    assert!(label_applies(60, false, &belief));

    // Once held it survives the gap between the thresholds, which is what
    // stops a reputation flickering on and off at a boundary.
    assert!(label_applies(59, true, &belief));
    assert!(label_applies(36, true, &belief));
    assert!(!label_applies(35, true, &belief));
}

#[test]
fn one_slight_is_not_enough_but_repetition_settles_into_an_opinion() {
    let mut simulation = load_simulation();
    let participant = SimId(1);
    let witness = SimId(2);

    // One incident falls short of the authored entry threshold of 60.
    simulation.record_belief_evidence(
        witness,
        participant,
        BeliefTopic::Inconsiderate,
        ClientPerception::WitnessedPargeterSeat,
    );
    simulation.advance_tick();
    assert!(!simulation.holds_label(witness, participant, BeliefTopic::Inconsiderate));

    // A third one carries it over.
    for _ in 0..2 {
        simulation.record_belief_evidence(
            witness,
            participant,
            BeliefTopic::Inconsiderate,
            ClientPerception::WitnessedPargeterSeat,
        );
        simulation.advance_tick();
    }
    assert!(simulation.holds_label(witness, participant, BeliefTopic::Inconsiderate));
    // And it is directional — he thinks nothing of her for it.
    assert!(!simulation.holds_label(participant, witness, BeliefTopic::Inconsiderate));
}

#[test]
fn an_opinion_nobody_renews_lifts_on_its_own() {
    let mut simulation = load_simulation();
    let participant = SimId(1);
    let witness = SimId(2);
    for _ in 0..3 {
        simulation.record_belief_evidence(
            witness,
            participant,
            BeliefTopic::Inconsiderate,
            ClientPerception::WitnessedPargeterSeat,
        );
        simulation.advance_tick();
    }
    assert!(simulation.holds_label(witness, participant, BeliefTopic::Inconsiderate));

    // Confidence ebbs by 1 a tick, so it takes a while to fall past 35.
    for _ in 0..60 {
        simulation.advance_tick();
    }
    assert!(
        !simulation.holds_label(witness, participant, BeliefTopic::Inconsiderate),
        "a reputation nobody keeps alive should lift"
    );
}

#[test]
fn someone_who_disapproves_of_another_attendee_stands_further_off() {
    // Without an opinion, the household takes adjacent tiles at the venue.
    let mut ordinary = load_simulation();
    answer_the_door(&mut ordinary);
    let politely = ordinary
        .commitment_destination(SimId(2))
        .expect("Mara commits to the quiz");

    // With one, she puts some distance between them — the belief reaching
    // behaviour rather than only the status card.
    //
    // The evidence lands just before she answers the door, because confidence
    // ebbs: an opinion formed at the start of the evening would have lifted
    // again by the time the invitation arrived, which is the system working
    // rather than the test failing.
    let mut aggrieved = load_simulation();
    for _ in 0..31 {
        aggrieved.advance_tick();
    }
    for _ in 0..4 {
        aggrieved.record_belief_evidence(
            SimId(2),
            SimId(1),
            BeliefTopic::Inconsiderate,
            ClientPerception::WitnessedPargeterSeat,
        );
    }
    aggrieved.advance_tick();
    assert!(aggrieved.holds_label(SimId(2), SimId(1), BeliefTopic::Inconsiderate));

    aggrieved.submit_player_command(PlayerCommand::QueueUseObject {
        task: PlayerTaskId(9_100),
        resident: SimId(2),
        object: DefinitionId::new("person.neighbour"),
        affordance: DefinitionId::new("affordance.talk"),
        priority: 0,
    });
    for _ in 0..96 {
        aggrieved.advance_tick();
        if invitation_count(&aggrieved) == 1 {
            break;
        }
    }
    assert_eq!(invitation_count(&aggrieved), 1);
    assert!(
        aggrieved.holds_label(SimId(2), SimId(1), BeliefTopic::Inconsiderate),
        "she should still hold the opinion when the commitment is made"
    );
    let coldly = aggrieved
        .commitment_destination(SimId(2))
        .expect("Mara still commits to the quiz");

    assert_eq!(coldly.x, politely.x + KEEPING_DISTANCE_TILES);
    assert_eq!(coldly.place, politely.place);
}

#[test]
fn weighted_decay_never_rounds_a_slow_forgetter_down_to_never() {
    // Halving a rate of 1 would floor to zero, and a memory that drains by
    // nothing per tick never lapses at all.
    assert_eq!(weighted_decay(1, &[PersonTrait::ThinSkinned]), 1);
    assert_eq!(weighted_decay(4, &[PersonTrait::ThinSkinned]), 2);
    assert_eq!(weighted_decay(4, &[PersonTrait::Forgiving]), 8);
    // A rate authored as nothing stays nothing: that is a memory deliberately
    // authored not to fade, rather than one that fades imperceptibly.
    assert_eq!(weighted_decay(0, &[PersonTrait::Forgiving]), 0);
}

#[test]
fn a_moment_passes_while_the_memory_of_it_stays() {
    let mut simulation = load_simulation();
    let (participant, _) = stage_the_corner_seat_moment(&mut simulation);

    // He is visibly caught up in it at first.
    assert_eq!(
        private_snapshot(&simulation, participant).recent_perception,
        Some(ClientPerception::TookPargeterSeat)
    );

    // The authored window for taking the seat is 15 ticks.
    for _ in 0..20 {
        simulation.advance_tick();
    }
    assert_eq!(
        private_snapshot(&simulation, participant).recent_perception,
        None,
        "the moment should have passed"
    );
    assert!(
        !simulation.memories(participant).is_empty(),
        "the memory of it should outlast the moment"
    );
}

#[test]
fn a_thin_skinned_resident_holds_on_longer_than_a_forgiving_one() {
    let mut simulation = load_simulation();
    // Rowan is authored ThinSkinned and Mara Forgiving, so the same evening
    // should sit differently on them.
    let (participant, witness) = stage_the_corner_seat_moment(&mut simulation);

    for _ in 0..40 {
        simulation.advance_tick();
    }
    let his = simulation.memories(participant);
    let hers = simulation.memories(witness);
    assert!(
        !his.is_empty(),
        "the thin-skinned participant should still be dwelling on it"
    );
    assert!(
        hers.is_empty(),
        "the forgiving witness should have let it go by now"
    );
}

#[test]
fn a_memory_fades_and_lapses_while_the_standing_it_left_remains() {
    let mut simulation = load_simulation();
    let (participant, witness) = stage_the_corner_seat_moment(&mut simulation);

    let sharp = simulation.memories(witness)[0].salience;
    for _ in 0..10 {
        simulation.advance_tick();
    }
    let duller = simulation.memories(witness)[0].salience;
    assert!(
        duller < sharp,
        "salience should drain: was {sharp}, still {duller}"
    );

    // Run long enough for the authored salience to run out entirely.
    for _ in 0..200 {
        simulation.advance_tick();
    }
    assert!(
        simulation.memories(witness).is_empty(),
        "the memory should have lapsed"
    );
    // The evening is forgotten; the residue of it is not.
    assert_eq!(
        simulation
            .relationship(witness, participant)
            .and_then(|held| held.get(&RelationshipDimension::Respect)),
        Some(&-6)
    );
}

#[test]
fn taking_the_seat_before_the_pub_opens_carries_no_social_charge() {
    let mut simulation = load_simulation();
    let seat = DefinitionId::new("object.pargeter_seat");
    let take = DefinitionId::new("affordance.take_seat");

    // The scenario starts at 16:00, before the 17:00 opening.
    assert!(simulation.time_of_day() < PUB_OPENS_AT);
    assert!(simulation.begin_use_object(SimId(1), &seat, &take, 0));
    simulation.advance_tick();

    assert!(
        !simulation
            .event_ledger()
            .iter()
            .any(|event| { matches!(event.kind, WorldEventKind::PargeterSeatTaken { .. }) })
    );
    assert!(
        !simulation
            .cottage_snapshot()
            .household_knows_pargeter_custom
    );
}

#[test]
fn go_to_uses_the_paired_stair_portal_and_emits_arrival() {
    let mut simulation = load_simulation();
    let resident = SimId(1);
    let destination = TilePosition {
        place: 1,
        x: 6,
        y: 5,
    };

    assert!(simulation.begin_go_to(resident, destination));
    for _ in 0..11 {
        simulation.advance_tick();
    }

    assert_eq!(simulation.resident_position(resident), Some(destination));
    simulation.advance_tick();
    assert!(simulation.ingested_events().iter().any(|event| {
        event.kind
            == WorldEventKind::GoToArrived {
                resident,
                destination,
            }
    }));
}

#[test]
fn live_tile_occupancy_waits_without_reserving_future_tiles() {
    let mut simulation = load_simulation();
    let first = SimId(1);
    let second = SimId(2);

    assert!(simulation.begin_go_to(
        first,
        TilePosition {
            place: 0,
            x: 3,
            y: 1,
        },
    ));
    assert!(simulation.begin_go_to(
        second,
        TilePosition {
            place: 0,
            x: 2,
            y: 1,
        },
    ));
    simulation.advance_tick();

    assert_eq!(
        simulation.resident_position(first),
        Some(TilePosition {
            place: 0,
            x: 2,
            y: 1,
        })
    );
    assert_eq!(
        simulation.resident_position(second),
        Some(TilePosition {
            place: 0,
            x: 2,
            y: 2,
        })
    );
    simulation.advance_tick();
    assert!(simulation.ingested_events().iter().any(|event| {
        event.kind
            == WorldEventKind::GoToWaited {
                resident: second,
                blocked_by: first,
                position: TilePosition {
                    place: 0,
                    x: 2,
                    y: 1,
                },
            }
    }));
}

#[test]
fn go_to_replans_when_another_resident_blocks_its_next_step() {
    let mut simulation = load_simulation();
    let resident = SimId(1);
    let blocker = SimId(2);

    assert!(simulation.begin_go_to(
        resident,
        TilePosition {
            place: 0,
            x: 4,
            y: 1,
        },
    ));
    assert!(simulation.begin_go_to_with_priority(
        blocker,
        TilePosition {
            place: 0,
            x: 3,
            y: 1,
        },
        1,
    ));
    simulation.advance_tick();
    assert_eq!(
        simulation.resident_position(blocker),
        Some(TilePosition {
            place: 0,
            x: 2,
            y: 1,
        })
    );

    let route = simulation
        .find_path_avoiding_occupied_tiles(
            resident,
            TilePosition {
                place: 0,
                x: 1,
                y: 1,
            },
            TilePosition {
                place: 0,
                x: 4,
                y: 1,
            },
        )
        .expect("a route around the blocker and its immediate target");
    assert_eq!(
        route.first(),
        Some(&TilePosition {
            place: 0,
            x: 1,
            y: 1,
        })
    );
    assert!(!route.contains(&TilePosition {
        place: 0,
        x: 2,
        y: 1,
    }));
    assert!(!route.contains(&TilePosition {
        place: 0,
        x: 3,
        y: 1,
    }));
}

#[test]
fn higher_priority_approach_claim_wins_a_shared_live_tile() {
    let mut simulation = load_simulation();
    let target = TilePosition {
        place: 0,
        x: 2,
        y: 1,
    };

    assert!(simulation.begin_go_to_with_priority(SimId(1), target, 1));
    assert!(simulation.begin_go_to_with_priority(SimId(2), target, 2));
    simulation.advance_tick();

    assert_eq!(
        simulation.resident_position(SimId(1)),
        Some(TilePosition {
            place: 0,
            x: 1,
            y: 1,
        })
    );
    assert_eq!(simulation.resident_position(SimId(2)), Some(target));
    simulation.advance_tick();
    assert!(simulation.ingested_events().iter().any(|event| {
        event.kind
            == WorldEventKind::GoToWaited {
                resident: SimId(1),
                blocked_by: SimId(2),
                position: target,
            }
    }));
}

#[test]
fn lower_sim_id_wins_an_equal_priority_and_age_shared_live_tile_claim() {
    let mut simulation = load_simulation();
    let target = TilePosition {
        place: 0,
        x: 2,
        y: 1,
    };
    let lower_id = SimId(1);
    let higher_id = SimId(2);

    // Both requests start before the same tick, approach the same
    // unoccupied tile, and deliberately have equal priority and age.
    assert!(simulation.begin_go_to_with_priority(lower_id, target, 0));
    assert!(simulation.begin_go_to_with_priority(higher_id, target, 0));
    simulation.advance_tick();

    assert_eq!(simulation.resident_position(lower_id), Some(target));
    assert_eq!(
        simulation.resident_position(higher_id),
        Some(TilePosition {
            place: 0,
            x: 2,
            y: 2,
        })
    );
    simulation.advance_tick();
    assert!(simulation.ingested_events().iter().any(|event| {
        event.kind
            == WorldEventKind::GoToWaited {
                resident: higher_id,
                blocked_by: lower_id,
                position: target,
            }
    }));
}

#[test]
fn older_approach_claim_wins_a_shared_live_tile_before_sim_id() {
    let mut simulation = load_simulation();
    let target = TilePosition {
        place: 0,
        x: 2,
        y: 1,
    };

    assert!(simulation.begin_go_to(SimId(1), target));
    assert!(simulation.begin_go_to(SimId(2), target));
    // Keep both approaches in the same contention tick while modelling a
    // newer request from resident 1 and an older request from resident 2.
    simulation
        .go_to
        .get_mut(&SimId(1))
        .expect("first resident has a navigation request")
        .request_age = simulation.tick + 1;
    simulation.advance_tick();

    assert_eq!(
        simulation.resident_position(SimId(1)),
        Some(TilePosition {
            place: 0,
            x: 1,
            y: 1,
        })
    );
    assert_eq!(simulation.resident_position(SimId(2)), Some(target));
    simulation.advance_tick();
    assert!(simulation.ingested_events().iter().any(|event| {
        event.kind
            == WorldEventKind::GoToWaited {
                resident: SimId(1),
                blocked_by: SimId(2),
                position: target,
            }
    }));
}

#[test]
fn impossible_go_to_emits_a_semantic_failure() {
    let mut simulation = load_simulation();
    let resident = SimId(1);
    let destination = TilePosition {
        place: 1,
        x: 99,
        y: 99,
    };

    assert!(simulation.begin_go_to(resident, destination));
    simulation.advance_tick();
    simulation.advance_tick();

    assert!(simulation.ingested_events().iter().any(|event| {
        event.kind
            == WorldEventKind::GoToFailed {
                resident,
                destination,
            }
    }));
}

fn toilet_ids() -> (DefinitionId, DefinitionId, DefinitionId) {
    (
        DefinitionId::new("object.cottage_toilet"),
        DefinitionId::new("affordance.use_toilet"),
        DefinitionId::new("slot.use"),
    )
}

#[test]
fn object_requests_do_not_claim_a_slot_or_capability_before_execution() {
    let mut simulation = load_simulation();
    let (toilet, affordance, slot) = toilet_ids();

    assert!(simulation.begin_use_object(SimId(1), &toilet, &affordance, 0));
    assert_eq!(simulation.object_slot_claimant(&toilet, &slot), None);
    assert_eq!(
        simulation.capability_claimant(SimId(1), Capability::Hands),
        None
    );
}

#[test]
fn contested_toilet_waits_then_retries_after_execution_releases_claims() {
    let mut simulation = load_simulation();
    let (toilet, affordance, slot) = toilet_ids();
    let first = SimId(1);
    let second = SimId(2);

    assert!(simulation.begin_use_object(first, &toilet, &affordance, 0));
    assert!(simulation.begin_use_object(second, &toilet, &affordance, 0));
    simulation.advance_tick();

    assert_eq!(simulation.object_slot_claimant(&toilet, &slot), Some(first));
    assert_eq!(
        simulation.capability_claimant(first, Capability::Hands),
        Some(toilet.clone())
    );
    assert_eq!(
        simulation.capability_claimant(second, Capability::Hands),
        None
    );

    simulation.advance_tick();
    assert!(simulation.ingested_events().iter().any(|event| {
        event.kind
            == WorldEventKind::ObjectUseWaited {
                resident: second,
                object: toilet.clone(),
                affordance: affordance.clone(),
                blocked_by: first,
            }
    }));
    assert_eq!(
        simulation.object_slot_claimant(&toilet, &slot),
        Some(second)
    );
    assert_eq!(
        simulation.capability_claimant(first, Capability::Hands),
        None
    );
    assert_eq!(
        simulation.capability_claimant(second, Capability::Hands),
        Some(toilet)
    );
}

#[test]
fn object_claim_order_is_priority_then_request_age_then_sim_id() {
    let (toilet, affordance, _) = toilet_ids();
    let request = |resident, priority, request_age| UseRequest {
        resident,
        object: toilet.clone(),
        affordance: affordance.clone(),
        priority,
        band: ActionBand::Player,
        request_age,
        player_task: None,
    };

    assert_eq!(
        compare_use_requests(&request(SimId(2), 2, 9), &request(SimId(1), 1, 1)),
        std::cmp::Ordering::Less,
        "higher priority wins"
    );
    assert_eq!(
        compare_use_requests(&request(SimId(2), 1, 3), &request(SimId(1), 1, 4)),
        std::cmp::Ordering::Less,
        "older request wins equal priority"
    );
    assert_eq!(
        compare_use_requests(&request(SimId(1), 1, 3), &request(SimId(2), 1, 3)),
        std::cmp::Ordering::Less,
        "lower SimId wins a complete tie"
    );
}

#[test]
fn higher_priority_request_wins_the_same_tick_contention() {
    let mut simulation = load_simulation();
    let (toilet, affordance, slot) = toilet_ids();

    assert!(simulation.begin_use_object(SimId(1), &toilet, &affordance, 1));
    assert!(simulation.begin_use_object(SimId(2), &toilet, &affordance, 2));
    simulation.advance_tick();

    assert_eq!(
        simulation.object_slot_claimant(&toilet, &slot),
        Some(SimId(2))
    );
}

#[test]
fn player_command_is_validated_next_tick_and_receipt_is_deferred() {
    let mut simulation = load_simulation();
    let (toilet, affordance, slot) = toilet_ids();
    let task = PlayerTaskId(41);

    simulation.submit_player_command(PlayerCommand::QueueUseObject {
        task,
        resident: SimId(1),
        object: toilet.clone(),
        affordance: affordance.clone(),
        priority: 3,
    });
    assert_eq!(simulation.object_slot_claimant(&toilet, &slot), None);
    assert!(simulation.ingested_events().is_empty());

    // The command is validated on the next tick and its receipt reaches the
    // ledger there, while remaining unobservable until the tick after.
    simulation.advance_tick();
    assert!(simulation.ingested_events().is_empty());
    assert!(
        simulation
            .event_ledger()
            .iter()
            .any(|event| { event.kind == WorldEventKind::PlayerCommandAccepted { task } })
    );

    simulation.advance_tick();
    assert!(
        simulation
            .ingested_events()
            .iter()
            .any(|event| { event.kind == WorldEventKind::PlayerCommandAccepted { task } })
    );

    // The claim itself lands once the resident has walked to the fixture.
    advance_until_slot_claimed(&mut simulation, &toilet, &slot, SimId(1));
}

#[test]
fn invalid_player_command_is_rejected_without_claims() {
    let mut simulation = load_simulation();
    let (_, affordance, slot) = toilet_ids();
    let task = PlayerTaskId(42);
    let invalid_object = DefinitionId::new("object.missing_toilet");

    simulation.submit_player_command(PlayerCommand::QueueUseObject {
        task,
        resident: SimId(1),
        object: invalid_object,
        affordance,
        priority: 0,
    });
    simulation.advance_tick();

    assert_eq!(
        simulation.object_slot_claimant(&DefinitionId::new("object.cottage_toilet"), &slot),
        None
    );
    assert_eq!(
        simulation.capability_claimant(SimId(1), Capability::Hands),
        None
    );
    assert!(simulation.event_ledger().iter().any(|event| {
        event.kind
            == WorldEventKind::PlayerCommandRejected {
                task,
                reason: PlayerCommandRejection::InvalidUseTarget,
            }
    }));
}

#[test]
fn a_player_order_accepts_any_authored_affordance() {
    let mut simulation = load_simulation();
    let sink = add_non_toilet_object(&mut simulation);
    let task = PlayerTaskId(420);

    // Ordering is no longer toilet-shaped: a fixture is orderable because it
    // is authored, which is what makes the bar and the corner seat reachable.
    simulation.submit_player_command(PlayerCommand::QueueUseObject {
        task,
        resident: SimId(1),
        object: sink,
        affordance: DefinitionId::new("affordance.wash_hands"),
        priority: 0,
    });
    simulation.advance_tick();

    assert!(
        simulation
            .event_ledger()
            .iter()
            .any(|event| { event.kind == WorldEventKind::PlayerCommandAccepted { task } })
    );
}

#[test]
fn a_player_order_still_rejects_an_affordance_the_object_does_not_have() {
    let mut simulation = load_simulation();
    let (toilet, _, _) = toilet_ids();
    let task = PlayerTaskId(421);

    // Generic does not mean unvalidated: the affordance must exist on the
    // object named, or the order is refused on the ordinary receipt path.
    simulation.submit_player_command(PlayerCommand::QueueUseObject {
        task,
        resident: SimId(1),
        object: toilet,
        affordance: DefinitionId::new("affordance.order_drink"),
        priority: 0,
    });
    simulation.advance_tick();

    assert!(simulation.event_ledger().iter().any(|event| {
        event.kind
            == WorldEventKind::PlayerCommandRejected {
                task,
                reason: PlayerCommandRejection::InvalidUseTarget,
            }
    }));
}

#[test]
fn the_household_can_be_ordered_to_use_the_pub_fixtures() {
    let mut simulation = load_simulation();
    let resident = SimId(2);
    let bar = DefinitionId::new("object.kings_head_bar");
    let seat = DefinitionId::new("object.pargeter_seat");

    // The two fixtures that milestone 2 is about are orderable through the
    // ordinary command boundary, rather than only from an engine call.
    for (index, (object, affordance)) in [
        (bar, DefinitionId::new("affordance.order_drink")),
        (seat, DefinitionId::new("affordance.take_seat")),
    ]
    .into_iter()
    .enumerate()
    {
        let task = PlayerTaskId(500 + index as u64);
        simulation.submit_player_command(PlayerCommand::QueueUseObject {
            task,
            resident,
            object,
            affordance,
            priority: 0,
        });
        simulation.advance_tick();
        assert!(
            simulation
                .event_ledger()
                .iter()
                .any(|event| { event.kind == WorldEventKind::PlayerCommandAccepted { task } }),
            "pub fixture order {task:?} was not accepted"
        );
    }
}

#[test]
fn cancelling_an_active_player_task_releases_claims_without_completion() {
    let mut simulation = load_simulation();
    let (toilet, affordance, slot) = toilet_ids();
    let task = PlayerTaskId(43);

    simulation.submit_player_command(PlayerCommand::QueueUseObject {
        task,
        resident: SimId(1),
        object: toilet.clone(),
        affordance: affordance.clone(),
        priority: 0,
    });
    advance_until_slot_claimed(&mut simulation, &toilet, &slot, SimId(1));
    assert_eq!(
        simulation.capability_claimant(SimId(1), Capability::Hands),
        Some(toilet.clone())
    );

    simulation.submit_player_command(PlayerCommand::CancelPlayerTask { task });
    simulation.advance_tick();

    assert_eq!(simulation.object_slot_claimant(&toilet, &slot), None);
    assert_eq!(
        simulation.capability_claimant(SimId(1), Capability::Hands),
        None
    );
    assert!(simulation.event_ledger().iter().any(|event| {
        event.kind
            == WorldEventKind::TaskCancelled {
                task,
                resident: SimId(1),
                object: toilet.clone(),
                affordance: affordance.clone(),
            }
    }));
    assert!(!simulation.event_ledger().iter().any(|event| {
        event.kind
            == WorldEventKind::ObjectUseCompleted {
                resident: SimId(1),
                object: toilet.clone(),
                affordance: affordance.clone(),
            }
    }));

    simulation.advance_tick();
    assert!(simulation.ingested_events().iter().any(|event| {
        event.kind
            == WorldEventKind::TaskCancelled {
                task,
                resident: SimId(1),
                object: toilet.clone(),
                affordance: affordance.clone(),
            }
    }));
}

#[test]
fn queued_player_task_can_be_cancelled_before_execution() {
    let mut simulation = load_simulation();
    let (toilet, affordance, slot) = toilet_ids();
    let task = PlayerTaskId(44);

    simulation.submit_player_command(PlayerCommand::QueueUseObject {
        task,
        resident: SimId(1),
        object: toilet.clone(),
        affordance: affordance.clone(),
        priority: 0,
    });
    simulation.submit_player_command(PlayerCommand::CancelPlayerTask { task });
    simulation.advance_tick();

    assert_eq!(simulation.object_slot_claimant(&toilet, &slot), None);
    assert!(simulation.event_ledger().iter().any(|event| {
        event.kind
            == WorldEventKind::TaskCancelled {
                task,
                resident: SimId(1),
                object: toilet.clone(),
                affordance: affordance.clone(),
            }
    }));
}

#[test]
fn autonomous_toilet_need_uses_human_plan_and_recovers_only_on_completion() {
    let mut simulation = load_simulation();
    let (toilet, affordance, slot) = toilet_ids();

    assert!(simulation.set_need(SimId(1), NeedKind::Toilet, 50));
    assert_eq!(simulation.need(SimId(1), NeedKind::Toilet), Some(50));
    simulation.advance_tick();

    assert!(simulation.intention(SimId(1)).is_some());
    assert_eq!(simulation.need(SimId(1), NeedKind::Toilet), Some(51));
    assert_eq!(
        simulation.resident_position(SimId(1)),
        Some(TilePosition {
            place: 0,
            x: 2,
            y: 1
        })
    );
    simulation.advance_tick();
    assert_eq!(
        simulation.resident_position(SimId(1)),
        Some(TilePosition {
            place: 0,
            x: 3,
            y: 1
        })
    );
    simulation.advance_tick();
    assert_eq!(
        simulation.object_slot_claimant(&toilet, &slot),
        Some(SimId(1))
    );
    assert!(simulation.event_ledger().iter().any(|event| {
        event.kind
            == WorldEventKind::ObjectUseStarted {
                resident: SimId(1),
                object: toilet.clone(),
                affordance: affordance.clone(),
            }
    }));

    simulation.advance_tick();
    assert_eq!(simulation.need(SimId(1), NeedKind::Toilet), Some(0));
    assert!(simulation.event_ledger().iter().any(|event| {
        event.kind
            == WorldEventKind::NeedRecovered {
                resident: SimId(1),
                need: NeedKind::Toilet,
                value: 0,
            }
    }));
}

#[test]
fn cottage_snapshot_exposes_authoritative_status_for_a_resident_card() {
    let mut simulation = load_simulation();
    assert!(simulation.set_need(SimId(1), NeedKind::Toilet, 50));
    simulation.advance_tick();

    let resident = private_snapshot(&simulation, SimId(1));
    assert_eq!(
        resident
            .needs
            .iter()
            .find(|(kind, _)| *kind == NeedKind::Toilet)
            .map(|(_, value)| *value),
        Some(51)
    );
    assert_eq!(resident.autonomous_intention.as_deref(), Some("Use toilet"));
    assert!(resident.player_tasks.is_empty());

    let mut simulation = load_simulation();
    let task = PlayerTaskId(47);
    simulation.submit_player_command(PlayerCommand::QueueUseObject {
        task,
        resident: SimId(1),
        object: DefinitionId::new("object.cottage_toilet"),
        affordance: DefinitionId::new("affordance.use_toilet"),
        priority: 100,
    });
    simulation.advance_tick();

    let resident = private_snapshot(&simulation, SimId(1));
    assert_eq!(
        resident.player_tasks,
        vec![ClientPlayerTaskSnapshot {
            id: task,
            state: ClientPlayerTaskState::Active,
        }]
    );
}

#[test]
fn non_toilet_object_completion_does_not_recover_toilet_need() {
    let mut simulation = load_simulation();
    let sink = add_non_toilet_object(&mut simulation);
    let wash_hands = DefinitionId::new("affordance.wash_hands");
    assert!(simulation.set_need(SimId(1), NeedKind::Toilet, 30));

    assert!(simulation.begin_use_object(SimId(1), &sink, &wash_hands, 0));
    simulation.advance_tick();
    simulation.advance_tick();

    assert_eq!(simulation.need(SimId(1), NeedKind::Toilet), Some(32));
    assert!(!simulation.event_ledger().iter().any(|event| {
        matches!(
            event.kind,
            WorldEventKind::NeedRecovered {
                resident: SimId(1),
                need: NeedKind::Toilet,
                ..
            }
        )
    }));
}

#[test]
fn player_toilet_order_suppresses_a_competing_autonomous_request() {
    let mut simulation = load_simulation();
    let (toilet, affordance, slot) = toilet_ids();
    let task = PlayerTaskId(55);

    simulation.submit_player_command(PlayerCommand::QueueUseObject {
        task,
        resident: SimId(1),
        object: toilet.clone(),
        affordance: affordance.clone(),
        priority: 0,
    });
    advance_until_slot_claimed(&mut simulation, &toilet, &slot, SimId(1));

    assert!(
        simulation
            .event_ledger()
            .iter()
            .any(|event| { event.kind == WorldEventKind::PlayerCommandAccepted { task } })
    );
    assert_eq!(
        simulation
            .event_ledger()
            .iter()
            .filter(|event| matches!(
                event.kind,
                WorldEventKind::ObjectUseStarted {
                    resident: SimId(1),
                    ..
                }
            ))
            .count(),
        1
    );
}

#[test]
fn deferred_player_ground_move_uses_the_live_navigation_path() {
    let mut simulation = load_simulation();
    let task = PlayerTaskId(56);
    let destination = TilePosition {
        place: 0,
        x: 4,
        y: 1,
    };
    simulation.submit_player_command(PlayerCommand::QueueGoTo {
        task,
        resident: SimId(1),
        destination,
        priority: 100,
    });

    for _ in 0..3 {
        simulation.advance_tick();
    }

    assert_eq!(simulation.resident_position(SimId(1)), Some(destination));
    assert!(
        simulation
            .event_ledger()
            .iter()
            .any(|event| { event.kind == WorldEventKind::PlayerCommandAccepted { task } })
    );
    assert!(simulation.event_ledger().iter().any(|event| {
        event.kind
            == WorldEventKind::GoToArrived {
                resident: SimId(1),
                destination,
            }
    }));
}

#[test]
fn toilet_intention_uses_its_own_hysteresis_before_completion_recovers_it() {
    let mut simulation = load_simulation();
    assert!(simulation.set_need(SimId(1), NeedKind::Toilet, 50));

    simulation.advance_tick();
    assert!(simulation.intention(SimId(1)).is_some());
    assert!(simulation.set_need(SimId(1), NeedKind::Toilet, 21));

    for _ in 0..3 {
        simulation.advance_tick();
    }
    // It remains selected below the activation threshold because its
    // lower retention threshold belongs to the current intention.
    assert!(simulation.intention(SimId(1)).is_some());
    assert_eq!(simulation.need(SimId(1), NeedKind::Toilet), Some(0));

    simulation.advance_tick();
    assert!(simulation.intention(SimId(1)).is_none());
}

fn assert_no_resident_overlap(simulation: &Simulation) {
    let positions = simulation
        .residents()
        .into_iter()
        .map(|(resident, _)| {
            (
                resident,
                simulation
                    .resident_position(resident)
                    .expect("every fixture resident has a position"),
            )
        })
        .collect::<Vec<_>>();
    assert_ne!(positions[0].1, positions[1].1, "residents never overlap");
}

fn advance_until_arrivals(
    simulation: &mut Simulation,
    first: (SimId, TilePosition),
    second: (SimId, TilePosition),
) {
    let mut first_arrival_was_deferred = false;
    let mut second_arrival_was_deferred = false;

    for _ in 0..64 {
        // The script drives both residents explicitly; appetite is held down
        // so the subject stays claim arbitration rather than whether somebody
        // fancied a sit down halfway across the room.
        hold_needs_at_bay(simulation, first.0);
        hold_needs_at_bay(simulation, second.0);
        simulation.advance_tick();
        assert_no_resident_overlap(simulation);
        for event in simulation.ingested_events() {
            match &event.kind {
                WorldEventKind::GoToArrived {
                    resident,
                    destination,
                } if (*resident, *destination) == first => {
                    assert!(event.tick < simulation.tick());
                    first_arrival_was_deferred = true;
                }
                WorldEventKind::GoToArrived {
                    resident,
                    destination,
                } if (*resident, *destination) == second => {
                    assert!(event.tick < simulation.tick());
                    second_arrival_was_deferred = true;
                }
                _ => {}
            }
        }
        if first_arrival_was_deferred && second_arrival_was_deferred {
            break;
        }
    }

    assert!(
        first_arrival_was_deferred,
        "first resident arrives by a deferred event"
    );
    assert!(
        second_arrival_was_deferred,
        "second resident arrives by a deferred event"
    );
    assert_eq!(simulation.resident_position(first.0), Some(first.1));
    assert_eq!(simulation.resident_position(second.0), Some(second.1));
}

fn run_cottage_contention_script() -> Vec<WorldEvent> {
    let mut simulation = load_simulation();
    let first = SimId(1);
    let second = SimId(2);
    let upstairs_first = TilePosition {
        place: 1,
        x: 5,
        y: 6,
    };
    let upstairs_second = TilePosition {
        place: 1,
        x: 6,
        y: 5,
    };
    // The first resident returns to the toilet tile itself, because a player
    // use order now walks its resident to the fixture before claiming it.
    let downstairs_first = TilePosition {
        place: 0,
        x: 3,
        y: 1,
    };
    let downstairs_second = TilePosition {
        place: 0,
        x: 2,
        y: 2,
    };

    assert!(simulation.begin_go_to(first, upstairs_first));
    assert!(simulation.begin_go_to(second, upstairs_second));
    advance_until_arrivals(
        &mut simulation,
        (first, upstairs_first),
        (second, upstairs_second),
    );

    assert!(simulation.begin_go_to(first, downstairs_first));
    assert!(simulation.begin_go_to(second, downstairs_second));
    advance_until_arrivals(
        &mut simulation,
        (first, downstairs_first),
        (second, downstairs_second),
    );

    // A player use order is spatially coupled: it walks its resident to the
    // fixture first, which is why the first resident is already standing on
    // the toilet tile here. The direct engine request the second resident
    // makes is not, so this still isolates the claim protocol.
    let (toilet, affordance, slot) = toilet_ids();
    let player_task = PlayerTaskId(600);
    assert!(simulation.begin_use_object(second, &toilet, &affordance, 0));
    simulation.submit_player_command(PlayerCommand::QueueUseObject {
        task: player_task,
        resident: first,
        object: toilet.clone(),
        affordance: affordance.clone(),
        priority: 1,
    });
    simulation.advance_tick();
    assert_no_resident_overlap(&simulation);
    assert_eq!(simulation.object_slot_claimant(&toilet, &slot), Some(first));
    assert_eq!(
        simulation.capability_claimant(first, Capability::Hands),
        Some(toilet.clone())
    );
    assert!(simulation.event_ledger().iter().any(|event| {
        event.kind
            == WorldEventKind::ObjectUseWaited {
                resident: second,
                object: toilet.clone(),
                affordance: affordance.clone(),
                blocked_by: first,
            }
    }));

    simulation.submit_player_command(PlayerCommand::CancelPlayerTask { task: player_task });
    simulation.advance_tick();
    assert_no_resident_overlap(&simulation);
    assert_eq!(
        simulation.capability_claimant(first, Capability::Hands),
        None
    );
    assert_ne!(simulation.object_slot_claimant(&toilet, &slot), Some(first));
    assert!(simulation.event_ledger().iter().any(|event| {
        event.kind
            == WorldEventKind::TaskCancelled {
                task: player_task,
                resident: first,
                object: toilet.clone(),
                affordance: affordance.clone(),
            }
    }));
    assert_eq!(
        simulation.object_slot_claimant(&toilet, &slot),
        Some(second)
    );

    simulation.advance_tick();
    assert_no_resident_overlap(&simulation);
    assert_eq!(simulation.object_slot_claimant(&toilet, &slot), None);
    assert_eq!(
        simulation.capability_claimant(second, Capability::Hands),
        None
    );
    assert!(simulation.event_ledger().iter().any(|event| {
        event.kind
            == WorldEventKind::ObjectUseCompleted {
                resident: second,
                object: toilet.clone(),
                affordance: affordance.clone(),
            }
    }));

    simulation.event_ledger().to_vec()
}

#[test]
fn cottage_contention_fixture_is_deterministic_and_semantically_complete() {
    let first = run_cottage_contention_script();
    let second = run_cottage_contention_script();
    assert_eq!(first, second, "the full scripted fixture is repeatable");
}

fn resident_player_tasks(
    simulation: &Simulation,
    resident: SimId,
) -> Vec<ClientPlayerTaskSnapshot> {
    simulation
        .cottage_snapshot()
        .residents
        .into_iter()
        .find(|candidate| candidate.id == resident)
        .expect("resident is present in the snapshot")
        .private
        .expect("household residents project their private state")
        .player_tasks
}

#[test]
fn two_queued_player_orders_execute_in_fifo_order() {
    let mut simulation = load_simulation();
    let resident = SimId(1);
    let first = PlayerTaskId(101);
    let second = PlayerTaskId(102);
    let far = TilePosition {
        place: 0,
        x: 4,
        y: 1,
    };
    let home = TilePosition {
        place: 0,
        x: 1,
        y: 1,
    };
    simulation.submit_player_command(PlayerCommand::QueueGoTo {
        task: first,
        resident,
        destination: far,
        priority: 0,
    });
    simulation.submit_player_command(PlayerCommand::QueueGoTo {
        task: second,
        resident,
        destination: home,
        priority: 0,
    });

    // Only the head executes; the rest of the list stays queued.
    simulation.advance_tick();
    assert_eq!(
        resident_player_tasks(&simulation, resident),
        vec![
            ClientPlayerTaskSnapshot {
                id: first,
                state: ClientPlayerTaskState::Active,
            },
            ClientPlayerTaskSnapshot {
                id: second,
                state: ClientPlayerTaskState::Queued,
            },
        ]
    );

    for _ in 0..16 {
        simulation.advance_tick();
    }
    assert_eq!(simulation.resident_position(resident), Some(home));
    assert!(resident_player_tasks(&simulation, resident).is_empty());

    // The head arrival is published strictly before the second order's.
    let arrivals = simulation
        .event_ledger()
        .iter()
        .filter_map(|event| match &event.kind {
            WorldEventKind::GoToArrived {
                resident: arrived,
                destination,
            } if *arrived == resident => Some(*destination),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(arrivals, vec![far, home]);
}

#[test]
fn a_non_head_queued_task_cancels_without_disturbing_the_head() {
    let mut simulation = load_simulation();
    let resident = SimId(1);
    let first = PlayerTaskId(111);
    let second = PlayerTaskId(112);
    let far = TilePosition {
        place: 0,
        x: 4,
        y: 1,
    };
    let home = TilePosition {
        place: 0,
        x: 1,
        y: 1,
    };
    simulation.submit_player_command(PlayerCommand::QueueGoTo {
        task: first,
        resident,
        destination: far,
        priority: 0,
    });
    simulation.submit_player_command(PlayerCommand::QueueGoTo {
        task: second,
        resident,
        destination: home,
        priority: 0,
    });
    simulation.advance_tick();

    simulation.submit_player_command(PlayerCommand::CancelPlayerTask { task: second });
    simulation.advance_tick();

    // The second order is gone; the head continues to its destination.
    assert_eq!(
        resident_player_tasks(&simulation, resident),
        vec![ClientPlayerTaskSnapshot {
            id: first,
            state: ClientPlayerTaskState::Active,
        }]
    );
    assert!(simulation.event_ledger().iter().any(|event| {
        event.kind
            == WorldEventKind::GoToCancelled {
                task: second,
                resident,
                destination: home,
            }
    }));

    for _ in 0..12 {
        simulation.advance_tick();
    }
    assert_eq!(simulation.resident_position(resident), Some(far));
    assert!(resident_player_tasks(&simulation, resident).is_empty());
    // The cancelled order never ran.
    assert!(!simulation.event_ledger().iter().any(|event| {
        matches!(
            event.kind,
            WorldEventKind::GoToArrived {
                resident: r,
                destination,
            } if r == resident && destination == home
        )
    }));
}

#[test]
fn cancelling_the_active_head_dispatches_the_next_queued_task() {
    let mut simulation = load_simulation();
    let (toilet, affordance, slot) = toilet_ids();
    let resident = SimId(1);
    let use_task = PlayerTaskId(121);
    let move_task = PlayerTaskId(122);
    // Far enough from the toilet that the move is still in flight a tick after
    // it takes over, rather than finishing the moment it is dispatched.
    let far = TilePosition {
        place: 0,
        x: 11,
        y: 1,
    };
    simulation.submit_player_command(PlayerCommand::QueueUseObject {
        task: use_task,
        resident,
        object: toilet.clone(),
        affordance: affordance.clone(),
        priority: 0,
    });
    simulation.submit_player_command(PlayerCommand::QueueGoTo {
        task: move_task,
        resident,
        destination: far,
        priority: 0,
    });
    advance_until_slot_claimed(&mut simulation, &toilet, &slot, resident);

    simulation.submit_player_command(PlayerCommand::CancelPlayerTask { task: use_task });
    simulation.advance_tick();

    // The active use released and the queued move took over.
    assert_eq!(simulation.object_slot_claimant(&toilet, &slot), None);
    assert!(simulation.event_ledger().iter().any(|event| {
        matches!(
            &event.kind,
            WorldEventKind::TaskCancelled { task, .. } if *task == use_task
        )
    }));
    assert_eq!(
        resident_player_tasks(&simulation, resident),
        vec![ClientPlayerTaskSnapshot {
            id: move_task,
            state: ClientPlayerTaskState::Active,
        }]
    );
}

#[test]
fn urgent_need_preempts_a_player_move_then_resumes_it() {
    let mut simulation = load_simulation();
    let (toilet, _, _) = toilet_ids();
    let resident = SimId(1);
    let move_task = PlayerTaskId(131);
    let far = TilePosition {
        place: 0,
        x: 4,
        y: 1,
    };
    simulation.submit_player_command(PlayerCommand::QueueGoTo {
        task: move_task,
        resident,
        destination: far,
        priority: 0,
    });
    simulation.advance_tick();
    assert_eq!(
        simulation.resident_position(resident),
        Some(TilePosition {
            place: 0,
            x: 2,
            y: 1,
        })
    );

    // Push the toilet need over its urgent threshold (authored 80).
    assert!(simulation.set_need(resident, NeedKind::Toilet, 85));
    simulation.advance_tick();

    // The player move is paused, not cancelled, and the urgent walk to the
    // toilet has taken over.
    assert_eq!(
        resident_player_tasks(&simulation, resident),
        vec![ClientPlayerTaskSnapshot {
            id: move_task,
            state: ClientPlayerTaskState::Paused,
        }]
    );
    assert_eq!(
        simulation.resident_position(resident),
        Some(TilePosition {
            place: 0,
            x: 3,
            y: 1,
        })
    );

    for _ in 0..12 {
        simulation.advance_tick();
    }

    // The urgent need was served and the paused move resumed to completion.
    assert_eq!(simulation.resident_position(resident), Some(far));
    assert!(resident_player_tasks(&simulation, resident).is_empty());
    assert!(simulation.event_ledger().iter().any(|event| {
        matches!(
            &event.kind,
            WorldEventKind::ObjectUseStarted { resident: r, object, .. }
                if *r == resident && *object == toilet
        )
    }));
    assert!(simulation.event_ledger().iter().any(|event| {
        event.kind
            == WorldEventKind::GoToArrived {
                resident,
                destination: far,
            }
    }));
    // A paused order is never reported as cancelled.
    assert!(!simulation.event_ledger().iter().any(|event| {
        matches!(
            &event.kind,
            WorldEventKind::GoToCancelled { task, .. } if *task == move_task
        )
    }));
}

fn run_queue_and_preemption_script() -> Vec<WorldEvent> {
    let mut simulation = load_simulation();
    let (toilet, affordance, _) = toilet_ids();
    let resident = SimId(1);
    let far = TilePosition {
        place: 0,
        x: 4,
        y: 1,
    };
    let home = TilePosition {
        place: 0,
        x: 1,
        y: 1,
    };
    simulation.submit_player_command(PlayerCommand::QueueGoTo {
        task: PlayerTaskId(201),
        resident,
        destination: far,
        priority: 0,
    });
    simulation.submit_player_command(PlayerCommand::QueueUseObject {
        task: PlayerTaskId(202),
        resident,
        object: toilet,
        affordance,
        priority: 0,
    });
    simulation.submit_player_command(PlayerCommand::QueueGoTo {
        task: PlayerTaskId(203),
        resident,
        destination: home,
        priority: 0,
    });
    simulation.advance_tick();

    assert!(simulation.set_need(resident, NeedKind::Toilet, 90));
    simulation.submit_player_command(PlayerCommand::CancelPlayerTask {
        task: PlayerTaskId(203),
    });
    for _ in 0..24 {
        simulation.advance_tick();
    }
    simulation.event_ledger().to_vec()
}

#[test]
fn queue_and_preemption_script_is_deterministic() {
    let first = run_queue_and_preemption_script();
    let second = run_queue_and_preemption_script();
    assert_eq!(first, second, "queue and preemption remain repeatable");
}

/// Talks the licence through to being granted, which is what sets the
/// coordinator off.
fn get_the_licence_granted(simulation: &mut Simulation) {
    let landlord = simulation
        .resident_by_definition(&DefinitionId::new("person.landlord"))
        .expect("the landlord is spawned");
    for villager in [SimId(1), SimId(2)] {
        simulation.set_relationship(villager, landlord, RelationshipDimension::Respect, 20);
    }
    have_a_word_with(simulation, SimId(2), "person.landlord", 4_400);
    have_a_word_with(simulation, SimId(1), "person.landlord", 4_401);
    assert_eq!(
        simulation.initiative_stage(&pub_hours()),
        Some(DefinitionId::new("stage.granted")),
        "the test needs the licence granted before the coordinator can start"
    );
}

#[test]
fn something_that_needs_several_people_hands_out_a_role_each() {
    let mut simulation = load_simulation();
    get_the_licence_granted(&mut simulation);

    // Roles go out in authored order, one each, to the household — not to the
    // landlord, who is nobody's to give a job to.
    assert_eq!(
        simulation.role_of(SimId(1)),
        Some(&DefinitionId::new("role.stand_a_round"))
    );
    assert_eq!(
        simulation.role_of(SimId(2)),
        Some(&DefinitionId::new("role.take_the_corner"))
    );
    let landlord = simulation
        .resident_by_definition(&DefinitionId::new("person.landlord"))
        .expect("the landlord is spawned");
    assert_eq!(simulation.role_of(landlord), None);
    assert!(simulation.event_ledger().iter().any(|event| matches!(
        &event.kind,
        WorldEventKind::RoleAccepted { role, .. } if *role == DefinitionId::new("role.stand_a_round")
    )));
}

#[test]
fn a_coordinator_arranges_the_thing_once_rather_than_every_tick() {
    let mut simulation = load_simulation();
    get_the_licence_granted(&mut simulation);
    for _ in 0..40 {
        simulation.advance_tick();
    }

    let handed_out = simulation
        .event_ledger()
        .iter()
        .filter(|event| matches!(&event.kind, WorldEventKind::RoleAccepted { .. }))
        .count();
    assert_eq!(handed_out, 2, "two roles, handed out once");
}

#[test]
fn a_role_is_something_you_do_rather_than_a_state_you_are_put_into() {
    let mut simulation = load_simulation();
    get_the_licence_granted(&mut simulation);
    // Left to themselves, the pair get on with what they were asked to do.
    for _ in 0..400 {
        hold_needs_at_bay(&mut simulation, SimId(1));
        hold_needs_at_bay(&mut simulation, SimId(2));
        simulation.advance_tick();
    }

    assert!(
        simulation.event_ledger().iter().any(|event| matches!(
            &event.kind,
            WorldEventKind::RoleDischarged { resident, .. } if *resident == SimId(2)
        )),
        "the corner seat was taken and the role given back"
    );
    // Discharged means discharged: the conduct that said how goes with it, so
    // nobody is left permanently minded to sit in Pargeter's corner.
    assert_eq!(simulation.role_of(SimId(2)), None);
}

#[test]
fn somebody_can_simply_not_turn_up() {
    let mut simulation = load_simulation();
    get_the_licence_granted(&mut simulation);

    // A role competes on the same table as everything else, so a need that has
    // become desperate wins and the job goes undone. This is the whole of what
    // keeps a role from owning the person holding it.
    let role_intention = DefinitionId::new("intention.play_your_part");
    let with_role_alone = simulation
        .intention_scores(SimId(2))
        .into_iter()
        .collect::<BTreeMap<_, _>>();
    let role_score = *with_role_alone
        .get(&role_intention)
        .expect("somebody holding a role wants to do it");

    let desperate = simulation
        .intention_scores(SimId(2))
        .into_iter()
        .filter(|(id, _)| *id != role_intention)
        .map(|(_, score)| score)
        .max()
        .unwrap_or(0);
    assert!(
        role_score > desperate,
        "with nothing pressing, the role wins"
    );

    // Now let the bladder run to desperate rather than holding it at bay.
    for _ in 0..600 {
        simulation.advance_tick();
        let scores = simulation
            .intention_scores(SimId(2))
            .into_iter()
            .collect::<BTreeMap<_, _>>();
        let role = scores.get(&role_intention).copied().unwrap_or(0);
        if scores
            .iter()
            .any(|(id, score)| *id != role_intention && *score > role)
        {
            return;
        }
    }
    panic!("no ordinary need ever outgrew the role, so a role cannot be missed");
}

fn larder() -> DefinitionId {
    DefinitionId::new("object.cottage_larder")
}

/// Empties the cottage larder, the way an evening of cooking would.
fn eat_through_the_cupboards(simulation: &mut Simulation) {
    if let Some(held) = simulation.stocks.get_mut(&larder()) {
        for count in held.values_mut() {
            *count = 0;
        }
    }
}

#[test]
fn a_full_larder_reads_as_nothing_wanted_and_a_bare_one_as_everything() {
    let mut simulation = load_simulation();
    assert_eq!(simulation.cupboard_emptiness(&larder()), 0);

    eat_through_the_cupboards(&mut simulation);
    assert_eq!(simulation.cupboard_emptiness(&larder()), 100);
}

#[test]
fn the_counter_fills_the_larder_back_to_its_authored_levels() {
    let mut simulation = load_simulation();
    eat_through_the_cupboards(&mut simulation);
    let shopper = SimId(1);

    simulation.submit_player_command(PlayerCommand::QueueUseObject {
        task: PlayerTaskId(5_000),
        resident: shopper,
        object: DefinitionId::new("object.shop_counter"),
        affordance: DefinitionId::new("affordance.get_the_shopping"),
        priority: 0,
    });
    for _ in 0..400 {
        hold_needs_at_bay(&mut simulation, shopper);
        simulation.advance_tick();
        if simulation.cupboard_emptiness(&larder()) == 0 {
            break;
        }
    }

    assert_eq!(
        simulation.stock_of(&larder(), &DefinitionId::new("item.bread")),
        4
    );
    assert_eq!(
        simulation.stock_of(&larder(), &DefinitionId::new("item.teabag")),
        8
    );
    assert!(simulation.event_ledger().iter().any(|event| matches!(
        &event.kind,
        WorldEventKind::CupboardRestocked { cupboard, .. } if *cupboard == larder()
    )));
}

#[test]
fn coming_home_with_the_shopping_does_not_throw_out_what_was_there() {
    let mut simulation = load_simulation();
    // More bread than the shopping list asks for, because somebody baked.
    simulation
        .stocks
        .get_mut(&larder())
        .expect("the larder is stocked")
        .insert(DefinitionId::new("item.bread"), 9);
    let shopper = SimId(1);

    simulation.submit_player_command(PlayerCommand::QueueUseObject {
        task: PlayerTaskId(5_001),
        resident: shopper,
        object: DefinitionId::new("object.shop_counter"),
        affordance: DefinitionId::new("affordance.get_the_shopping"),
        priority: 0,
    });
    for _ in 0..400 {
        hold_needs_at_bay(&mut simulation, shopper);
        simulation.advance_tick();
        if !simulation.resident_has_open_task(shopper) {
            break;
        }
    }

    assert_eq!(
        simulation.stock_of(&larder(), &DefinitionId::new("item.bread")),
        9,
        "restocking brings a cupboard up, never down"
    );
}

#[test]
fn an_empty_larder_is_an_appetite_like_any_other() {
    let mut simulation = load_simulation();
    let shopping = DefinitionId::new("intention.get_the_shopping");

    // A full larder is nothing anybody wants doing.
    let scored = simulation
        .intention_scores(SimId(1))
        .into_iter()
        .collect::<BTreeMap<_, _>>();
    assert_eq!(scored.get(&shopping).copied().unwrap_or(0), 0);

    eat_through_the_cupboards(&mut simulation);
    let scored = simulation
        .intention_scores(SimId(1))
        .into_iter()
        .collect::<BTreeMap<_, _>>();
    assert!(
        scored.get(&shopping).copied().unwrap_or(0) > 0,
        "a bare larder is worth the walk"
    );
}

#[test]
fn somebody_gets_the_shopping_in_without_being_told() {
    let mut simulation = load_simulation();
    eat_through_the_cupboards(&mut simulation);

    for _ in 0..600 {
        simulation.advance_tick();
        if simulation.cupboard_emptiness(&larder()) == 0 {
            return;
        }
    }
    panic!("the larder stayed empty, so nobody ever thought to go to the shop");
}
