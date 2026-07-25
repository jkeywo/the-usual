use std::collections::BTreeMap;

use bevy::prelude::*;
use village_sim::{
    ClientIntention, ClientPerception, ClientPlayerTaskState, CottageSnapshot, PlayerTaskId, SimId,
    TimeOfDay, WorldEvent, WorldEventKind,
};

use crate::*;

/// Cursor for the append-only immutable event ledger. This keeps display
/// messages one-time while preserving the ledger for simulation assertions.
#[derive(Default, Resource)]
pub(crate) struct SemanticEventFeed {
    pub(crate) consumed_events: usize,
    pub(crate) entries: Vec<String>,
}

/// This state deliberately does not share the simulation seed. UI pitch is
/// presentation-only variation, never an input to the deterministic world.
#[derive(Resource)]
pub(crate) struct UiAudioVariation(pub(crate) u64);

pub(crate) fn format_clock(time: TimeOfDay) -> String {
    format!("{:02}:{:02}", time.hour, time.minute)
}

pub(crate) fn update_semantic_event_feed(
    mut feed: ResMut<SemanticEventFeed>,
    mut order: ResMut<OrderState>,
    driver: Res<SimulationDriver>,
) {
    consume_semantic_events(
        &mut feed,
        driver.simulation.event_ledger(),
        &driver.current,
        &mut order.cancellation_outcomes,
    );
}

pub(crate) fn consume_semantic_events(
    feed: &mut SemanticEventFeed,
    events: &[WorldEvent],
    snapshot: &CottageSnapshot,
    cancellation_outcomes: &mut BTreeMap<PlayerTaskId, CancellationOutcome>,
) {
    for event in events.iter().skip(feed.consumed_events) {
        if let Some(entry) = semantic_event_label(&event.kind, snapshot, cancellation_outcomes) {
            feed.entries.push(entry);
        }
    }
    feed.consumed_events = events.len();
    const VISIBLE_EVENTS: usize = 4;
    if feed.entries.len() > VISIBLE_EVENTS {
        feed.entries.drain(..feed.entries.len() - VISIBLE_EVENTS);
    }
}

pub(crate) fn semantic_event_label(
    kind: &WorldEventKind,
    snapshot: &CottageSnapshot,
    cancellation_outcomes: &mut BTreeMap<PlayerTaskId, CancellationOutcome>,
) -> Option<String> {
    let resident_name = |id: SimId| {
        snapshot
            .residents
            .iter()
            .find(|resident| resident.id == id)
            .map_or("A newcomer", |resident| resident.display_name.as_str())
    };
    match kind {
        WorldEventKind::ObjectUseWaited { resident, .. } => Some(format!(
            "{} is waiting for the toilet.",
            resident_name(*resident)
        )),
        WorldEventKind::ObjectUseStarted { resident, .. } => Some(format!(
            "{} started using the toilet.",
            resident_name(*resident)
        )),
        WorldEventKind::ObjectUseCompleted { resident, .. } => Some(format!(
            "{} finished using the toilet.",
            resident_name(*resident)
        )),
        WorldEventKind::TaskCancelled { task, resident, .. } => {
            let outcome = cancellation_outcomes.remove(task)?;
            let outcome_label = match outcome {
                CancellationOutcome::Queued => "removed from queue",
                CancellationOutcome::Active => "toilet released",
                CancellationOutcome::Paused => "removed from queue",
            };
            Some(format!(
                "Order #{} for {} cancelled; {outcome_label}.",
                task.0,
                resident_name(*resident)
            ))
        }
        WorldEventKind::NeighbourInvitation { event_at, .. } => Some(format!(
            "A neighbour invited the household to the {} quiz.",
            format_clock(*event_at)
        )),
        WorldEventKind::QuizArrived { resident } => Some(format!(
            "{} arrived at the King's Head for the quiz.",
            resident_name(*resident)
        )),
        WorldEventKind::PargeterSeatTaken {
            participant,
            witnessed_by,
        } => {
            let reaction = witnessed_by.first().map_or_else(
                || String::from("No one seems to have noticed."),
                |witness| format!("{} tuts.", resident_name(*witness)),
            );
            Some(format!(
                "{} took Mr Pargeter's corner seat. {reaction} The household now know it is his.",
                resident_name(*participant)
            ))
        }
        _ => None,
    }
}

