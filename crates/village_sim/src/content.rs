use std::{fs, path::Path};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::*;

/// A resident definition authored in the people content domain.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PersonDefinition {
    pub id: DefinitionId,
    pub display_name: String,
    #[serde(default)]
    pub needs: Vec<NeedDefinition>,
    #[serde(default)]
    pub conducts: Vec<DefinitionId>,
    /// Whether this person is one of the player's household. Only the
    /// household takes orders; everyone else is dealt with by interacting with
    /// them. It defaults true so the newcomers need not declare it.
    #[serde(default = "default_household")]
    pub household: bool,
    /// The slots and affordances this person exposes as an interaction target.
    /// They are the same shapes a placed object uses, so talking to someone is
    /// arbitrated by the machinery that arbitrates queueing for a toilet.
    #[serde(default)]
    pub slots: Vec<ObjectSlotDefinition>,
    #[serde(default)]
    pub affordances: Vec<ObjectAffordanceDefinition>,
    /// Authored temperament. The first traits colour how quickly this person
    /// lets a thing go.
    #[serde(default)]
    pub traits: Vec<PersonTrait>,
}

/// A person's authored temperament. Kept a closed set rather than free-form
/// ids, because each one has to mean something to the simulation before it is
/// worth authoring.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum PersonTrait {
    /// Holds on to things. Memories fade more slowly.
    ThinSkinned,
    /// Lets things go. Memories fade more quickly.
    Forgiving,
}

impl PersonTrait {
    /// How this trait scales memory decay, as `(numerator, denominator)`.
    /// Integer arithmetic throughout — see `traits-weight-forgetting-in-integers`.
    #[must_use]
    pub fn decay_weight(self) -> (u32, u32) {
        match self {
            Self::ThinSkinned => (1, 2),
            Self::Forgiving => (2, 1),
        }
    }
}

pub(crate) fn default_household() -> bool {
    true
}

/// The object type every interactable person is registered under, so the
/// client can tell a person apart from the furniture.
pub const PERSON_OBJECT_TYPE: &str = "object_type.person";

/// The intentionally small first need schema. More needs will use the same
/// authored shape once Cottage Contention is proven.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct NeedDefinition {
    pub kind: NeedKind,
    pub initial: u8,
    pub decay_per_tick: u8,
    pub activate_at: u8,
    pub retain_above: u8,
    pub recovery: u8,
    /// The value at or above which an autonomous need escalates to the Urgent
    /// band and preempts the household's player task queue. It defaults high
    /// so a need that omits it never escalates.
    #[serde(default = "default_urgent_at")]
    pub urgent_at: u8,
}

pub(crate) fn default_urgent_at() -> u8 {
    u8::MAX
}

/// The six things a body wants. Each is a bounded scalar rising towards
/// discomfort, so a higher value always means a more pressing need.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub enum NeedKind {
    Hunger,
    Energy,
    Toilet,
    Hygiene,
    Warmth,
    Comfort,
}

impl NeedKind {
    /// The player-facing name of the need.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Hunger => "hunger",
            Self::Energy => "tiredness",
            Self::Toilet => "toilet",
            Self::Hygiene => "grubbiness",
            Self::Warmth => "cold",
            Self::Comfort => "discomfort",
        }
    }

    /// How the client narrates pursuing it.
    #[must_use]
    pub fn intention_label(self) -> &'static str {
        match self {
            Self::Hunger => "Find something to eat",
            Self::Energy => "Get some rest",
            Self::Toilet => "Use toilet",
            Self::Hygiene => "Get clean",
            Self::Warmth => "Warm up",
            Self::Comfort => "Sit down",
        }
    }
}

