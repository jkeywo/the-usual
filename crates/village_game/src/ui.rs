use std::collections::BTreeMap;

use bevy::prelude::*;
use village_sim::{
    ClientLabelSnapshot, ClientMemorySnapshot, ClientPerception, ClientPlayerTaskState,
    CottageSnapshot, PlayerTaskId, RelationshipDimension, SimId, TimeOfDay, WorldEvent,
    WorldEventKind,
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
            "The neighbour on the doorstep invites the household to the {} quiz.",
            format_clock(*event_at)
        )),
        WorldEventKind::RoleAccepted { resident, .. } => Some(format!(
            "{} is asked to help with something.",
            resident_name(*resident)
        )),
        WorldEventKind::RoleDischarged { resident, .. } => {
            Some(format!("{} has done their bit.", resident_name(*resident)))
        }
        WorldEventKind::CupboardRestocked { shopper, .. } => Some(format!(
            "{} gets the shopping in. The larder is full again.",
            resident_name(*shopper)
        )),
        WorldEventKind::NoticeRead { resident, .. } => Some(format!(
            "{} reads the noticeboard.",
            resident_name(*resident)
        )),
        WorldEventKind::SpokeOnInitiative {
            resident, stance, ..
        } => Some(format!(
            "{} {} the King's Head's application.",
            resident_name(*resident),
            match stance {
                village_sim::Stance::For => "speaks up for",
                village_sim::Stance::Against => "objects to",
            }
        )),
        WorldEventKind::InitiativeMoved { stage, .. } => Some(match stage.0.as_str() {
            "stage.granted" => "The King's Head has its later hours.".to_owned(),
            "stage.refused" => "The King's Head's application was refused.".to_owned(),
            "stage.lapsed" => "The licensing meeting passed with barely a word said.".to_owned(),
            _ => return None,
        }),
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

