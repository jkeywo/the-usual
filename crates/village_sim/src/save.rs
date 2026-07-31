//! Saving and restoring a village mid-evening.
//!
//! The record is a `vellum_save::Progress` — the fleet's versioned,
//! self-hashed, migrating RON envelope — carrying runtime state only.
//! Authored content is *not* stored: it is reloaded from `assets/content` and
//! guarded by a digest, so a save taken against a different cottage refuses
//! rather than restoring residents into walls.
//!
//! Determinism costs less here than it usually would. `keyed_draw` is a pure
//! function of seed, tick, event and purpose, so there is no random-number
//! cursor to persist and no way to restore one wrongly.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};
use vellum_save::Progress;

use crate::*;

/// A resident as stored: who they are and where they were standing. The ECS
/// entity behind them is an implementation detail and is rebuilt on load.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SavedResident {
    pub id: SimId,
    pub definition_id: DefinitionId,
    pub position: TilePosition,
}

/// One person's standing towards another, flattened for storage. Maps keyed by
/// a tuple do not survive RON's map syntax cleanly, so the directional keys are
/// stored beside their entries.
type SavedRelationship = (SimId, SimId, Vec<(RelationshipDimension, i16)>);

/// Everything about a village that is not authored content.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CottageSave {
    /// A fingerprint of the authored content this was played against. Compared
    /// on load, because SimIds and DefinitionIds in here only mean anything
    /// against the content that produced them.
    pub(crate) content_digest: u64,
    pub(crate) seed: u64,
    pub(crate) tick: u64,
    pub(crate) start_minute_of_day: u32,
    pub(crate) next_sim_id: u64,
    pub(crate) residents: Vec<SavedResident>,

    pub(crate) fired_invitations: BTreeSet<usize>,
    pub(crate) calling_neighbours: BTreeSet<usize>,
    pub(crate) commitments: BTreeMap<SimId, QuizCommitment>,
    pub(crate) outsiders: BTreeSet<SimId>,
    pub(crate) person_interactables: BTreeMap<SimId, DefinitionId>,

    pub(crate) moments: BTreeMap<SimId, Moment>,
    pub(crate) traits: BTreeMap<SimId, Vec<PersonTrait>>,
    pub(crate) memories: BTreeMap<SimId, Vec<Memory>>,
    pub(crate) relationships: Vec<SavedRelationship>,
    pub(crate) beliefs: Vec<(SimId, SimId, BeliefTopic, Belief)>,
    pub(crate) household_knowledge: BTreeSet<HouseholdKnowledge>,

    pub(crate) occupancy: Vec<(TilePosition, SimId)>,
    pub(crate) portal_occupancy: BTreeMap<DefinitionId, SimId>,
    pub(crate) go_to: BTreeMap<SimId, GoToState>,
    pub(crate) use_requests: Vec<UseRequest>,
    pub(crate) active_object_uses: BTreeMap<SimId, ActiveObjectUse>,
    pub(crate) needs: Vec<(SimId, NeedKind, NeedState)>,
    /// The plan each resident is working through, frames and all, so a save
    /// taken mid-errand resumes the errand rather than restarting it.
    pub(crate) active_plans: BTreeMap<SimId, ActivePlan>,
    /// Cupboards run down, so what is left in them is state and travels with
    /// the save. Without it a restored village cooks from a full larder.
    pub(crate) stocks: Vec<(DefinitionId, Vec<(DefinitionId, u8)>)>,
    pub(crate) carrying: BTreeMap<SimId, DefinitionId>,
    pub(crate) cooking_quality: BTreeMap<SimId, u8>,
    /// How each village situation is going, and what the household have read
    /// of it. Both are state: an initiative half-argued is exactly the sort of
    /// thing a save taken mid-evening has to preserve.
    pub(crate) initiatives: BTreeMap<DefinitionId, InitiativeState>,
    pub(crate) read_notices: BTreeSet<DefinitionId>,
    pub(crate) started_coordinators: BTreeSet<DefinitionId>,
    pub(crate) role_assignments: BTreeMap<SimId, DefinitionId>,
    pub(crate) urgent_intentions: BTreeSet<SimId>,

    pub(crate) player_tasks: BTreeMap<PlayerTaskId, PlayerTaskState>,
    pub(crate) player_task_queue: BTreeMap<SimId, Vec<QueuedPlayerTask>>,
    pub(crate) object_slot_claims: Vec<(DefinitionId, DefinitionId, SimId)>,
    pub(crate) capability_claims: Vec<(SimId, Capability, DefinitionId)>,

    pub(crate) pending_events: Vec<WorldEvent>,
    pub(crate) ingested_events: Vec<WorldEvent>,
    pub(crate) event_ledger: Vec<WorldEvent>,
}