pub(crate) fn update_semantic_event_feed_text(
    feed: Res<SemanticEventFeed>,
    mut text: Query<&mut Text, With<SemanticEventFeedText>>,
) {
    if !feed.is_changed() {
        return;
    }
    let Ok(mut text) = text.single_mut() else {
        return;
    };
    text.0 = feed.entries.join("\n");
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn client_audio_seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos() as u64)
}

// `std::time::SystemTime` panics on `wasm32-unknown-unknown` ("time not
// implemented on this platform"). The UI pitch variation is cosmetic and never
// feeds the simulation, so a fixed seed is acceptable on the web.
#[cfg(target_arch = "wasm32")]
pub(crate) fn client_audio_seed() -> u64 {
    0x9E37_79B9_7F4A_7C15
}

pub(crate) fn next_ui_pitch(variation: &mut UiAudioVariation) -> f32 {
    variation.0 = variation
        .0
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1);
    let unit = ((variation.0 >> 40) as f32) / ((1_u32 << 24) as f32 - 1.0);
    0.94 + unit * 0.12
}

pub(crate) fn play_ui_click(
    commands: &mut Commands,
    asset_server: &AssetServer,
    variation: &mut UiAudioVariation,
) {
    let sound = if variation.0 & 1 == 0 {
        "client/audio/click-a.ogg"
    } else {
        "client/audio/tap-a.ogg"
    };
    commands.spawn((
        AudioPlayer::new(asset_server.load(sound)),
        PlaybackSettings::DESPAWN.with_speed(next_ui_pitch(variation)),
    ));
}

pub(crate) fn update_clock_text(
    driver: Res<SimulationDriver>,
    mut text: Query<&mut Text, With<ClockText>>,
) {
    if !driver.is_changed() {
        return;
    }
    let Ok(mut text) = text.single_mut() else {
        return;
    };
    text.0 = format_clock(driver.current.time_of_day);
}

pub(crate) fn update_status_card(
    selected: Res<SelectedResident>,
    driver: Res<SimulationDriver>,
    mut text: Query<&mut Text, With<StatusCardText>>,
) {
    if !selected.is_changed() && !driver.is_changed() {
        return;
    }
    let Ok(mut text) = text.single_mut() else {
        return;
    };
    let value = selected_status_text(selected.0, &driver.current);
    text.0 = value;
}

pub(crate) fn selected_status_text(selected: Option<SimId>, snapshot: &CottageSnapshot) -> String {
    let base = selected
        .and_then(|id| snapshot.residents.iter().find(|resident| resident.id == id))
        .map_or_else(
            || "Select a newcomer to inspect them.".to_owned(),
            resident_status_text,
        );
    if snapshot.household_knows_pargeter_custom {
        format!(
            "{base}\n\nThe household learned: the corner seat is Mr Pargeter's (he got the news about the pig there)."
        )
    } else {
        base
    }
}