/// A situation larger than one person, as a graph of stages.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct InitiativeDefinition {
    pub id: DefinitionId,
    pub display_name: String,
    /// Whose idea it was. Stances are read from what people hold about them.
    pub proposer: DefinitionId,
    /// Where it starts.
    pub opens_at: DefinitionId,
    pub stages: Vec<InitiativeStageDefinition>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct InitiativeStageDefinition {
    pub id: DefinitionId,
    /// What the noticeboard says while this stage holds. Absent means the
    /// stage is not public, so nothing is posted and nobody reads of it.
    #[serde(default)]
    pub notice: Option<String>,
    /// Where it can go from here, tried in order so an earlier edge wins a tie.
    #[serde(default)]
    pub transitions: Vec<InitiativeTransitionDefinition>,
    /// Whether arriving here ends the matter.
    #[serde(default)]
    pub concluded: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct InitiativeTransitionDefinition {
    pub to: DefinitionId,
    pub when: InitiativeCondition,
}

/// What has to be true for an initiative to move on.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum InitiativeCondition {
    /// This many villagers have spoken for it.
    SupportAtLeast(u8),
    /// This many have spoken against.
    OppositionAtLeast(u8),
    /// The date arrived. Neglect resolves a thing as surely as a campaign,
    /// which is what makes a deadline pressure rather than decoration.
    OnOrAfter(TimeOfDay),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct InitiativesAsset {
    pub initiatives: Vec<InitiativeDefinition>,
}

/// Something that needs several people, and who is to do what.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CoordinatorDefinition {
    pub id: DefinitionId,
    pub display_name: String,
    /// The initiative stage that sets it off.
    pub starts_when: DefinitionId,
    /// Handed out in order to whoever is available, one each.
    pub roles: Vec<RoleDefinition>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RoleDefinition {
    pub id: DefinitionId,
    pub display_name: String,
    /// Asked of the conduct stack like any other semantic call, so how a
    /// person fills a role is still a matter of who they are.
    pub conduct: DefinitionId,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CoordinatorsAsset {
    pub coordinators: Vec<CoordinatorDefinition>,
}

/// A kind of supply. Stacks of these live in cupboards; a person carries at
/// most one at a time.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ItemDefinition {
    pub id: DefinitionId,
    pub display_name: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ItemsAsset {
    pub items: Vec<ItemDefinition>,
}

/// How much of one supply a recipe wants.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct IngredientDefinition {
    pub item: DefinitionId,
    pub count: u8,
    /// Used when it is there and skipped when it is not. An optional
    /// ingredient raises the quality of the result rather than gating it, so a
    /// bare cupboard still feeds the household.
    #[serde(default)]
    pub optional: bool,
}

/// Something that can be made.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RecipeDefinition {
    pub id: DefinitionId,
    pub display_name: String,
    /// The fixture it is made at.
    pub tool: DefinitionId,
    pub ingredients: Vec<IngredientDefinition>,
    /// What comes out, and how long the making takes.
    pub output: DefinitionId,
    pub duration_ticks: u8,
    /// What the result answers, at plain quality. Each optional ingredient
    /// actually used adds `quality_bonus` to it.
    pub recovers: NeedRecoveryDefinition,
    #[serde(default)]
    pub quality_bonus: u8,
}

/// What a use puts back, and where.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RestockDefinition {
    pub cupboard: DefinitionId,
    /// The levels the cupboard is brought back up to. Never down: coming home
    /// with the shopping does not throw away what was already in the larder.
    pub levels: Vec<ItemStackDefinition>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RecipesAsset {
    pub recipes: Vec<RecipeDefinition>,
}

/// One point on an authored utility curve.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CurvePoint {
    pub input: i32,
    pub score: i32,
}

/// A piecewise-linear map from an intention's input to a score, in integers
/// throughout. Curves rather than weights, because most appetites are
/// ignorable until quite suddenly they are not.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct UtilityCurve {
    pub points: Vec<CurvePoint>,
}

impl UtilityCurve {
    /// The score for an input, interpolated between the authored points and
    /// clamped to the ends. Integer arithmetic: the division truncates, which
    /// is a deterministic answer on every machine.
    #[must_use]
    pub fn score(&self, input: i32) -> i32 {
        let Some(first) = self.points.first() else {
            return 0;
        };
        if input <= first.input {
            return first.score;
        }
        for pair in self.points.windows(2) {
            let (left, right) = (pair[0], pair[1]);
            if input <= right.input {
                let span = right.input - left.input;
                if span <= 0 {
                    return right.score;
                }
                let travelled = input - left.input;
                return left.score + (right.score - left.score) * travelled / span;
            }
        }
        self.points.last().map_or(0, |point| point.score)
    }
}