impl Progress for CottageSave {
    /// Bumped by hand when a field is restructured or removed. The chain below
    /// is empty because there has only ever been one format; the seam exists
    /// now, while establishing it costs nothing.
    const FORMAT: u32 = 1;
}

/// Why a save would not restore into this build's content.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ContentMismatch {
    pub saved: u64,
    pub current: u64,
}

impl std::fmt::Display for ContentMismatch {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "this save was made against different village content \
             (recorded {:016x}, this build has {:016x})",
            self.saved, self.current
        )
    }
}

impl std::error::Error for ContentMismatch {}

/// A fingerprint of the authored content a save was played against.
#[must_use]
pub fn content_digest(content: &ScenarioContent) -> u64 {
    // Over the authored assets rather than the whole struct, so the digest
    // changes exactly when the village does.
    let parts = (
        &content.scenario,
        &content.people,
        &content.map,
        &content.objects,
        &content.conducts,
        &content.plans,
        &content.social_outcomes,
    );
    vellum_digest::digest_ron(&parts)
}

impl Simulation {
    /// Captures everything that is not authored content.
    #[must_use]
    pub fn save(&self) -> CottageSave {
        CottageSave {
            content_digest: self.content_digest,
            seed: self.seed,
            tick: self.tick,
            start_minute_of_day: self.start_minute_of_day,
            next_sim_id: self.next_sim_id,
            residents: self
                .residents
                .keys()
                .map(|id| SavedResident {
                    id: *id,
                    definition_id: self
                        .resident_definition_id(*id)
                        .expect("a listed resident has a definition"),
                    position: self
                        .resident_position(*id)
                        .expect("a listed resident has a position"),
                })
                .collect(),
            fired_invitations: self.fired_invitations.clone(),
            calling_neighbours: self.calling_neighbours.clone(),
            commitments: self.commitments.clone(),
            outsiders: self.outsiders.clone(),
            person_interactables: self.person_interactables.clone(),
            moments: self.moments.clone(),
            traits: self.traits.clone(),
            memories: self.memories.clone(),
            relationships: self
                .relationships
                .iter()
                .map(|((observer, subject), entries)| {
                    (
                        *observer,
                        *subject,
                        entries.iter().map(|(k, v)| (*k, *v)).collect(),
                    )
                })
                .collect(),
            beliefs: self
                .beliefs
                .iter()
                .map(|((holder, subject, topic), belief)| {
                    (*holder, *subject, *topic, belief.clone())
                })
                .collect(),
            household_knowledge: self.household_knowledge.clone(),
            occupancy: self.occupancy.iter().map(|(k, v)| (*k, *v)).collect(),
            portal_occupancy: self.portal_occupancy.clone(),
            go_to: self.go_to.clone(),
            use_requests: self.use_requests.clone(),
            active_object_uses: self.active_object_uses.clone(),
            needs: self
                .needs
                .iter()
                .map(|((resident, kind), state)| (*resident, *kind, state.clone()))
                .collect(),
            active_plans: self.active_plans.clone(),
            stocks: self
                .stocks
                .iter()
                .map(|(cupboard, held)| {
                    (
                        cupboard.clone(),
                        held.iter()
                            .map(|(item, count)| (item.clone(), *count))
                            .collect(),
                    )
                })
                .collect(),
            carrying: self.carrying.clone(),
            cooking_quality: self.cooking_quality.clone(),
            initiatives: self.initiatives.clone(),
            read_notices: self.read_notices.clone(),
            started_coordinators: self.started_coordinators.clone(),
            role_assignments: self.role_assignments.clone(),
            urgent_intentions: self.urgent_intentions.clone(),
            player_tasks: self.player_tasks.clone(),
            player_task_queue: self
                .player_task_queue
                .iter()
                .map(|(resident, queue)| (*resident, queue.iter().cloned().collect()))
                .collect(),
            object_slot_claims: self
                .object_slot_claims
                .iter()
                .map(|((object, slot), claimant)| (object.clone(), slot.clone(), *claimant))
                .collect(),
            capability_claims: self
                .capability_claims
                .iter()
                .map(|((resident, capability), object)| (*resident, *capability, object.clone()))
                .collect(),
            pending_events: self.pending_events.clone(),
            ingested_events: self.ingested_events.clone(),
            event_ledger: self.event_ledger.clone(),
        }
    }

