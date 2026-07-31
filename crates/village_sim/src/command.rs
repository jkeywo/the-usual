use serde::Serialize;

use crate::*;

/// A typed order submitted by the presentation client. Commands enter the
/// authoritative inbox immediately but are only validated during the next
/// tick's ingest phase.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub enum PlayerCommand {
    QueueGoTo {
        task: PlayerTaskId,
        resident: SimId,
        destination: TilePosition,
        priority: i32,
    },
    QueueUseObject {
        task: PlayerTaskId,
        resident: SimId,
        object: DefinitionId,
        affordance: DefinitionId,
        priority: i32,
    },
    CancelPlayerTask {
        task: PlayerTaskId,
    },
}

impl PlayerCommand {
    #[must_use]
    pub fn task(&self) -> PlayerTaskId {
        match self {
            Self::QueueGoTo { task, .. }
            | Self::QueueUseObject { task, .. }
            | Self::CancelPlayerTask { task } => *task,
        }
    }
}

/// Why a next-tick player command receipt was rejected.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, Serialize)]
pub enum PlayerCommandRejection {
    DuplicateTask,
    InvalidMoveTarget,
    InvalidUseTarget,
    ResidentBusy,
    UnknownResident,
    UnknownTask,
    TaskNotCancellable,
}