/// What an intention's score is read from.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum IntentionSource {
    /// How pressing one of the six needs is.
    Need(NeedKind),
    /// Minutes until an accepted commitment's hour; negative once it has
    /// passed, so a curve can make lateness more pressing than anticipation.
    CommitmentDue,
    /// Whether this person has been handed a role in something that needs
    /// several people. It competes on the same table as hunger, so somebody
    /// can simply not turn up.
    HoldingARole,
    /// How empty a cupboard is, nothing left reading 100. Wanting the shopping
    /// done is an appetite like any other: it presses when the larder is empty
    /// enough to be worth the walk, and not before.
    CupboardRunningLow(DefinitionId),
}

/// A reason to adjust an intention's score, applied on top of its curve.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum ModifierCondition {
    /// Somebody else who accepted the same commitment is disapproved of.
    AnotherAttendeeIsDisapprovedOf,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct IntentionModifier {
    pub when: ModifierCondition,
    pub delta: i32,
}

/// One thing a person might want, and how badly.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct IntentionDefinition {
    pub id: DefinitionId,
    pub display_name: String,
    pub source: IntentionSource,
    pub curve: UtilityCurve,
    /// Added to this intention's score while it is already the one being
    /// pursued, so a resident is not pulled off something they have started by
    /// a rival that is barely ahead.
    #[serde(default)]
    pub commitment_bonus: i32,
    /// The conduct slot asked how to satisfy this. Resolution happens when the
    /// intention is chosen, so a conduct can answer differently later.
    pub conduct: DefinitionId,
    #[serde(default)]
    pub modifiers: Vec<IntentionModifier>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct IntentionsAsset {
    pub intentions: Vec<IntentionDefinition>,
}

/// All people definitions loaded for one scenario.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PeopleAsset {
    pub people: Vec<PersonDefinition>,
}

/// A scenario authored separately from its people definitions.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ScenarioDefinition {
    pub id: DefinitionId,
    pub seed: u64,
    pub people: Vec<DefinitionId>,
    pub map: DefinitionId,
    pub objects: Vec<DefinitionId>,
    pub placements: Vec<ResidentPlacement>,
    /// The in-world time the scenario begins at. Defaults to morning so older
    /// scenarios that omit it still load.
    #[serde(default = "default_start_time_of_day")]
    pub start_time_of_day: TimeOfDay,
    /// Time-bound neighbour invitations the scenario schedules for the day.
    #[serde(default)]
    pub invitations: Vec<InvitationDefinition>,
}

/// An authored, time-bound invitation a neighbour extends to the household —
/// for example the First Friday pub quiz. Firing it emits a world event; it
/// never overrides autonomy directly.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct InvitationDefinition {
    /// The neighbour extending the invitation. They are a spawned resident who
    /// walks to the household's door and waits to be spoken to.
    pub host: DefinitionId,
    /// The tile the host calls at — the household's doorstep. They set off for
    /// it at `invite_at` and wait there.
    pub call_at_tile: TilePosition,
    /// The in-world time the host sets out to deliver the invitation.
    pub invite_at: TimeOfDay,
    /// The in-world time of the event the household is invited to.
    pub event_at: TimeOfDay,
    /// The tile the household gathers at for the event. Each committed resident
    /// heads to this tile offset by their household order so they never target
    /// the same tile.
    pub venue_tile: TilePosition,
}

/// How a witnessed social event lands on the people who saw it. Both the sting
/// of the memory and the arithmetic of the relationship it moves are authored,
/// so a consequence sits in content beside the prose that describes it.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SocialOutcomeDefinition {
    /// The salience the memory forms at, and how much of it drains per tick.
    /// A memory lapses when its salience reaches nothing.
    pub salience: u8,
    pub salience_decay_per_tick: u8,
    /// How many ticks the moment lasts — how long the person is visibly caught
    /// up in it, as distinct from how long they remember it.
    pub moment_ticks: u32,
    /// Directional changes the observer records about the subject.
    #[serde(default)]
    pub relationship: Vec<RelationshipDeltaDefinition>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RelationshipDeltaDefinition {
    pub dimension: RelationshipDimension,
    pub delta: i16,
}