    /// Rebuilds a village from authored content plus a save. The content is
    /// loaded fresh rather than restored, so a save is only ever a record of
    /// what happened, never a copy of the village it happened in.
    pub fn restore(content: ScenarioContent, save: CottageSave) -> Result<Self, RestoreError> {
        let current = content_digest(&content);
        if current != save.content_digest {
            return Err(RestoreError::Content(ContentMismatch {
                saved: save.content_digest,
                current,
            }));
        }
        // Building through `from_content` first means a restored village is
        // assembled by exactly the path a fresh one is, so content validation
        // still runs and no field is quietly left at its default.
        let mut simulation = Self::from_content(content).map_err(RestoreError::Content_)?;

        // Replace the freshly spawned roster with the saved one.
        simulation.world = bevy_ecs::world::World::new();
        simulation.residents.clear();
        simulation.occupancy.clear();
        for resident in &save.residents {
            let definition = simulation
                .definitions
                .get(&resident.definition_id)
                .ok_or_else(|| RestoreError::UnknownPerson(resident.definition_id.clone()))?;
            let entity = simulation
                .world
                .spawn(Resident {
                    definition_id: definition.id.clone(),
                    display_name: definition.display_name.clone(),
                })
                .insert(Position(resident.position))
                .id();
            simulation.residents.insert(resident.id, entity);
        }

        simulation.seed = save.seed;
        simulation.tick = save.tick;
        simulation.start_minute_of_day = save.start_minute_of_day;
        simulation.next_sim_id = save.next_sim_id;
        simulation.fired_invitations = save.fired_invitations;
        simulation.calling_neighbours = save.calling_neighbours;
        simulation.commitments = save.commitments;
        simulation.outsiders = save.outsiders;
        simulation.person_interactables = save.person_interactables;
        simulation.moments = save.moments;
        simulation.traits = save.traits;
        simulation.memories = save.memories;
        simulation.relationships = save
            .relationships
            .into_iter()
            .map(|(observer, subject, entries)| {
                ((observer, subject), entries.into_iter().collect())
            })
            .collect();
        simulation.beliefs = save
            .beliefs
            .into_iter()
            .map(|(holder, subject, topic, belief)| ((holder, subject, topic), belief))
            .collect();
        simulation.household_knowledge = save.household_knowledge;
        simulation.occupancy = save.occupancy.into_iter().collect();
        simulation.portal_occupancy = save.portal_occupancy;
        simulation.go_to = save.go_to;
        simulation.use_requests = save.use_requests;
        simulation.active_object_uses = save.active_object_uses;
        simulation.needs = save
            .needs
            .into_iter()
            .map(|(resident, kind, state)| ((resident, kind), state))
            .collect();
        simulation.active_plans = save.active_plans;
        simulation.stocks = save
            .stocks
            .into_iter()
            .map(|(cupboard, held)| (cupboard, held.into_iter().collect()))
            .collect();
        simulation.carrying = save.carrying;
        simulation.cooking_quality = save.cooking_quality;
        simulation.initiatives = save.initiatives;
        simulation.read_notices = save.read_notices;
        simulation.started_coordinators = save.started_coordinators;
        simulation.role_assignments = save.role_assignments;
        // The board reflects whatever stage each initiative is now at.
        simulation.refresh_notices();
        simulation.urgent_intentions = save.urgent_intentions;
        simulation.player_tasks = save.player_tasks;
        simulation.player_task_queue = save
            .player_task_queue
            .into_iter()
            .map(|(resident, queue)| (resident, VecDeque::from(queue)))
            .collect();
        simulation.object_slot_claims = save
            .object_slot_claims
            .into_iter()
            .map(|(object, slot, claimant)| ((object, slot), claimant))
            .collect();
        simulation.capability_claims = save
            .capability_claims
            .into_iter()
            .map(|(resident, capability, object)| ((resident, capability), object))
            .collect();
        simulation.pending_events = save.pending_events;
        simulation.ingested_events = save.ingested_events;
        simulation.event_ledger = save.event_ledger;
        // A person interactable's stored tile belongs to the roster, not the
        // save, so bring the object entries back into step with where people
        // actually are.
        simulation.sync_person_interactables();
        Ok(simulation)
    }
}

/// Why a village would not come back.
#[derive(Debug, thiserror::Error)]
pub enum RestoreError {
    #[error("{0}")]
    Content(ContentMismatch),
    #[error(transparent)]
    Content_(ContentError),
    #[error("the save names a person this content does not define: {0:?}")]
    UnknownPerson(DefinitionId),
}
