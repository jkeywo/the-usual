use serde::Serialize;

use crate::*;

/// Immutable outcome emitted by the authoritative simulation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, serde::Deserialize)]
pub struct WorldEvent {
    pub tick: u64,
    pub kind: WorldEventKind,
}

/// Semantic event kinds available in the initial runner.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, serde::Deserialize)]
pub enum WorldEventKind {
    TickCompleted {
        /// A keyed deterministic draw, included in this minimal runner so
        /// replay tests exercise the seed contract before gameplay actions
        /// begin using it.
        keyed_marker: u64,
    },
    GoToArrived {
        resident: SimId,
        destination: TilePosition,
    },
    GoToWaited {
        resident: SimId,
        blocked_by: SimId,
        position: TilePosition,
    },
    GoToFailed {
        resident: SimId,
        destination: TilePosition,
    },
    GoToCancelled {
        task: PlayerTaskId,
        resident: SimId,
        destination: TilePosition,
    },
    ObjectUseStarted {
        resident: SimId,
        object: DefinitionId,
        affordance: DefinitionId,
    },
    ObjectUseWaited {
        resident: SimId,
        object: DefinitionId,
        affordance: DefinitionId,
        blocked_by: SimId,
    },
    ObjectUseCompleted {
        resident: SimId,
        object: DefinitionId,
        affordance: DefinitionId,
    },
    /// A use answered one of a resident's needs, leaving it at `value`.
    NeedRecovered {
        resident: SimId,
        need: NeedKind,
        value: u8,
    },
    PlayerCommandAccepted {
        task: PlayerTaskId,
    },
    PlayerCommandRejected {
        task: PlayerTaskId,
        reason: PlayerCommandRejection,
    },
    TaskCancelled {
        task: PlayerTaskId,
        resident: SimId,
        object: DefinitionId,
        affordance: DefinitionId,
    },
    /// A time-bound neighbour invitation was delivered at its authored time.
    NeighbourInvitation {
        host: DefinitionId,
        event_at: TimeOfDay,
    },
    /// A resident took Mr Pargeter's corner seat while the pub was open. The
    /// participant and any co-present witnesses form distinct perceptions.
    PargeterSeatTaken {
        participant: SimId,
        witnessed_by: Vec<SimId>,
    },
    /// Somebody made something. `extras` counts the optional ingredients that
    /// happened to be in, which is what made it a better one.
    MealPrepared {
        cook: SimId,
        recipe: DefinitionId,
        extras: u8,
    },
    MealEaten {
        eater: SimId,
        item: DefinitionId,
    },
    /// Somebody put their name to a village question, one way or the other.
    SpokeOnInitiative {
        resident: SimId,
        initiative: DefinitionId,
        stance: Stance,
    },
    /// A village situation moved on, because a condition was met or a date
    /// arrived with nothing done.
    InitiativeMoved {
        initiative: DefinitionId,
        stage: DefinitionId,
    },
    /// The household read something off the noticeboard, and so may now be
    /// shown it.
    NoticeRead {
        resident: SimId,
        initiative: DefinitionId,
    },
    /// Somebody was handed a job in something that needs several people.
    /// Being handed it is all this records: whether they get round to it is
    /// decided by the same table of intentions as everything else.
    RoleAccepted {
        resident: SimId,
        coordinator: DefinitionId,
        role: DefinitionId,
    },
    /// A role was seen through and given back.
    RoleDischarged {
        resident: SimId,
        role: DefinitionId,
    },
    /// Somebody came back from the shop and the larder is full again.
    CupboardRestocked {
        shopper: SimId,
        cupboard: DefinitionId,
        /// How much was actually wanted. Nothing was bought and nothing paid
        /// for; the shop has no stock of its own to run down.
        brought: u16,
    },
    /// A committed resident reached the pub for the quiz.
    QuizArrived {
        resident: SimId,
    },
}

/// A resident's presentation-safe subjective take on a witnessed social
/// moment. Distinct roles produce distinct perceptions of the same event.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub enum ClientPerception {
    TookPargeterSeat,
    WitnessedPargeterSeat,
}

/// A fact the household has come to know. The player only ever sees household
/// knowledge, never omniscient world state.
#[derive(
    Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, serde::Deserialize, serde::Serialize,
)]
pub(crate) enum HouseholdKnowledge {
    PargeterSeatCustom,
}

/// What a resident is visibly caught up in just now. A moment expires on its
/// own after an authored window; the memory it leaves behind is the durable
/// half. They answer different questions, so they are kept apart.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct Moment {
    pub perception: ClientPerception,
    pub expires_tick: u64,
}

/// One episodic memory held by a resident. It records a perception, who it was
/// about, and when — carried by a salience that decays until the memory lapses.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct Memory {
    /// The subjective take being remembered.
    pub perception: ClientPerception,
    /// The resident the memory is about, which is the person a relationship
    /// entry was written against. A memory of one's own act is about oneself.
    pub about: SimId,
    pub formed_tick: u64,
    /// How sharply it is still felt, from its authored initial value down to
    /// nothing, at which point the memory is dropped.
    pub salience: u8,
}

/// What a belief is about. A closed set, because each topic has to mean
/// something to the simulation before it is worth holding.
#[derive(
    Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, serde::Deserialize, serde::Serialize,
)]
pub enum BeliefTopic {
    /// That this person does not think about how they land on other people.
    Inconsiderate,
}

impl BeliefTopic {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Inconsiderate => "inconsiderate",
        }
    }
}

/// Whether an opinion is hardening or softening. This is the part that reads
/// as somebody changing their mind, rather than merely holding a view.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub enum BeliefTrend {
    Hardening,
    #[default]
    Steady,
    Softening,
}

impl BeliefTrend {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Hardening => "hardening",
            Self::Steady => "steady",
            Self::Softening => "softening",
        }
    }
}

/// One thing that happened, retained as the grounds for a belief.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct BeliefEvidence {
    pub tick: u64,
    pub perception: ClientPerception,
}

/// What one resident has come to think of another, and why.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct Belief {
    pub about: SimId,
    pub topic: BeliefTopic,
    /// Why it is held. Retained rather than collapsed into the number, so a
    /// belief can always say what it is grounded in.
    pub evidence: Vec<BeliefEvidence>,
    pub confidence: u8,
    pub trend: BeliefTrend,
    /// Whether the label is currently applied. Held rather than recomputed,
    /// because hysteresis depends on what it was a moment ago.
    pub labelled: bool,
}

/// The named dimensions a relationship is scored across. A single opinion
/// number would collapse distinctions the setting depends on — being respected
/// and disliked at the same time is ordinary here.
#[derive(
    Clone, Copy, Debug, serde::Deserialize, Eq, Ord, PartialEq, PartialOrd, serde::Serialize,
)]
pub enum RelationshipDimension {
    Affection,
    Trust,
    Respect,
    Comfort,
    Attraction,
    Obligation,
    Grievance,
    Familiarity,
}

impl RelationshipDimension {
    /// The player-facing name of the dimension.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Affection => "affection",
            Self::Trust => "trust",
            Self::Respect => "respect",
            Self::Comfort => "comfort",
            Self::Attraction => "attraction",
            Self::Obligation => "obligation",
            Self::Grievance => "grievance",
            Self::Familiarity => "familiarity",
        }
    }
}
