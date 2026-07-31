use bevy_ecs::component::Component;

use crate::*;

/// The resident component retained on the authoritative ECS world.
#[derive(Component, Debug)]
pub(crate) struct Resident {
    pub(crate) definition_id: DefinitionId,
    pub(crate) display_name: String,
}

#[derive(Component, Debug)]
pub(crate) struct Position(pub(crate) TilePosition);

/// The arbitration band an action competes in. Bands change effective
/// priority only; the deterministic tie-break (priority, request age, SimId)
/// is unchanged. `Mandatory` is reserved for accident consequences and is not
/// yet produced by any system.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub(crate) enum ActionBand {
    Autonomous,
    Player,
    Urgent,
    // Reserved for accident consequences that interrupt everything; no system
    // produces it yet.
    #[allow(dead_code)]
    Mandatory,
}

impl ActionBand {
    /// The band's contribution to effective priority. Higher bands dominate
    /// any fine priority difference within a lower band.
    fn base(self) -> i32 {
        match self {
            Self::Autonomous => 0,
            Self::Player => 1_000,
            Self::Urgent => 2_000,
            Self::Mandatory => 3_000,
        }
    }
}

/// One durable order held in a resident's player task queue. Only the queue
/// head is dispatched into the execution engine at a time.
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub(crate) struct QueuedPlayerTask {
    pub(crate) task: PlayerTaskId,
    pub(crate) order: QueuedOrder,
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub(crate) enum QueuedOrder {
    GoTo {
        destination: TilePosition,
        priority: i32,
    },
    UseObject {
        object: DefinitionId,
        affordance: DefinitionId,
        priority: i32,
    },
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub(crate) struct GoToState {
    pub(crate) destination: TilePosition,
    pub(crate) path: Vec<TilePosition>,
    pub(crate) next_step: usize,
    pub(crate) traversal: Option<PortalTraversal>,
    pub(crate) priority: i32,
    pub(crate) band: ActionBand,
    pub(crate) request_age: u64,
    pub(crate) player_task: Option<PlayerTaskId>,
    /// Whether this walk is the approach leg of a use order rather than the
    /// order itself. Arriving does not finish the player task, because the
    /// resident has only reached the fixture they were told to use.
    pub(crate) approach: bool,
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub(crate) struct PortalTraversal {
    pub(crate) portal: DefinitionId,
    pub(crate) destination: TilePosition,
    pub(crate) ticks_remaining: u8,
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub(crate) struct UseRequest {
    pub(crate) resident: SimId,
    pub(crate) object: DefinitionId,
    pub(crate) affordance: DefinitionId,
    pub(crate) priority: i32,
    pub(crate) band: ActionBand,
    pub(crate) request_age: u64,
    pub(crate) player_task: Option<PlayerTaskId>,
}

/// One live claim to enter a tile this tick. Movement makes the same
/// deterministic arbitration promise as smart-object slots.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MovementClaim {
    pub(crate) resident: SimId,
    pub(crate) target: TilePosition,
    pub(crate) priority: i32,
    pub(crate) band: ActionBand,
    pub(crate) request_age: u64,
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub(crate) struct ActiveObjectUse {
    pub(crate) object: DefinitionId,
    pub(crate) affordance: DefinitionId,
    pub(crate) slot: DefinitionId,
    pub(crate) capability: Capability,
    pub(crate) ticks_remaining: u8,
    pub(crate) player_task: Option<PlayerTaskId>,
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub(crate) struct ToiletNeedState {
    pub(crate) value: u8,
    pub(crate) decay_per_tick: u8,
    pub(crate) activate_at: u8,
    pub(crate) retain_above: u8,
    pub(crate) recovery: u8,
    pub(crate) urgent_at: u8,
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub(crate) struct ToiletPlan {
    pub(crate) object: DefinitionId,
    pub(crate) affordance: DefinitionId,
    pub(crate) priority: i32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub(crate) enum PlayerTaskState {
    Queued,
    Active,
    /// Preempted by an urgent need; the order stays at its resident's queue
    /// head and resumes once the need is satisfied.
    Paused,
    Completed,
    Cancelled,
}

pub(crate) fn compare_use_requests(left: &UseRequest, right: &UseRequest) -> std::cmp::Ordering {
    (right.band.base() + right.priority)
        .cmp(&(left.band.base() + left.priority))
        .then_with(|| left.request_age.cmp(&right.request_age))
        .then_with(|| left.resident.cmp(&right.resident))
}

pub(crate) fn compare_movement_claims(
    left: &MovementClaim,
    right: &MovementClaim,
) -> std::cmp::Ordering {
    (right.band.base() + right.priority)
        .cmp(&(left.band.base() + left.priority))
        .then_with(|| left.request_age.cmp(&right.request_age))
        .then_with(|| left.resident.cmp(&right.resident))
}