/// The authored social consequences of the corner-seat moment. Milestone 3
/// generalises this to a table keyed by event; the narrow first cut carries the
/// one witnessed event the simulation produces.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SocialOutcomesAsset {
    /// How it lands on the person who sat down.
    pub took_pargeter_seat: SocialOutcomeDefinition,
    /// How it lands on each person who saw them do it.
    pub witnessed_pargeter_seat: SocialOutcomeDefinition,
    /// How disapproval accumulates into a label and how it lifts again.
    pub disapproval: BeliefDefinition,
}

/// The arithmetic of coming to think something of somebody. Authored because
/// how readily a village decides you are a nuisance is a matter of tone.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct BeliefDefinition {
    /// Confidence gained from one witnessed incident.
    pub confidence_per_evidence: u8,
    /// Confidence lost each tick when nothing renews it, so a reputation
    /// nobody keeps alive lifts on its own.
    pub confidence_decay_per_tick: u8,
    /// The label is applied at or above this confidence.
    pub enter_at: u8,
    /// And removed only at or below this one. Lower than `enter_at`, so an
    /// opinion at the boundary does not flicker on and off.
    pub exit_at: u8,
}

impl SocialOutcomesAsset {
    /// How fast a memory of this perception fades.
    #[must_use]
    pub fn decay_for(&self, perception: ClientPerception) -> Option<u8> {
        match perception {
            ClientPerception::TookPargeterSeat => {
                Some(self.took_pargeter_seat.salience_decay_per_tick)
            }
            ClientPerception::WitnessedPargeterSeat => {
                Some(self.witnessed_pargeter_seat.salience_decay_per_tick)
            }
        }
    }
}

/// A resident's accepted, time-bound commitment to attend an event. It is a
/// normal autonomous pursuit that yields to player orders and bodily needs; it
/// never overrides autonomy.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub(crate) struct QuizCommitment {
    pub(crate) destination: TilePosition,
    pub(crate) active_from: TimeOfDay,
}

/// An authored starting tile for a resident in a scenario.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ResidentPlacement {
    pub person: DefinitionId,
    pub position: TilePosition,
}

/// A tile in the layered authoritative map. `place` is the index of the
/// authored place the tile belongs to; it carries no ordering meaning, so the
/// King's Head is a place beside the cottage rather than a storey above it.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct TilePosition {
    pub place: u8,
    pub x: i32,
    pub y: i32,
}

/// One named surface of the map, drawn as ASCII rows so an interior can be
/// read and rearranged by eye instead of as a list of blocked coordinates.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PlaceDefinition {
    pub id: DefinitionId,
    /// The player-facing name of the place, authored rather than derived, so
    /// the client never has to invent a label for a surface index.
    pub display_name: String,
    pub place: u8,
    /// The layout, top row first. `#` is a wall and any other character is
    /// walkable, so the authored art reads the way the place is drawn.
    pub rows: Vec<String>,
}

/// The character marking an impassable tile in an authored layout.
pub const WALL: u8 = b'#';

impl PlaceDefinition {
    /// The width of the widest row. Ragged rows are rejected by validation, so
    /// after that this is every row's width.
    #[must_use]
    pub fn width(&self) -> i32 {
        self.rows.iter().map(|row| row.len()).max().unwrap_or(0) as i32
    }

    #[must_use]
    pub fn height(&self) -> i32 {
        self.rows.len() as i32
    }

    /// Whether a tile is a wall. `y` counts up from the bottom while rows are
    /// authored top-down, so the first row is the top of the place as drawn.
    #[must_use]
    pub fn is_wall(&self, x: i32, y: i32) -> bool {
        let Ok(row_index) = usize::try_from(self.height() - 1 - y) else {
            return true;
        };
        let Some(row) = self.rows.get(row_index) else {
            return true;
        };
        usize::try_from(x)
            .ok()
            .and_then(|x| row.as_bytes().get(x))
            .is_none_or(|tile| *tile == WALL)
    }
}