/// Projects the open interaction menu onto its fixed UI pool: position, title,
/// and one visible button per available action.
pub(crate) fn update_context_menu_ui(
    menu: Res<ContextMenu>,
    mut root: Query<(&mut Node, &mut Visibility), With<ContextMenuRoot>>,
    mut title: Query<&mut Text, (With<ContextMenuTitle>, Without<ContextMenuSlotText>)>,
    mut slots: Query<(&ContextMenuSlot, &mut Visibility), Without<ContextMenuRoot>>,
    mut labels: Query<(&ContextMenuSlotText, &mut Text), Without<ContextMenuTitle>>,
) {
    if !menu.is_changed() {
        return;
    }
    if let Ok((mut node, mut visibility)) = root.single_mut() {
        node.left = Val::Px(menu.screen.x);
        node.top = Val::Px(menu.screen.y);
        *visibility = if menu.open {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
    if let Ok(mut text) = title.single_mut() {
        text.0 = menu.title.clone();
    }
    for (slot, mut visibility) in &mut slots {
        *visibility = if menu.open && slot.index < menu.actions.len() {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
    for (label, mut text) in &mut labels {
        text.0 = menu
            .actions
            .get(label.index)
            .map(|action| action.label.clone())
            .unwrap_or_default();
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
    let board = if snapshot.notices.is_empty() {
        String::new()
    } else {
        format!(
            "\n\nOn the noticeboard:\n- {}",
            snapshot.notices.join("\n- ")
        )
    };
    let learned = if snapshot.household_knows_pargeter_custom {
        "\n\nThe household learned: the corner seat is Mr Pargeter's (he got the news about the pig there)."
    } else {
        ""
    };
    format!("{base}{learned}{board}")
}

pub(crate) fn resident_status_text(resident: &village_sim::ClientResidentSnapshot) -> String {
    // Someone outside the household has no private block to read. The card
    // says what the player can actually see of them rather than blanks where
    // their insides would be.
    let Some(private) = &resident.private else {
        return format!(
            "{}\nSomeone from the village.\nYou know them by sight, no more.",
            resident.display_name
        );
    };
    // Every need is listed, most pressing first, so the card says what a
    // person actually wants rather than reporting one appetite.
    let mut pressing = private.needs.clone();
    pressing.sort_by_key(|(kind, value)| (std::cmp::Reverse(*value), *kind));
    let need = if pressing.is_empty() {
        "  none".to_owned()
    } else {
        pressing
            .iter()
            .map(|(kind, value)| format!("  {}: {value}", kind.label()))
            .collect::<Vec<_>>()
            .join(
                "
",
            )
    };
    let intention = private.autonomous_intention.as_deref().unwrap_or("None");
    let tasks = if private.player_tasks.is_empty() {
        "Current tasks:\n- None".to_owned()
    } else {
        let mut lines = String::from("Current tasks:");
        for task in &private.player_tasks {
            let state = match task.state {
                ClientPlayerTaskState::Queued => "queued",
                ClientPlayerTaskState::Active => "active",
                ClientPlayerTaskState::Paused => "paused",
            };
            lines.push_str(&format!("\n- #{} {state}", task.id.0));
        }
        lines
    };
    let perception = match private.recent_perception {
        Some(ClientPerception::TookPargeterSeat) => "\nPerception: sat in the corner seat",
        Some(ClientPerception::WitnessedPargeterSeat) => "\nPerception: tutted at the corner seat",
        None => "",
    };
    let commitment = if private.attending_quiz {
        "\nTonight: the pub quiz"
    } else {
        ""
    };
    let carrying = private
        .carrying
        .as_deref()
        .map_or_else(String::new, |item| format!("\nCarrying: {item}"));
    // Shown as something asked of them rather than something they are under,
    // because a role does not suspend the person holding it.
    let role = private
        .role
        .as_deref()
        .map_or_else(String::new, |role| format!("\nAsked to: {role}"));
    format!(
        "{}\nNeeds:\n{need}\nIntention: {intention}{carrying}{role}\n{tasks}{perception}{commitment}{}{}",
        resident.display_name,
        remembered_text(&private.memories),
        opinions_text(&private.labels)
    )
}

/// The opinions a newcomer has settled into. The trend is shown because a
/// hardening view and a softening one look identical as a bare number, and the
/// difference is the whole story.
pub(crate) fn opinions_text(labels: &[ClientLabelSnapshot]) -> String {
    if labels.is_empty() {
        return String::new();
    }
    let mut text = String::from("\nThinks:");
    for label in labels {
        text.push_str(&format!(
            "\n- {} is {} ({}, {}, on {} thing{})",
            label.about,
            label.topic.label(),
            label.confidence,
            label.trend.label(),
            label.evidence,
            if label.evidence == 1 { "" } else { "s" }
        ));
    }
    text
}

/// What a resident still carries from the evening. Salience is shown because
/// the point of it is that these fade — a memory near lapsing should look like
/// one, not like a permanent mark against someone.
pub(crate) fn remembered_text(memories: &[ClientMemorySnapshot]) -> String {
    if memories.is_empty() {
        return String::new();
    }
    let mut text = String::from("\nRemembers:");
    for memory in memories {
        let what = match memory.perception {
            ClientPerception::TookPargeterSeat => "sitting in Mr Pargeter's seat",
            ClientPerception::WitnessedPargeterSeat => "tutting at the corner seat",
        };
        text.push_str(&format!(
            "\n- {what} ({}) — {}",
            memory.salience,
            standing_text(&memory.about, &memory.standing)
        ));
    }
    text
}

/// The standing one person holds about another, as authored dimension names
/// with their signed scores.
pub(crate) fn standing_text(about: &str, standing: &[(RelationshipDimension, i16)]) -> String {
    if standing.is_empty() {
        return format!("nothing held about {about}");
    }
    let entries = standing
        .iter()
        .map(|(dimension, score)| format!("{} {score:+}", dimension.label()))
        .collect::<Vec<_>>()
        .join(", ");
    format!("{about}: {entries}")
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
