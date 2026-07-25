use serde::{Deserialize, Serialize};

/// A readable authored identifier, such as `person.newcomer_a`.
#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct DefinitionId(pub String);

impl DefinitionId {
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }
}

/// A stable, monotonic identifier for a spawned simulation instance.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct SimId(pub u64);

/// A caller-stable identifier for an order in the player's household queue.
///
/// The client chooses this value before submitting a command, so later
/// cancellation does not depend on an implementation-private ECS entity.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct PlayerTaskId(pub u64);