/// An occupiable connection between two map tiles. Stairs and doors are the
/// same mechanism: both are thresholds arbitrated as a single occupant at a
/// time, so the only way between two places is through one.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PortalDefinition {
    pub id: DefinitionId,
    /// How the client should draw the threshold. Presentation only; the
    /// simulation treats every portal identically.
    #[serde(default)]
    pub kind: PortalKind,
    /// What the player calls this threshold — "The stairs", "The front door".
    #[serde(default)]
    pub display_name: String,
    /// What crossing it is called from each end. A place index carries no
    /// ordering, so which way is upstairs and which way is out cannot be
    /// derived — it is authored. `from_label` is offered to someone standing
    /// at `from`, `to_label` to someone standing at `to`.
    #[serde(default)]
    pub from_label: String,
    #[serde(default)]
    pub to_label: String,
    pub from: TilePosition,
    pub to: TilePosition,
    pub traversal_ticks: u8,
}

impl PortalDefinition {
    /// The far side of this threshold from a tile, with the label for making
    /// that crossing, when the tile is one of its ends.
    #[must_use]
    pub fn crossing_from(&self, tile: TilePosition) -> Option<(&str, TilePosition)> {
        if tile == self.from {
            Some((self.from_label.as_str(), self.to))
        } else if tile == self.to {
            Some((self.to_label.as_str(), self.from))
        } else {
            None
        }
    }
}

/// What sort of threshold a portal is. The simulation does not branch on this;
/// it exists so the client can draw a stair as a stair and a door as a door.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum PortalKind {
    #[default]
    Stairs,
    Door,
}

/// A data-authored map of named places joined by thresholds.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct MapAsset {
    pub id: DefinitionId,
    pub places: Vec<PlaceDefinition>,
    pub portals: Vec<PortalDefinition>,
}

impl MapAsset {
    /// The place a surface index names, if the map authors one.
    #[must_use]
    pub fn place(&self, index: u8) -> Option<&PlaceDefinition> {
        self.places.iter().find(|place| place.place == index)
    }

    /// Rejects a map whose places collide on a surface index or whose portals
    /// lead somewhere no place defines. Both would otherwise fail silently as
    /// a resident who cannot be drawn or a threshold onto nothing.
    pub(crate) fn validate(&self) -> Result<(), ContentError> {
        let mut seen = std::collections::BTreeSet::new();
        for place in &self.places {
            if !seen.insert(place.place) {
                return Err(ContentError::DuplicatePlaceIndex {
                    map: self.id.clone(),
                    index: place.place,
                });
            }
            // A short row would silently become wall, turning a typo in the
            // layout into an unreachable corner of the map.
            if place
                .rows
                .iter()
                .any(|row| row.len() != place.width() as usize)
            {
                return Err(ContentError::RaggedPlaceLayout {
                    place: place.id.clone(),
                });
            }
        }
        for portal in &self.portals {
            for endpoint in [portal.from, portal.to] {
                if self.place(endpoint.place).is_none() {
                    return Err(ContentError::PortalLeavesTheMap {
                        portal: portal.id.clone(),
                        endpoint,
                    });
                }
            }
        }
        Ok(())
    }
}

/// A capability exclusively used by a primitive while it is executing.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub enum Capability {
    Hands,
}

/// A named, exclusive slot on a smart object.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ObjectSlotDefinition {
    pub id: DefinitionId,
}

/// One executable interaction exposed by a data-defined smart object.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ObjectAffordanceDefinition {
    pub id: DefinitionId,
    /// The need this answers and how much of it this use relieves. Authored
    /// here so a bed becomes restful by editing content, never by teaching the
    /// simulation which fixture serves which appetite.
    #[serde(default)]
    pub recovers: Option<NeedRecoveryDefinition>,
    /// The cupboard this use refills, and to what. Authored here for the same
    /// reason `recovers` is: the simulation holds no table of which fixture
    /// replenishes which store. Nothing is bought — there is no money and no
    /// stock behind the counter to deplete — because prices and wages belong
    /// with the deferred village economy.
    #[serde(default)]
    pub restocks: Option<RestockDefinition>,
    /// How this interaction is offered to the player, as a verb phrase — "Use
    /// the toilet", "Order a drink". Authored here because player-facing prose
    /// never belongs in simulation logic.
    #[serde(default)]
    pub display_name: String,
    pub slot: DefinitionId,
    pub capability: Capability,
    pub duration_ticks: u8,
}

