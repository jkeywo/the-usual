use serde::Serialize;

use crate::*;

/// Immutable outcome emitted by the authoritative simulation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct WorldEvent {
    pub tick: u64,
    pub kind: WorldEventKind,
}

/// Semantic event kinds available in the initial runner.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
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
    ToiletNeedRecovered {
        resident: SimId,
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
    /// A committed resident reached the pub for the quiz.
    QuizArrived {
        resident: SimId,
    },
}

/// A resident's presentation-safe subjective take on a witnessed social
/// moment. Distinct roles produce distinct perceptions of the same event.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClientPerception {
    TookPargeterSeat,
    WitnessedPargeterSeat,
}

/// A fact the household has come to know. The player only ever sees household
/// knowledge, never omniscient world state.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum HouseholdKnowledge {
    PargeterSeatCustom,
}
