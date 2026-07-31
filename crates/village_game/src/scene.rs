use bevy::prelude::*;
use village_sim::{
    CottageSnapshot, DefinitionId, PlaceDefinition, PlayerTaskId, PortalKind, SimId, Simulation,
    TilePosition,
};

use crate::camera::TouchInput;
use crate::*;

pub(crate) const TILE_PIXELS: f32 = 32.0;

pub(crate) const ACTOR_AND_FURNITURE_SCALE: f32 = 2.0;

/// People are drawn from 32px atlas cells at 2x, so a sprite centred on its
/// tile centre sits half a body too low and their feet land a tile south of
/// where they are standing. Lifting the sprite puts the feet on the tile.
/// Furniture is not shifted: a fixture occupies its tile squarely.
pub(crate) const RESIDENT_SPRITE_LIFT: f32 = 16.0;

/// Where a resident's sprite is drawn for a tile — the tile centre, lifted so
/// they stand on it rather than in front of it.
pub(crate) fn resident_sprite_position(position: TilePosition) -> Vec2 {
    tile_to_world(position.x, position.y)
        + place_offset(position.place)
        + Vec2::new(0.0, RESIDENT_SPRITE_LIFT)
}

pub(crate) const CHARACTER_COLUMNS: u32 = 8;

pub(crate) const CLOTHING_FIRST_INDEX: usize = 32;

/// The number of listed player tasks the card exposes an individual cancel
/// control for. A resident's queue is not expected to grow past this in the
/// Cottage fixture; deeper queues simply show their first few cancel buttons.
pub(crate) const CANCEL_SLOTS: usize = 4;

/// A world sprite that belongs to one cottage storey. UI deliberately never
/// receives this component.
#[derive(Component)]
pub(crate) struct PlaceVisual(pub(crate) u8);

#[derive(Component)]
pub(crate) struct ResidentSelector(pub(crate) SimId);

#[derive(Component)]
pub(crate) struct StatusCardText;

/// The in-world day clock shown as a small always-on HUD readout.
#[derive(Component)]
pub(crate) struct ClockText;

#[derive(Component)]
pub(crate) struct OrderFeedbackText;

/// One of a fixed pool of per-task cancel controls. Its `index` addresses the
/// selected resident's player task list, head first.
#[derive(Component)]
pub(crate) struct CancelTaskSlot {
    pub(crate) index: usize,
}

#[derive(Component)]
pub(crate) struct CancelSlotText {
    pub(crate) index: usize,
}

/// The task (and its snapshot state at bind time) each cancel slot currently
/// targets. Rebuilt every frame from the selected resident's projected queue.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CancelBinding {
    pub(crate) task: PlayerTaskId,
    pub(crate) outcome: CancellationOutcome,
}

#[derive(Default, Resource)]
pub(crate) struct CancelBindings(pub(crate) [Option<CancelBinding>; CANCEL_SLOTS]);

#[derive(Component)]
pub(crate) struct SemanticEventFeedText;

/// The number of interactions the right-click menu can show at once. Authored
/// fixtures expose one or two; the pool is fixed so the menu never rebuilds
/// its UI hierarchy mid-frame.
pub(crate) const CONTEXT_MENU_SLOTS: usize = 4;

#[derive(Component)]
pub(crate) struct ContextMenuRoot;

#[derive(Component)]
pub(crate) struct ContextMenuTitle;

#[derive(Component)]
pub(crate) struct ContextMenuSlot {
    pub(crate) index: usize,
}

#[derive(Component)]
pub(crate) struct ContextMenuSlotText {
    pub(crate) index: usize,
}

#[derive(Component)]
pub(crate) enum CameraControlButton {
    Follow,
    Place(u8),
}

#[derive(Component)]
pub(crate) struct FollowButtonText;

/// A client-only ground highlight for the currently inspected newcomer.
#[derive(Component)]
pub(crate) struct SelectedResidentMarker;

#[derive(Clone, Copy, Component)]
pub(crate) struct ResidentVisual {
    pub(crate) id: village_sim::SimId,
}