/// What using something does for a need.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct NeedRecoveryDefinition {
    pub need: NeedKind,
    /// How far the need falls on completion. Saturating, so over-generous
    /// authoring simply satisfies it rather than wrapping.
    pub amount: u8,
}

/// An object instance placed in the authored map.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SmartObjectDefinition {
    pub id: DefinitionId,
    /// What the player calls this thing. It heads the interaction menu, so it
    /// is authored rather than derived from the id.
    #[serde(default)]
    pub display_name: String,
    pub object_type: DefinitionId,
    pub position: TilePosition,
    /// Whether this fixture blocks its tile. Solid furniture is stood beside;
    /// everything else — a toilet, a seat, a bed — is stood or sat on. It
    /// defaults false so a fixture is only in the way when somebody says so.
    #[serde(default)]
    pub solid: bool,
    pub slots: Vec<ObjectSlotDefinition>,
    pub affordances: Vec<ObjectAffordanceDefinition>,
    /// Supplies kept here. A fixture with stocks is a cupboard.
    #[serde(default)]
    pub stocks: Vec<ItemStackDefinition>,
}

/// A quantity of one supply sitting in a container.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ItemStackDefinition {
    pub item: DefinitionId,
    pub count: u8,
}

/// All smart object instances loaded for one scenario.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ObjectsAsset {
    pub objects: Vec<SmartObjectDefinition>,
}

/// A conduct maps a behaviour slot to an authored plan. Slice five supports
/// only the Human toilet method; the priority field preserves the intended
/// conduct-resolution contract without prematurely building generic HTN.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ConductAsset {
    pub id: DefinitionId,
    /// Which layer of the stack this conduct sits in. A contextual conduct
    /// answers before a persistent one, and a persistent before an intrinsic,
    /// so being in the pub can change how somebody does a thing without
    /// rewriting who they are.
    #[serde(default)]
    pub layer: ConductLayer,
    pub methods: Vec<ConductMethodDefinition>,
}

/// The three layers a conduct can occupy, answered outermost first.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub enum ConductLayer {
    /// Who somebody is. The fallback, and the only layer guaranteed present.
    #[default]
    Intrinsic,
    /// Something they have taken on for a while.
    Persistent,
    /// Something true only where they presently are.
    Contextual,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ConductMethodDefinition {
    pub slot: DefinitionId,
    pub plan: DefinitionId,
    pub priority: i32,
    /// A recipe this way of doing things depends on. The stack passes over
    /// the method when the cupboards cannot supply it, which is how somebody
    /// makes toast because there is bread rather than because a plan said so.
    #[serde(default)]
    pub needs_recipe: Option<DefinitionId>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PlanAsset {
    pub id: DefinitionId,
    #[serde(default)]
    pub priority: i32,
    /// Run in order. A step may be a primitive, another plan, or a semantic
    /// call the conduct stack answers when it is reached.
    pub steps: Vec<PlanStep>,
}

/// One step of an authored plan.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum PlanStep {
    /// Use a named fixture. The resident approaches it first.
    Use {
        object: DefinitionId,
        affordance: DefinitionId,
    },
    /// Stand somewhere.
    GoTo { tile: TilePosition },
    /// Expand into another plan. This is what lets a meal be authored as
    /// gathering, cooking and eating rather than one opaque use.
    Plan { plan: DefinitionId },
    /// Ask the conduct stack how this person does a thing, resolved at the
    /// moment the step runs rather than at load.
    Conduct { slot: DefinitionId },
    /// Make something at its tool, consuming ingredients from a cupboard in
    /// the same place and leaving the cook carrying the result.
    Prepare { recipe: DefinitionId },
    /// Eat or otherwise use up whatever is being carried.
    Consume,
}

/// The content required to construct a scenario runner.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScenarioContent {
    pub scenario: ScenarioDefinition,
    pub people: PeopleAsset,
    pub map: MapAsset,
    pub objects: ObjectsAsset,
    pub conducts: Vec<ConductAsset>,
    pub plans: Vec<PlanAsset>,
    pub social_outcomes: SocialOutcomesAsset,
    pub intentions: IntentionsAsset,
    pub items: ItemsAsset,
    pub recipes: RecipesAsset,
    pub initiatives: InitiativesAsset,
    pub coordinators: CoordinatorsAsset,
}