pub(crate) fn resident_status_text(resident: &village_sim::ClientResidentSnapshot) -> String {
    let need = resident
        .toilet_need
        .map_or_else(|| "not applicable".to_owned(), |value| value.to_string());
    let intention = match resident.autonomous_intention {
        Some(ClientIntention::Toilet) => "Use toilet",
        None => "None",
    };
    let tasks = if resident.player_tasks.is_empty() {
        "Current tasks:\n- None".to_owned()
    } else {
        let mut lines = String::from("Current tasks:");
        for task in &resident.player_tasks {
            let state = match task.state {
                ClientPlayerTaskState::Queued => "queued",
                ClientPlayerTaskState::Active => "active",
                ClientPlayerTaskState::Paused => "paused",
            };
            lines.push_str(&format!("\n- #{} {state}", task.id.0));
        }
        lines
    };
    let perception = match resident.recent_perception {
        Some(ClientPerception::TookPargeterSeat) => "\nPerception: sat in the corner seat",
        Some(ClientPerception::WitnessedPargeterSeat) => "\nPerception: tutted at the corner seat",
        None => "",
    };
    let commitment = if resident.attending_quiz {
        "\nTonight: the pub quiz"
    } else {
        ""
    };
    format!(
        "{}\nToilet need: {need}\nIntention: {intention}\n{tasks}{perception}{commitment}",
        resident.display_name
    )
}

/// Makes a per-resident clothing texture once the source atlas has loaded.
/// Pixels outside the clothing row are transparent in the derived texture,
/// which prevents this asset from ever being used to recolour hair or skin.
pub(crate) fn bake_clothing_hues(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut clothing: Query<(Entity, &ClothingHue, &mut Sprite)>,
) {
    for (entity, hue, mut sprite) in &mut clothing {
        let Some(mut recoloured) = images.get(&sprite.image).cloned() else {
            continue;
        };
        let size = recoloured.texture_descriptor.size;
        let row_height = size.height / 12;
        let clothing_row = (CLOTHING_FIRST_INDEX as u32 / CHARACTER_COLUMNS) * row_height;
        let clothing_end = clothing_row + row_height;
        let Some(data) = recoloured.data.as_mut() else {
            continue;
        };

        // `global.png` is an RGBA8 atlas. Keep only its clothing frame row
        // and rotate the hue of opaque pixels, retaining alpha and HSV value.
        for y in 0..size.height {
            for x in 0..size.width {
                let offset = ((y * size.width + x) * 4) as usize;
                if y < clothing_row || y >= clothing_end {
                    data[offset..offset + 4].fill(0);
                } else if data[offset + 3] != 0 {
                    let rotated = rotate_hue(
                        [data[offset], data[offset + 1], data[offset + 2]],
                        hue.degrees,
                    );
                    data[offset..offset + 3].copy_from_slice(&rotated);
                }
            }
        }
        sprite.image = images.add(recoloured);
        commands.entity(entity).remove::<ClothingHue>();
    }
}

/// Rotates hue in HSV while preserving saturation and value (the shading).
pub(crate) fn rotate_hue([red, green, blue]: [u8; 3], degrees: f32) -> [u8; 3] {
    let red = f32::from(red) / 255.0;
    let green = f32::from(green) / 255.0;
    let blue = f32::from(blue) / 255.0;
    let maximum = red.max(green).max(blue);
    let minimum = red.min(green).min(blue);
    let chroma = maximum - minimum;
    if chroma == 0.0 {
        return [
            (red * 255.0).round() as u8,
            (green * 255.0).round() as u8,
            (blue * 255.0).round() as u8,
        ];
    }
    let hue = if maximum == red {
        ((green - blue) / chroma).rem_euclid(6.0)
    } else if maximum == green {
        (blue - red) / chroma + 2.0
    } else {
        (red - green) / chroma + 4.0
    };
    let hue = (hue * 60.0 + degrees).rem_euclid(360.0) / 60.0;
    let x = chroma * (1.0 - (hue.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = if hue < 1.0 {
        (chroma, x, 0.0)
    } else if hue < 2.0 {
        (x, chroma, 0.0)
    } else if hue < 3.0 {
        (0.0, chroma, x)
    } else if hue < 4.0 {
        (0.0, x, chroma)
    } else if hue < 5.0 {
        (x, 0.0, chroma)
    } else {
        (chroma, 0.0, x)
    };
    let value_offset = minimum;
    [
        ((r + value_offset) * 255.0).round() as u8,
        ((g + value_offset) * 255.0).round() as u8,
        ((b + value_offset) * 255.0).round() as u8,
    ]
}