#[derive(Component)]
pub(crate) struct WalkFrames {
    pub(crate) first_index: usize,
}

/// Marks the transparent clothing layer for a one-time, client-only texture
/// bake.  Keeping this separate from `Sprite::color` is important: tinting
/// multiplies every source colour and loses the authored highlights/shadows.
#[derive(Component)]
pub(crate) struct ClothingHue {
    pub(crate) degrees: f32,
}

pub(crate) fn setup_cottage(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut layouts: ResMut<Assets<TextureAtlasLayout>>,
) {
    let simulation = Simulation::from_content(cottage_content()).expect("Cottage content resolves");
    let snapshot = simulation.cottage_snapshot();
    commands.insert_resource(SimulationDriver {
        simulation,
        previous: snapshot.clone(),
        current: snapshot.clone(),
        tick_timer: Timer::from_seconds(
            village_sim::TICK_DURATION_MS as f32 / 1000.0,
            TimerMode::Repeating,
        ),
    });
    commands.insert_resource(SelectedResident::default());
    commands.insert_resource(CottageCamera::default());
    commands.insert_resource(PanDrag::default());
    commands.insert_resource(TouchInput::default());
    commands.insert_resource(OrderState {
        next_task_id: 1,
        ..default()
    });
    commands.insert_resource(SemanticEventFeed::default());
    commands.insert_resource(CancelBindings::default());
    commands.insert_resource(ContextMenu::default());
    commands.insert_resource(OmniscientMode::default());
    commands.insert_resource(UiAudioVariation(client_audio_seed()));
    // The authored cottage occupies positive tile coordinates. Centre the
    // initial ground-place view on its bounds rather than the empty world
    // origin, which otherwise exposes only Bevy's clear colour.
    let starting_centre = snapshot
        .residents
        .iter()
        .map(|resident| {
            tile_to_world(resident.position.x, resident.position.y)
                + place_offset(resident.position.place)
        })
        .reduce(|total, position| total + position)
        .map_or(Vec2::ZERO, |total| total / snapshot.residents.len() as f32);
    commands.spawn((
        Camera2d,
        Transform::from_xyz(starting_centre.x, starting_centre.y, 0.0),
        CottageCameraEntity,
    ));
    commands.spawn((
        Sprite::from_color(
            Color::srgba(0.95, 0.8, 0.2, 0.45),
            Vec2::splat(TILE_PIXELS + 4.0),
        ),
        Transform::from_xyz(0.0, 0.0, 3.0),
        Visibility::Hidden,
        SelectedResidentMarker,
        PlaceVisual(0),
    ));
    let house = asset_server.load("client/tiles/house_tiles.png");
    let house_layout = layouts.add(TextureAtlasLayout::from_grid(
        UVec2::splat(32),
        10,
        10,
        None,
        None,
    ));
    // Every authored place is drawn, so adding one to content is enough to
    // make it appear. Only the focused place is visible at a time.
    for definition in &snapshot.places {
        spawn_place(
            &mut commands,
            definition,
            place_offset(definition.place),
            house.clone(),
            house_layout.clone(),
        );
    }
    spawn_portal_markers(&mut commands, &snapshot);

    let character = asset_server.load("client/characters/global.png");
    for (index, resident) in snapshot.residents.iter().enumerate() {
        let position = resident_sprite_position(resident.position);
        // These are hue *rotations*, rather than colour tints. The CPU bake
        // below leaves each pixel's value and alpha intact, so the source
        // clothing's folds and highlights remain visible.
        let clothing_hue = if index == 0 { 24.0 } else { 202.0 };
        let layout = layouts.add(TextureAtlasLayout::from_grid(
            UVec2::splat(32),
            8,
            12,
            None,
            None,
        ));
        commands.spawn((
            Sprite::from_atlas_image(
                character.clone(),
                TextureAtlas {
                    layout: layout.clone(),
                    index: 0,
                },
            ),
            Transform::from_xyz(position.x, position.y, 4.0)
                .with_scale(Vec3::splat(ACTOR_AND_FURNITURE_SCALE)),
            Name::new(resident.display_name.clone()),
            ResidentVisual { id: resident.id },
            WalkFrames { first_index: 0 },
            PlaceVisual(resident.position.place),
        ));
        // The clothing is a separate transparent atlas row. It gets a private
        // hue-rotated image at runtime; the body sprite always keeps the
        // authored source image.
        commands.spawn((
            Sprite::from_atlas_image(
                character.clone(),
                TextureAtlas {
                    layout,
                    index: CLOTHING_FIRST_INDEX,
                },
            ),
            Transform::from_xyz(position.x, position.y, 5.0)
                .with_scale(Vec3::splat(ACTOR_AND_FURNITURE_SCALE)),
            ResidentVisual { id: resident.id },
            WalkFrames {
                first_index: CLOTHING_FIRST_INDEX,
            },
            ClothingHue {
                degrees: clothing_hue,
            },
            PlaceVisual(resident.position.place),
        ));
    }

    let furniture = asset_server.load("client/tiles/furniture.png");
    let furniture_layout = layouts.add(TextureAtlasLayout::from_grid(
        UVec2::splat(32),
        12,
        15,
        None,
        None,
    ));
    for object in &snapshot.objects {
        // People are interaction targets too, but they are drawn as people.
        if object.object_type == DefinitionId::new(village_sim::PERSON_OBJECT_TYPE) {
            continue;
        }
        let position = tile_to_world(object.position.x, object.position.y)
            + place_offset(object.position.place);
        commands.spawn((
            Sprite::from_atlas_image(
                furniture.clone(),
                TextureAtlas {
                    layout: furniture_layout.clone(),
                    index: furniture_atlas_index(&object.object_type),
                },
            ),
            Transform::from_xyz(position.x, position.y, 2.0)
                .with_scale(Vec3::splat(ACTOR_AND_FURNITURE_SCALE)),
            Name::new(object.id.0.clone()),
            PlaceVisual(object.position.place),
        ));
    }

    spawn_status_card(&mut commands, &asset_server, &snapshot);
    spawn_context_menu(&mut commands, &asset_server);

    let font = asset_server.load("client/ui/kenney_future_narrow.ttf");
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(16.0),
                top: Val::Px(16.0),
                padding: UiRect::all(Val::Px(8.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.06, 0.09, 0.16, 0.85)),
        ))
        .with_child((
            Text::new(format_clock(snapshot.time_of_day)),
            TextFont {
                font,
                font_size: 24.0,
                ..default()
            },
            TextColor(Color::WHITE),
            ClockText,
        ));
}