impl ScenarioContent {
    /// Loads the initial domain-separated RON fixture from a content root on
    /// disk.
    pub fn load_cottage_arrival(content_root: impl AsRef<Path>) -> Result<Self, ContentError> {
        let content_root = content_root.as_ref();
        let scenario = load_ron(content_root.join("scenarios/cottage_arrival.ron"))?;
        let people = load_ron(content_root.join("people/newcomers.ron"))?;
        let map = load_ron(content_root.join("maps/cottage.ron"))?;
        let objects = load_ron(content_root.join("objects/cottage.ron"))?;
        let conducts = vec![
            load_ron(content_root.join("conducts/human.ron"))?,
            load_ron(content_root.join("conducts/filling_a_role.ron"))?,
            load_ron(content_root.join("conducts/take_the_corner.ron"))?,
        ];
        let plans = vec![
            load_ron(content_root.join("plans/toilet_need.ron"))?,
            load_ron(content_root.join("plans/make_a_meal.ron"))?,
            load_ron(content_root.join("plans/sleep.ron"))?,
            load_ron(content_root.join("plans/wash.ron"))?,
            load_ron(content_root.join("plans/warm_up.ron"))?,
            load_ron(content_root.join("plans/sit_down.ron"))?,
            load_ron(content_root.join("plans/attend_the_quiz.ron"))?,
            load_ron(content_root.join("plans/make_tea.ron"))?,
            load_ron(content_root.join("plans/make_toast.ron"))?,
            load_ron(content_root.join("plans/make_supper.ron"))?,
            load_ron(content_root.join("plans/have_a_drink.ron"))?,
            load_ron(content_root.join("plans/take_the_corner.ron"))?,
            load_ron(content_root.join("plans/get_the_shopping.ron"))?,
        ];
        let social_outcomes = load_ron(content_root.join("social/outcomes.ron"))?;
        let intentions = load_ron(content_root.join("intentions/cottage.ron"))?;
        let items = load_ron(content_root.join("items/cottage.ron"))?;
        let recipes = load_ron(content_root.join("recipes/cottage.ron"))?;
        let initiatives = load_ron(content_root.join("initiatives/cottage.ron"))?;
        let coordinators = load_ron(content_root.join("coordinators/cottage.ron"))?;
        Ok(Self {
            scenario,
            people,
            map,
            objects,
            conducts,
            plans,
            social_outcomes,
            intentions,
            items,
            recipes,
            initiatives,
            coordinators,
        })
    }

    /// Builds the same Cottage Arrival content from RON embedded at compile
    /// time, so it needs no filesystem. This is the load path for targets
    /// without `std::fs`, such as `wasm32-unknown-unknown`.
    pub fn embedded_cottage_arrival() -> Result<Self, ContentError> {
        macro_rules! embedded {
            ($relative:literal) => {
                parse_ron(
                    std::path::PathBuf::from(concat!("assets/content/", $relative)),
                    include_str!(concat!("../../../assets/content/", $relative)),
                )?
            };
        }
        Ok(Self {
            scenario: embedded!("scenarios/cottage_arrival.ron"),
            people: embedded!("people/newcomers.ron"),
            map: embedded!("maps/cottage.ron"),
            objects: embedded!("objects/cottage.ron"),
            conducts: vec![
                embedded!("conducts/human.ron"),
                embedded!("conducts/filling_a_role.ron"),
                embedded!("conducts/take_the_corner.ron"),
            ],
            plans: vec![
                embedded!("plans/toilet_need.ron"),
                embedded!("plans/make_a_meal.ron"),
                embedded!("plans/sleep.ron"),
                embedded!("plans/wash.ron"),
                embedded!("plans/warm_up.ron"),
                embedded!("plans/sit_down.ron"),
                embedded!("plans/attend_the_quiz.ron"),
                embedded!("plans/make_tea.ron"),
                embedded!("plans/make_toast.ron"),
                embedded!("plans/make_supper.ron"),
                embedded!("plans/have_a_drink.ron"),
                embedded!("plans/take_the_corner.ron"),
                embedded!("plans/get_the_shopping.ron"),
            ],
            social_outcomes: embedded!("social/outcomes.ron"),
            intentions: embedded!("intentions/cottage.ron"),
            items: embedded!("items/cottage.ron"),
            recipes: embedded!("recipes/cottage.ron"),
            initiatives: embedded!("initiatives/cottage.ron"),
            coordinators: embedded!("coordinators/cottage.ron"),
        })
    }
}

