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
}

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

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum NeedKind {
    Toilet,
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
    /// The neighbour extending the invitation. It need not be a spawned
    /// resident in this slice; the off-screen host is recorded for later work.
    pub host: DefinitionId,
    /// The in-world time the invitation is delivered.
    pub invite_at: TimeOfDay,
    /// The in-world time of the event the household is invited to.
    pub event_at: TimeOfDay,
    /// The tile the household gathers at for the event. Each committed resident
    /// heads to this tile offset by their household order so they never target
    /// the same tile.
    pub venue_tile: TilePosition,
}

/// A resident's accepted, time-bound commitment to attend an event. It is a
/// normal autonomous pursuit that yields to player orders and bodily needs; it
/// never overrides autonomy.
#[derive(Clone, Copy, Debug)]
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

/// A tile in the layered authoritative map.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct TilePosition {
    pub floor: u8,
    pub x: i32,
    pub y: i32,
}

/// A single floor's navigable bounds and non-walkable tiles.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct FloorDefinition {
    pub floor: u8,
    pub width: i32,
    pub height: i32,
    #[serde(default)]
    pub blocked: Vec<TilePosition>,
}

/// An occupiable connection between two map tiles.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PortalDefinition {
    pub id: DefinitionId,
    pub from: TilePosition,
    pub to: TilePosition,
    pub traversal_ticks: u8,
}

/// A data-authored layered map.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct MapAsset {
    pub id: DefinitionId,
    pub floors: Vec<FloorDefinition>,
    pub portals: Vec<PortalDefinition>,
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
    pub slot: DefinitionId,
    pub capability: Capability,
    pub duration_ticks: u8,
}

/// An object instance placed in the authored map.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SmartObjectDefinition {
    pub id: DefinitionId,
    pub object_type: DefinitionId,
    pub position: TilePosition,
    pub slots: Vec<ObjectSlotDefinition>,
    pub affordances: Vec<ObjectAffordanceDefinition>,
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
    pub methods: Vec<ConductMethodDefinition>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ConductMethodDefinition {
    pub slot: DefinitionId,
    pub plan: DefinitionId,
    pub priority: i32,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PlanAsset {
    pub id: DefinitionId,
    pub object: DefinitionId,
    pub affordance: DefinitionId,
    pub priority: i32,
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
        let conducts = vec![load_ron(content_root.join("conducts/human.ron"))?];
        let plans = vec![load_ron(content_root.join("plans/toilet_need.ron"))?];
        Ok(Self {
            scenario,
            people,
            map,
            objects,
            conducts,
            plans,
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
            conducts: vec![embedded!("conducts/human.ron")],
            plans: vec![embedded!("plans/toilet_need.ron")],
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
    #[error("conduct {conduct:?} has no Human toilet method")]
    MissingToiletMethod { conduct: DefinitionId },
    #[error("conduct {conduct:?} references missing toilet plan {plan:?}")]
    MissingToiletPlan {
        conduct: DefinitionId,
        plan: DefinitionId,
    },
    #[error("toilet plan {plan:?} names an invalid object affordance")]
    InvalidToiletPlan { plan: DefinitionId },
}