/// Maps an authored object type to a placeholder furniture atlas cell. Every
/// authored type names its own cell until finished art arrives, so no fixture
/// masquerades as another — Mr Pargeter's seat in particular must not be drawn
/// as a second lavatory.
pub(crate) fn furniture_atlas_index(object_type: &DefinitionId) -> usize {
    match object_type.0.as_str() {
        "object_type.bar" => 108,
        "object_type.seat" => 96,
        "object_type.sink" => 132,
        "object_type.stove" => 120,
        "object_type.table" => 84,
        "object_type.sofa" => 72,
        "object_type.hearth" => 60,
        "object_type.bed" => 48,
        "object_type.wardrobe" => 36,
        "object_type.larder" => 24,
        "object_type.noticeboard" => 12,
        _ => 144,
    }
}

pub(crate) fn spawn_status_card(
    commands: &mut Commands,
    asset_server: &AssetServer,
    snapshot: &CottageSnapshot,
) {
    let font = asset_server.load("client/ui/kenney_future_narrow.ttf");
    let button = asset_server.load("client/ui/button.png");
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(16.0),
                bottom: Val::Px(16.0),
                width: Val::Px(300.0),
                padding: UiRect::all(Val::Px(14.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(8.0),
                ..default()
            },
            BackgroundColor(Color::srgb(0.06, 0.09, 0.16)),
            BorderColor::all(Color::srgb(0.38, 0.63, 0.86)),
        ))
        .with_children(|card| {
            card.spawn((
                Text::new("Select a newcomer to inspect them."),
                TextFont {
                    font: font.clone(),
                    font_size: 22.0,
                    ..default()
                },
                TextColor(Color::WHITE),
                StatusCardText,
            ));
            // The card inspects the player's household. Other villagers are
            // dealt with in the world, not from a roster.
            for resident in snapshot.residents.iter().filter(|r| r.household) {
                card.spawn((
                    Button,
                    Node {
                        width: Val::Percent(100.0),
                        height: Val::Px(38.0),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    ImageNode::new(button.clone()),
                    ResidentSelector(resident.id),
                ))
                .with_child((
                    Text::new(resident.display_name.clone()),
                    TextFont {
                        font: font.clone(),
                        font_size: 18.0,
                        ..default()
                    },
                    TextColor(Color::srgb(0.04, 0.08, 0.12)),
                ));
            }
            // Fixtures are click targets rather than one hard-coded action, so
            // the card explains the verb instead of naming a single object.
            card.spawn((
                Text::new(
                    "Left-click a newcomer to select them.\nRight-click someone or something to interact.\nRight-click the ground to move there.",
                ),
                TextFont {
                    font: font.clone(),
                    font_size: 14.0,
                    ..default()
                },
                TextColor(Color::srgb(0.62, 0.72, 0.84)),
            ));
            card.spawn((
                Text::new(""),
                TextFont {
                    font: font.clone(),
                    font_size: 16.0,
                    ..default()
                },
                TextColor(Color::srgb(0.78, 0.9, 1.0)),
                OrderFeedbackText,
            ));
            // One cancel control per listed task. Each starts hidden and
            // becomes available only while the selected resident's queue has a
            // task at that position.
            for index in 0..CANCEL_SLOTS {
                card.spawn((
                    Button,
                    Node {
                        width: Val::Percent(100.0),
                        height: Val::Px(34.0),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    ImageNode::new(button.clone()),
                    Visibility::Hidden,
                    CancelTaskSlot { index },
                ))
                .with_child((
                    Text::new("Cancel task"),
                    TextFont {
                        font: font.clone(),
                        font_size: 16.0,
                        ..default()
                    },
                    TextColor(Color::srgb(0.04, 0.08, 0.12)),
                    CancelSlotText { index },
                ));
            }
            card.spawn((
                Text::new(""),
                TextFont {
                    font: font.clone(),
                    font_size: 15.0,
                    ..default()
                },
                TextColor(Color::srgb(0.78, 0.9, 1.0)),
                SemanticEventFeedText,
            ));
            card.spawn((
                Button,
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Px(32.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
                ImageNode::new(button.clone()),
                CameraControlButton::Follow,
            ))
            .with_child((
                Text::new("Follow selected: off"),
                TextFont {
                    font: font.clone(),
                    font_size: 16.0,
                    ..default()
                },
                TextColor(Color::srgb(0.04, 0.08, 0.12)),
                FollowButtonText,
            ));
            // One button per authored place, labelled from content. The
            // King's Head is a place beside the cottage, so it must not be
            // presented as a storey above it.
            for definition in &snapshot.places {
                card.spawn((
                    Button,
                    Node {
                        width: Val::Percent(100.0),
                        height: Val::Px(28.0),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    ImageNode::new(button.clone()),
                    CameraControlButton::Place(definition.place),
                ))
                .with_child((
                    Text::new(definition.display_name.clone()),
                    TextFont {
                        font: font.clone(),
                        font_size: 15.0,
                        ..default()
                    },
                    TextColor(Color::srgb(0.04, 0.08, 0.12)),
                ));
            }
        });
}

/// Builds the right-click interaction menu once, hidden. It is positioned and
/// relabelled from the `ContextMenu` resource rather than respawned.
pub(crate) fn spawn_context_menu(commands: &mut Commands, asset_server: &AssetServer) {
    let font = asset_server.load("client/ui/kenney_future_narrow.ttf");
    let button = asset_server.load("client/ui/button.png");
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Px(210.0),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(Val::Px(6.0)),
                row_gap: Val::Px(4.0),
                ..default()
            },
            BackgroundColor(Color::srgba(0.06, 0.09, 0.16, 0.94)),
            Visibility::Hidden,
            ContextMenuRoot,
        ))
        .with_children(|menu| {
            menu.spawn((
                Text::new(""),
                TextFont {
                    font: font.clone(),
                    font_size: 15.0,
                    ..default()
                },
                TextColor(Color::srgb(0.78, 0.9, 1.0)),
                ContextMenuTitle,
            ));
            for index in 0..CONTEXT_MENU_SLOTS {
                menu.spawn((
                    Button,
                    Node {
                        width: Val::Percent(100.0),
                        height: Val::Px(30.0),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    ImageNode::new(button.clone()),
                    Visibility::Hidden,
                    ContextMenuSlot { index },
                ))
                .with_child((
                    Text::new(""),
                    TextFont {
                        font: font.clone(),
                        font_size: 14.0,
                        ..default()
                    },
                    TextColor(Color::srgb(0.04, 0.08, 0.12)),
                    ContextMenuSlotText { index },
                ));
            }
        });
}

pub(crate) fn place_offset(place: u8) -> Vec2 {
    Vec2::new(0.0, f32::from(place) * 28.0 * TILE_PIXELS)
}

/// Walls are drawn as flat colour rather than an atlas cell, so a wall is
/// unmistakably solid whatever the placeholder tileset happens to contain.
const WALL_COLOUR: Color = Color::srgb(0.16, 0.14, 0.13);
const STAIR_COLOUR: Color = Color::srgb(0.85, 0.72, 0.35);
const DOOR_COLOUR: Color = Color::srgb(0.55, 0.35, 0.18);

pub(crate) fn spawn_place(
    commands: &mut Commands,
    definition: &PlaceDefinition,
    offset: Vec2,
    house: Handle<Image>,
    layout: Handle<TextureAtlasLayout>,
) {
    let place = definition.place;
    let size = Vec2::new(
        definition.width() as f32 * TILE_PIXELS,
        definition.height() as f32 * TILE_PIXELS,
    );
    commands.spawn((
        Sprite::from_color(Color::srgb(0.18, 0.22, 0.26), size),
        Transform::from_xyz(offset.x + size.x / 2.0, offset.y + size.y / 2.0, -1.0),
        PlaceVisual(place),
    ));
    for y in 0..definition.height() {
        for x in 0..definition.width() {
            let position = tile_to_world(x, y) + offset;
            if definition.is_wall(x, y) {
                commands.spawn((
                    Sprite::from_color(WALL_COLOUR, Vec2::splat(TILE_PIXELS)),
                    Transform::from_xyz(position.x, position.y, 0.5),
                    PlaceVisual(place),
                ));
                continue;
            }
            commands.spawn((
                Sprite::from_atlas_image(
                    house.clone(),
                    TextureAtlas {
                        layout: layout.clone(),
                        index: 0,
                    },
                ),
                Transform::from_xyz(position.x, position.y, 0.0),
                PlaceVisual(place),
            ));
        }
    }
}

/// Marks both ends of every threshold, so a stair and a door are visible where
/// they actually are instead of being invisible tiles the player must find by
/// walking into them.
pub(crate) fn spawn_portal_markers(commands: &mut Commands, snapshot: &CottageSnapshot) {
    for portal in &snapshot.portals {
        let colour = match portal.kind {
            PortalKind::Stairs => STAIR_COLOUR,
            PortalKind::Door => DOOR_COLOUR,
        };
        for endpoint in [portal.from, portal.to] {
            let position = tile_to_world(endpoint.x, endpoint.y) + place_offset(endpoint.place);
            commands.spawn((
                Sprite::from_color(colour, Vec2::splat(TILE_PIXELS - 6.0)),
                Transform::from_xyz(position.x, position.y, 0.75),
                Name::new(portal.id.0.clone()),
                PlaceVisual(endpoint.place),
            ));
        }
    }
}

pub(crate) fn tile_to_world(x: i32, y: i32) -> Vec2 {
    Vec2::new(
        (x as f32 + 0.5) * TILE_PIXELS,
        (y as f32 + 0.5) * TILE_PIXELS,
    )
}