pub(crate) fn parse_ron<T: for<'de> Deserialize<'de>>(
    path: std::path::PathBuf,
    source: &str,
) -> Result<T, ContentError> {
    ron::from_str(source).map_err(|source| ContentError::Parse {
        path,
        source: Box::new(source),
    })
}

pub(crate) fn load_ron<T: for<'de> Deserialize<'de>>(
    path: impl AsRef<Path>,
) -> Result<T, ContentError> {
    let path = path.as_ref();
    let source = fs::read_to_string(path).map_err(|source| ContentError::Read {
        path: path.to_path_buf(),
        source,
    })?;
    parse_ron(path.to_path_buf(), &source)
}

/// Errors loading or resolving authored scenario content.
#[derive(Debug, Error)]
pub enum ContentError {
    #[error("could not read content file {path}")]
    Read {
        path: std::path::PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("could not parse RON content file {path}")]
    Parse {
        path: std::path::PathBuf,
        #[source]
        source: Box<ron::error::SpannedError>,
    },
    #[error("scenario references missing person definition {0:?}")]
    MissingPerson(DefinitionId),
    #[error("scenario references map {expected:?}, but loaded map is {actual:?}")]
    WrongMap {
        expected: DefinitionId,
        actual: DefinitionId,
    },
    #[error("map {map:?} defines more than one place at surface index {index}")]
    DuplicatePlaceIndex { map: DefinitionId, index: u8 },
    #[error("place {place:?} has rows of differing widths")]
    RaggedPlaceLayout { place: DefinitionId },
    #[error("portal {portal:?} has endpoint {endpoint:?} in a place the map does not define")]
    PortalLeavesTheMap {
        portal: DefinitionId,
        endpoint: TilePosition,
    },
    #[error("object {object:?} is placed at {position:?}, which is not a walkable tile")]
    ObjectInsideAWall {
        object: DefinitionId,
        position: TilePosition,
    },
    #[error("solid fixture {object:?} at {position:?} stands in a doorway or on a stair")]
    SolidFixtureBlocksAThreshold {
        object: DefinitionId,
        position: TilePosition,
    },
    #[error("solid fixture {object:?} is placed on {person:?}'s starting tile")]
    SolidFixtureBlocksAPlacement {
        object: DefinitionId,
        person: DefinitionId,
    },
    #[error("scenario is missing a placement for person definition {0:?}")]
    MissingPlacement(DefinitionId),
    #[error("scenario references missing object definition {0:?}")]
    MissingObject(DefinitionId),
    #[error("placement for {person:?} is not a walkable map tile: {position:?}")]
    InvalidPlacement {
        person: DefinitionId,
        position: TilePosition,
    },
    #[error(
        "placement for {person:?} conflicts with {occupied_by:?} at occupied tile {position:?}"
    )]
    DuplicatePlacement {
        person: DefinitionId,
        occupied_by: DefinitionId,
        position: TilePosition,
    },
    #[error("person {person:?} references missing conduct {conduct:?}")]
    MissingConduct {
        person: DefinitionId,
        conduct: DefinitionId,
    },
    #[error(
        "person {person:?} can hold intention {intention:?}, but no conduct of theirs answers {slot:?}"
    )]
    NoConductAnswersIntention {
        person: DefinitionId,
        intention: DefinitionId,
        slot: DefinitionId,
    },
    #[error("conduct {conduct:?} references missing plan {plan:?}")]
    MissingNeedPlan {
        conduct: DefinitionId,
        plan: DefinitionId,
    },
    #[error("plan {plan:?} names an object or affordance that does not exist")]
    InvalidNeedPlan { plan: DefinitionId },
}
