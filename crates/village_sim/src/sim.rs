use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, BinaryHeap, VecDeque},
};

use bevy_ecs::{entity::Entity, world::World};

use crate::*;

/// A deterministic, fixed-tick authoritative simulation.
pub struct Simulation {
    pub(crate) world: World,
    pub(crate) seed: u64,
    pub(crate) tick: u64,
    pub(crate) start_minute_of_day: u32,
    pub(crate) invitations: Vec<InvitationDefinition>,
    pub(crate) fired_invitations: BTreeSet<usize>,
    pub(crate) commitments: BTreeMap<SimId, QuizCommitment>,
    pub(crate) perceptions: BTreeMap<SimId, ClientPerception>,
    pub(crate) household_knowledge: BTreeSet<HouseholdKnowledge>,
    pub(crate) next_sim_id: u64,
    pub(crate) residents: BTreeMap<SimId, Entity>,
    pub(crate) map: MapAsset,
    pub(crate) objects: BTreeMap<DefinitionId, SmartObjectDefinition>,
    pub(crate) occupancy: BTreeMap<TilePosition, SimId>,
    pub(crate) portal_occupancy: BTreeMap<DefinitionId, SimId>,
    pub(crate) go_to: BTreeMap<SimId, GoToState>,
    pub(crate) use_requests: Vec<UseRequest>,
    pub(crate) active_object_uses: BTreeMap<SimId, ActiveObjectUse>,
    pub(crate) toilet_needs: BTreeMap<SimId, ToiletNeedState>,
    pub(crate) autonomous_toilet_plans: BTreeMap<SimId, ToiletPlan>,
    pub(crate) autonomous_toilet_intentions: BTreeSet<SimId>,
    pub(crate) urgent_toilet_intentions: BTreeSet<SimId>,
    pub(crate) player_command_inbox: Vec<PlayerCommand>,
    pub(crate) player_tasks: BTreeMap<PlayerTaskId, PlayerTaskState>,
    pub(crate) player_task_queue: BTreeMap<SimId, VecDeque<QueuedPlayerTask>>,
    pub(crate) object_slot_claims: BTreeMap<(DefinitionId, DefinitionId), SimId>,
    pub(crate) capability_claims: BTreeMap<(SimId, Capability), DefinitionId>,
    pub(crate) pending_events: Vec<WorldEvent>,
    pub(crate) ingested_events: Vec<WorldEvent>,
    pub(crate) event_ledger: Vec<WorldEvent>,
}

/// The small, immutable read model consumed by the Cottage client.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CottageSnapshot {
    pub tick: u64,
    pub time_of_day: TimeOfDay,
    /// Whether the household has learned the corner-seat custom. This is the
    /// visible knowledge result of the witnessed pub moment.
    pub household_knows_pargeter_custom: bool,
    pub floors: Vec<FloorDefinition>,
    pub objects: Vec<SmartObjectDefinition>,
    pub residents: Vec<ClientResidentSnapshot>,
}

/// A resident's presentation-safe state. ECS entity IDs remain private.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClientResidentSnapshot {
    pub id: SimId,
    pub definition_id: DefinitionId,
    pub display_name: String,
    pub position: TilePosition,
    /// The current authoritative scalar need, when the resident owns one.
    pub toilet_need: Option<u8>,
    /// The autonomous intention currently selected by the simulation.
    pub autonomous_intention: Option<ClientIntention>,
    /// The resident's ordered player task queue, head first. Each entry is
    /// individually cancellable by its stable id.
    pub player_tasks: Vec<ClientPlayerTaskSnapshot>,
    /// The resident's most recent subjective social perception, if any.
    pub recent_perception: Option<ClientPerception>,
    /// Whether the resident holds an accepted, not-yet-fulfilled commitment to
    /// attend the pub quiz.
    pub attending_quiz: bool,
}

/// Presentation-safe names for the narrow set of autonomous intentions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClientIntention {
    Toilet,
}

/// Presentation-safe state of player work that is still in progress.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClientPlayerTaskSnapshot {
    pub id: PlayerTaskId,
    pub state: ClientPlayerTaskState,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClientPlayerTaskState {
    Queued,
    Active,
    Paused,
}

impl Simulation {
    /// Creates a simulation from validated scenario content.
    pub fn from_content(content: ScenarioContent) -> Result<Self, ContentError> {
        let definitions = content
            .people
            .people
            .into_iter()
            .map(|person| (person.id.clone(), person))
            .collect::<BTreeMap<_, _>>();

        if content.scenario.map != content.map.id {
            return Err(ContentError::WrongMap {
                expected: content.scenario.map,
                actual: content.map.id,
            });
        }

        let objects = content
            .objects
            .objects
            .into_iter()
            .map(|object| (object.id.clone(), object))
            .collect::<BTreeMap<_, _>>();
        for object_id in &content.scenario.objects {
            if !objects.contains_key(object_id) {
                return Err(ContentError::MissingObject(object_id.clone()));
            }
        }

        let conducts = content
            .conducts
            .into_iter()
            .map(|conduct| (conduct.id.clone(), conduct))
            .collect::<BTreeMap<_, _>>();
        let plans = content
            .plans
            .into_iter()
            .map(|plan| (plan.id.clone(), plan))
            .collect::<BTreeMap<_, _>>();

        let mut simulation = Self {
            world: World::new(),
            seed: content.scenario.seed,
            tick: 0,
            start_minute_of_day: content.scenario.start_time_of_day.minute_of_day(),
            invitations: content.scenario.invitations,
            fired_invitations: BTreeSet::new(),
            commitments: BTreeMap::new(),
            perceptions: BTreeMap::new(),
            household_knowledge: BTreeSet::new(),
            next_sim_id: 1,
            residents: BTreeMap::new(),
            map: content.map,
            objects,
            occupancy: BTreeMap::new(),
            portal_occupancy: BTreeMap::new(),
            go_to: BTreeMap::new(),
            use_requests: Vec::new(),
            active_object_uses: BTreeMap::new(),
            toilet_needs: BTreeMap::new(),
            autonomous_toilet_plans: BTreeMap::new(),
            autonomous_toilet_intentions: BTreeSet::new(),
            urgent_toilet_intentions: BTreeSet::new(),
            player_command_inbox: Vec::new(),
            player_tasks: BTreeMap::new(),
            player_task_queue: BTreeMap::new(),
            object_slot_claims: BTreeMap::new(),
            capability_claims: BTreeMap::new(),
            pending_events: Vec::new(),
            ingested_events: Vec::new(),
            event_ledger: Vec::new(),
        };

        for definition_id in content.scenario.people {
            let person = definitions
                .get(&definition_id)
                .ok_or_else(|| ContentError::MissingPerson(definition_id.clone()))?;
            let placement = content
                .scenario
                .placements
                .iter()
                .find(|placement| placement.person == definition_id)
                .ok_or_else(|| ContentError::MissingPlacement(definition_id.clone()))?;
            if !simulation.is_walkable(placement.position) {
                return Err(ContentError::InvalidPlacement {
                    person: definition_id,
                    position: placement.position,
                });
            }
            if let Some(occupied_by) = simulation.occupancy.get(&placement.position) {
                let occupied_by = simulation.residents[occupied_by];
                let occupied_by = simulation
                    .world
                    .get::<Resident>(occupied_by)
                    .expect("resident index always points into the ECS world")
                    .definition_id
                    .clone();
                return Err(ContentError::DuplicatePlacement {
                    person: definition_id,
                    occupied_by,
                    position: placement.position,
                });
            }
            let sim_id = simulation.spawn_resident(person, placement.position);
            if let Some(need) = person
                .needs
                .iter()
                .find(|need| need.kind == NeedKind::Toilet)
            {
                let plan =
                    resolve_human_toilet_plan(person, &conducts, &plans, &simulation.objects)?;
                simulation.toilet_needs.insert(
                    sim_id,
                    ToiletNeedState {
                        value: need.initial,
                        decay_per_tick: need.decay_per_tick,
                        activate_at: need.activate_at,
                        retain_above: need.retain_above,
                        recovery: need.recovery,
                        urgent_at: need.urgent_at,
                    },
                );
                simulation.autonomous_toilet_plans.insert(sim_id, plan);
            }
        }

        Ok(simulation)
    }

    fn spawn_resident(&mut self, person: &PersonDefinition, position: TilePosition) -> SimId {
        let sim_id = SimId(self.next_sim_id);
        self.next_sim_id += 1;
        let entity = self
            .world
            .spawn(Resident {
                definition_id: person.id.clone(),
                display_name: person.display_name.clone(),
            })
            .insert(Position(position))
            .id();
        self.residents.insert(sim_id, entity);
        self.occupancy.insert(position, sim_id);
        sim_id
    }

    #[must_use]
    pub fn seed(&self) -> u64 {
        self.seed
    }

    #[must_use]
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// The deterministic in-world time of day, derived from the tick and the
    /// scenario's authored starting time.
    #[must_use]
    pub fn time_of_day(&self) -> TimeOfDay {
        let elapsed_minutes = self.tick / TICKS_PER_IN_WORLD_MINUTE;
        let minute_of_day =
            (u64::from(self.start_minute_of_day) + elapsed_minutes) % u64::from(MINUTES_PER_DAY);
        TimeOfDay::from_minute_of_day(minute_of_day as u32)
    }

    /// Returns residents in stable `SimId` order, keeping Bevy entity IDs
    /// private to the implementation.
    #[must_use]
    pub fn residents(&self) -> Vec<(SimId, DefinitionId)> {
        self.residents
            .iter()
            .map(|(sim_id, entity)| {
                let resident = self
                    .world
                    .get::<Resident>(*entity)
                    .expect("resident index always points into the ECS world");
                (*sim_id, resident.definition_id.clone())
            })
            .collect()
    }

    /// Events available to systems during the current tick's ingest phase.
    #[must_use]
    pub fn ingested_events(&self) -> &[WorldEvent] {
        &self.ingested_events
    }

    /// The complete immutable event ledger, in publication order.
    #[must_use]
    pub fn event_ledger(&self) -> &[WorldEvent] {
        &self.event_ledger
    }

    /// Returns a resident's authoritative tile position.
    #[must_use]
    pub fn resident_position(&self, resident: SimId) -> Option<TilePosition> {
        self.residents.get(&resident).and_then(|entity| {
            self.world
                .get::<Position>(*entity)
                .map(|position| position.0)
        })
    }

    /// Projects only authored, presentation-safe Cottage data for a client.
    #[must_use]
    pub fn cottage_snapshot(&self) -> CottageSnapshot {
        let residents = self
            .residents
            .iter()
            .map(|(id, entity)| {
                let resident = self
                    .world
                    .get::<Resident>(*entity)
                    .expect("resident index always points into the ECS world");
                let position = self
                    .world
                    .get::<Position>(*entity)
                    .expect("resident always has a position")
                    .0;
                let player_tasks = self.client_player_tasks(*id);
                ClientResidentSnapshot {
                    id: *id,
                    definition_id: resident.definition_id.clone(),
                    display_name: resident.display_name.clone(),
                    position,
                    toilet_need: self.toilet_need(*id),
                    autonomous_intention: self
                        .has_autonomous_toilet_intention(*id)
                        .then_some(ClientIntention::Toilet),
                    player_tasks,
                    recent_perception: self.perceptions.get(id).copied(),
                    attending_quiz: self.commitments.contains_key(id),
                }
            })
            .collect();
        CottageSnapshot {
            tick: self.tick,
            time_of_day: self.time_of_day(),
            household_knows_pargeter_custom: self
                .household_knowledge
                .contains(&HouseholdKnowledge::PargeterSeatCustom),
            floors: self.map.floors.clone(),
            objects: self.objects.values().cloned().collect(),
            residents,
        }
    }

    /// Projects a resident's player task queue, head first, as presentation
    /// state. The durable order is the queue itself; execution engine maps are
    /// only consulted for each task's live Queued/Active/Paused state.
    fn client_player_tasks(&self, resident: SimId) -> Vec<ClientPlayerTaskSnapshot> {
        let Some(queue) = self.player_task_queue.get(&resident) else {
            return Vec::new();
        };
        queue
            .iter()
            .filter_map(|queued| {
                let state = match self.player_tasks.get(&queued.task)? {
                    PlayerTaskState::Queued => ClientPlayerTaskState::Queued,
                    PlayerTaskState::Active => ClientPlayerTaskState::Active,
                    PlayerTaskState::Paused => ClientPlayerTaskState::Paused,
                    PlayerTaskState::Completed | PlayerTaskState::Cancelled => return None,
                };
                Some(ClientPlayerTaskSnapshot {
                    id: queued.task,
                    state,
                })
            })
            .collect()
    }

    /// Starts a narrow navigation task. It plans immediately but claims no
    /// future tiles or portals; each next step is resolved against live state.
    pub fn begin_go_to(&mut self, resident: SimId, destination: TilePosition) -> bool {
        self.begin_go_to_with_priority(resident, destination, 0)
    }

    /// Starts navigation with an explicit claim priority. When multiple
    /// residents approach the same live tile in one tick, higher priority,
    /// then the older request, then lower `SimId` gets the tile.
    pub fn begin_go_to_with_priority(
        &mut self,
        resident: SimId,
        destination: TilePosition,
        priority: i32,
    ) -> bool {
        self.begin_go_to_banded(resident, destination, priority, ActionBand::Player, None)
    }

    pub(crate) fn begin_go_to_banded(
        &mut self,
        resident: SimId,
        destination: TilePosition,
        priority: i32,
        band: ActionBand,
        player_task: Option<PlayerTaskId>,
    ) -> bool {
        let Some(origin) = self.resident_position(resident) else {
            return false;
        };
        let path = self.find_path(origin, destination).unwrap_or_default();
        self.go_to.insert(
            resident,
            GoToState {
                destination,
                path,
                next_step: 1,
                traversal: None,
                priority,
                band,
                request_age: self.tick,
                player_task,
            },
        );
        true
    }

    /// Requests an object affordance. Requests are deliberately claim-free:
    /// slots and capabilities are acquired only during the execution phase of
    /// a later tick.
    pub fn begin_use_object(
        &mut self,
        resident: SimId,
        object: &DefinitionId,
        affordance: &DefinitionId,
        priority: i32,
    ) -> bool {
        self.begin_use_object_banded(
            resident,
            object,
            affordance,
            priority,
            ActionBand::Player,
            None,
        )
    }

    pub(crate) fn begin_use_object_banded(
        &mut self,
        resident: SimId,
        object: &DefinitionId,
        affordance: &DefinitionId,
        priority: i32,
        band: ActionBand,
        player_task: Option<PlayerTaskId>,
    ) -> bool {
        if !self.residents.contains_key(&resident)
            || self.active_object_uses.contains_key(&resident)
            || self
                .use_requests
                .iter()
                .any(|request| request.resident == resident)
        {
            return false;
        }
        let Some(object_definition) = self.objects.get(object) else {
            return false;
        };
        if !object_definition
            .affordances
            .iter()
            .any(|candidate| candidate.id == *affordance)
        {
            return false;
        }
        self.use_requests.push(UseRequest {
            resident,
            object: object.clone(),
            affordance: affordance.clone(),
            priority,
            band,
            request_age: self.tick,
            player_task,
        });
        true
    }

    /// Places a typed player order into the inbox for validation during the
    /// next tick. Submission itself never grants object or capability claims.
    pub fn submit_player_command(&mut self, command: PlayerCommand) {
        self.player_command_inbox.push(command);
    }

    /// Returns the resident currently executing in a named smart-object slot.
    #[must_use]
    pub fn object_slot_claimant(
        &self,
        object: &DefinitionId,
        slot: &DefinitionId,
    ) -> Option<SimId> {
        self.object_slot_claims
            .get(&(object.clone(), slot.clone()))
            .copied()
    }

    /// Returns whether an executing primitive currently claims a capability.
    #[must_use]
    pub fn capability_claimant(
        &self,
        resident: SimId,
        capability: Capability,
    ) -> Option<DefinitionId> {
        self.capability_claims.get(&(resident, capability)).cloned()
    }

    /// Returns the bounded Toilet need value, where higher means more urgent.
    #[must_use]
    pub fn toilet_need(&self, resident: SimId) -> Option<u8> {
        self.toilet_needs.get(&resident).map(|need| need.value)
    }

    /// Test and debug support for setting the narrow first autonomous need.
    pub fn set_toilet_need(&mut self, resident: SimId, value: u8) -> bool {
        let Some(need) = self.toilet_needs.get_mut(&resident) else {
            return false;
        };
        need.value = value;
        true
    }

    #[must_use]
    pub fn has_autonomous_toilet_intention(&self, resident: SimId) -> bool {
        self.autonomous_toilet_intentions.contains(&resident)
    }

    /// Consumes exactly one deterministic 250 ms simulation tick.
    ///
    /// Events published by a preceding tick first become observable here;
    /// this tick's own event is deferred until the next call.
    pub fn advance_tick(&mut self) {
        self.ingested_events = std::mem::take(&mut self.pending_events);
        self.tick += 1;

        self.ingest_player_commands();
        self.fire_due_invitations();
        self.update_toilet_needs();
        self.choose_autonomous_toilet_plans();
        self.pursue_commitments();
        self.dispatch_player_queues();
        self.tick_go_to();
        self.tick_object_uses();

        let event = WorldEvent {
            tick: self.tick,
            kind: WorldEventKind::TickCompleted {
                keyed_marker: keyed_draw(self.seed, self.tick, self.tick, 0),
            },
        };
        self.event_ledger.push(event.clone());
        self.pending_events.push(event);
    }

    fn update_toilet_needs(&mut self) {
        for need in self.toilet_needs.values_mut() {
            need.value = need.value.saturating_add(need.decay_per_tick);
        }
    }

    fn choose_autonomous_toilet_plans(&mut self) {
        let residents = self.toilet_needs.keys().copied().collect::<Vec<_>>();
        for resident in residents {
            let need = self
                .toilet_needs
                .get(&resident)
                .expect("resident was collected from toilet needs");
            let (value, activate_at, retain_above, urgent_at) = (
                need.value,
                need.activate_at,
                need.retain_above,
                need.urgent_at,
            );

            let selected = self.autonomous_toilet_intentions.contains(&resident);
            if selected && value <= retain_above {
                self.autonomous_toilet_intentions.remove(&resident);
                self.urgent_toilet_intentions.remove(&resident);
                continue;
            }
            if !selected && value < activate_at {
                continue;
            }
            self.autonomous_toilet_intentions.insert(resident);

            // Escalate to, or relax from, the Urgent band using the same
            // hysteresis the intention itself uses to remain selected.
            if value >= urgent_at {
                self.urgent_toilet_intentions.insert(resident);
            } else if value <= retain_above {
                self.urgent_toilet_intentions.remove(&resident);
            }
            let urgent = self.urgent_toilet_intentions.contains(&resident);

            let plan = self
                .autonomous_toilet_plans
                .get(&resident)
                .expect("every toilet need has a resolved conduct plan")
                .clone();

            if urgent {
                // Urgent overrides the player queue: pause whatever player order
                // holds the resident's slot (unless it is already the toilet),
                // then drive the toilet plan in the Urgent band. The paused
                // order stays at its queue head and resumes on recovery.
                if !self.resident_engaged_with_toilet(resident, &plan) {
                    self.pause_player_head_for_urgent(resident);
                }
                self.drive_toilet_plan(resident, &plan, ActionBand::Urgent);
                continue;
            }

            // Non-urgent autonomy never preempts: it yields entirely to any
            // player queue, and to work already in flight for the resident.
            if self.resident_has_player_queue(resident)
                || !self.resident_execution_slot_free(resident)
            {
                continue;
            }
            self.drive_toilet_plan(resident, &plan, ActionBand::Autonomous);
        }
    }

    /// Drives the two-phase toilet plan in a given band: first physically
    /// reach the object tile, then enter the ordinary claim/use path.
    fn drive_toilet_plan(&mut self, resident: SimId, plan: &ToiletPlan, band: ActionBand) {
        let destination = self
            .objects
            .get(&plan.object)
            .expect("resolved toilet plan names a loaded object")
            .position;
        if self.resident_position(resident) != Some(destination) {
            if !self.go_to.contains_key(&resident) {
                let _ = self.begin_go_to_banded(resident, destination, plan.priority, band, None);
            }
            return;
        }
        if self.active_object_uses.contains_key(&resident)
            || self
                .use_requests
                .iter()
                .any(|request| request.resident == resident)
        {
            return;
        }
        let _ = self.begin_use_object_banded(
            resident,
            &plan.object,
            &plan.affordance,
            plan.priority,
            band,
            None,
        );
    }

    /// Whether the resident is already physically engaged with the toilet plan
    /// — walking to it, requesting it, or actively using it — so an urgent
    /// need need not preempt anything.
    fn resident_engaged_with_toilet(&self, resident: SimId, plan: &ToiletPlan) -> bool {
        let toilet_position = self.objects.get(&plan.object).map(|object| object.position);
        if let Some(state) = self.go_to.get(&resident)
            && Some(state.destination) == toilet_position
        {
            return true;
        }
        if let Some(active) = self.active_object_uses.get(&resident)
            && active.object == plan.object
            && active.affordance == plan.affordance
        {
            return true;
        }
        self.use_requests.iter().any(|request| {
            request.resident == resident
                && request.object == plan.object
                && request.affordance == plan.affordance
        })
    }

    /// Releases whatever dispatched player order holds the resident's execution
    /// slot at its safe boundary and marks it Paused, leaving it at the queue
    /// head to resume once the urgent need is satisfied.
    fn pause_player_head_for_urgent(&mut self, resident: SimId) {
        if let Some(task) = self
            .go_to
            .get(&resident)
            .and_then(|state| state.player_task)
        {
            self.go_to.remove(&resident);
            self.player_tasks.insert(task, PlayerTaskState::Paused);
            return;
        }
        if let Some(task) = self
            .active_object_uses
            .get(&resident)
            .and_then(|active| active.player_task)
        {
            let active = self
                .active_object_uses
                .remove(&resident)
                .expect("active object use was just observed");
            self.object_slot_claims
                .remove(&(active.object.clone(), active.slot.clone()));
            self.capability_claims
                .remove(&(resident, active.capability));
            self.player_tasks.insert(task, PlayerTaskState::Paused);
            return;
        }
        if let Some(index) = self
            .use_requests
            .iter()
            .position(|request| request.resident == resident && request.player_task.is_some())
        {
            let request = self.use_requests.remove(index);
            if let Some(task) = request.player_task {
                self.player_tasks.insert(task, PlayerTaskState::Paused);
            }
        }
    }

    fn resident_has_player_queue(&self, resident: SimId) -> bool {
        self.player_task_queue
            .get(&resident)
            .is_some_and(|queue| !queue.is_empty())
    }

    fn resident_execution_slot_free(&self, resident: SimId) -> bool {
        !self.go_to.contains_key(&resident)
            && !self.active_object_uses.contains_key(&resident)
            && !self
                .use_requests
                .iter()
                .any(|request| request.resident == resident)
    }

    fn is_task_dispatched(&self, resident: SimId, task: PlayerTaskId) -> bool {
        self.go_to
            .get(&resident)
            .and_then(|state| state.player_task)
            == Some(task)
            || self
                .active_object_uses
                .get(&resident)
                .and_then(|active| active.player_task)
                == Some(task)
            || self
                .use_requests
                .iter()
                .any(|request| request.player_task == Some(task))
    }

    /// Dispatches the head of each resident's player queue into the execution
    /// engine when the resident is free and not owned by an urgent need. Only
    /// one player task per resident executes at a time.
    fn dispatch_player_queues(&mut self) {
        let residents = self.player_task_queue.keys().copied().collect::<Vec<_>>();
        for resident in residents {
            if self.urgent_toilet_intentions.contains(&resident) {
                continue;
            }
            let Some(head) = self
                .player_task_queue
                .get(&resident)
                .and_then(|queue| queue.front())
                .cloned()
            else {
                continue;
            };
            if self.is_task_dispatched(resident, head.task)
                || !self.resident_execution_slot_free(resident)
            {
                continue;
            }
            match head.order {
                QueuedOrder::GoTo {
                    destination,
                    priority,
                } => {
                    if self.begin_go_to_banded(
                        resident,
                        destination,
                        priority,
                        ActionBand::Player,
                        Some(head.task),
                    ) {
                        self.player_tasks.insert(head.task, PlayerTaskState::Active);
                    }
                }
                QueuedOrder::UseToilet {
                    object,
                    affordance,
                    priority,
                } => {
                    if self.begin_use_object_banded(
                        resident,
                        &object,
                        &affordance,
                        priority,
                        ActionBand::Player,
                        Some(head.task),
                    ) {
                        self.player_tasks.insert(head.task, PlayerTaskState::Queued);
                    }
                }
            }
        }
    }

    fn locate_queued_task(&self, task: PlayerTaskId) -> Option<(SimId, QueuedOrder)> {
        self.player_task_queue.iter().find_map(|(resident, queue)| {
            queue
                .iter()
                .find(|queued| queued.task == task)
                .map(|queued| (*resident, queued.order.clone()))
        })
    }

    fn remove_task_from_queue(&mut self, resident: SimId, task: PlayerTaskId) {
        if let Some(queue) = self.player_task_queue.get_mut(&resident) {
            queue.retain(|queued| queued.task != task);
            if queue.is_empty() {
                self.player_task_queue.remove(&resident);
            }
        }
    }

    /// Records a player task's terminal state and drops it from its resident's
    /// queue so the next queued order can dispatch.
    fn finish_player_task(&mut self, resident: SimId, task: PlayerTaskId, state: PlayerTaskState) {
        self.player_tasks.insert(task, state);
        self.remove_task_from_queue(resident, task);
    }

    /// Emits each scheduled invitation exactly once, when the in-world clock
    /// first reaches its authored delivery time.
    fn fire_due_invitations(&mut self) {
        let now = self.time_of_day().minute_of_day();
        let due = self
            .invitations
            .iter()
            .enumerate()
            .filter(|(index, invitation)| {
                !self.fired_invitations.contains(index)
                    && now >= invitation.invite_at.minute_of_day()
            })
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        for index in due {
            self.fired_invitations.insert(index);
            let invitation = self.invitations[index].clone();
            let venue_tile = invitation.venue_tile;
            let event_at = invitation.event_at;
            self.emit(WorldEventKind::NeighbourInvitation {
                host: invitation.host,
                event_at,
            });
            self.record_invitation_commitments(venue_tile, event_at);
        }
    }

    /// Turns a delivered invitation into a per-resident commitment: each
    /// household member gains a pursuit toward a distinct tile at the venue,
    /// active from the event time.
    fn record_invitation_commitments(&mut self, venue_tile: TilePosition, event_at: TimeOfDay) {
        let residents = self.residents.keys().copied().collect::<Vec<_>>();
        for (index, resident) in residents.into_iter().enumerate() {
            let offset = TilePosition {
                x: venue_tile.x + index as i32,
                ..venue_tile
            };
            let destination = if self.is_walkable(offset) {
                offset
            } else {
                venue_tile
            };
            self.commitments.insert(
                resident,
                QuizCommitment {
                    destination,
                    active_from: event_at,
                },
            );
        }
    }

    /// Drives accepted commitments once their time arrives. A commitment is a
    /// normal autonomous pursuit in the Autonomous band: it yields to any
    /// player queue and to an active bodily need, and simply travels to the
    /// venue otherwise, announcing arrival once.
    fn pursue_commitments(&mut self) {
        let now = self.time_of_day();
        let committed = self.commitments.keys().copied().collect::<Vec<_>>();
        for resident in committed {
            let commitment = *self
                .commitments
                .get(&resident)
                .expect("resident was collected from commitments");
            if now < commitment.active_from {
                continue;
            }
            if self.resident_position(resident) == Some(commitment.destination) {
                self.commitments.remove(&resident);
                self.emit(WorldEventKind::QuizArrived { resident });
                continue;
            }
            if self.resident_has_player_queue(resident)
                || self.autonomous_toilet_intentions.contains(&resident)
                || !self.resident_execution_slot_free(resident)
            {
                continue;
            }
            let _ = self.begin_go_to_banded(
                resident,
                commitment.destination,
                0,
                ActionBand::Autonomous,
                None,
            );
        }
    }

    fn ingest_player_commands(&mut self) {
        let commands = std::mem::take(&mut self.player_command_inbox);
        for command in commands {
            match command {
                PlayerCommand::QueueGoTo {
                    task,
                    resident,
                    destination,
                    priority,
                } => self.ingest_queue_go_to(task, resident, destination, priority),
                PlayerCommand::QueueUseToilet {
                    task,
                    resident,
                    object,
                    affordance,
                    priority,
                } => self.ingest_queue_use_toilet(task, resident, object, affordance, priority),
                PlayerCommand::CancelPlayerTask { task } => self.ingest_cancel_player_task(task),
            }
        }
    }

    pub(crate) fn ingest_queue_go_to(
        &mut self,
        task: PlayerTaskId,
        resident: SimId,
        destination: TilePosition,
        priority: i32,
    ) {
        if self.player_tasks.contains_key(&task) {
            self.emit(WorldEventKind::PlayerCommandRejected {
                task,
                reason: PlayerCommandRejection::DuplicateTask,
            });
            return;
        }
        if !self.residents.contains_key(&resident) {
            self.emit(WorldEventKind::PlayerCommandRejected {
                task,
                reason: PlayerCommandRejection::UnknownResident,
            });
            return;
        }
        if !self.is_walkable(destination) {
            self.emit(WorldEventKind::PlayerCommandRejected {
                task,
                reason: PlayerCommandRejection::InvalidMoveTarget,
            });
            return;
        }
        // A second order no longer conflicts: it joins the resident's queue and
        // dispatches once earlier orders finish or are cancelled.
        self.player_tasks.insert(task, PlayerTaskState::Queued);
        self.player_task_queue
            .entry(resident)
            .or_default()
            .push_back(QueuedPlayerTask {
                task,
                order: QueuedOrder::GoTo {
                    destination,
                    priority,
                },
            });
        self.emit(WorldEventKind::PlayerCommandAccepted { task });
    }

    pub(crate) fn ingest_queue_use_toilet(
        &mut self,
        task: PlayerTaskId,
        resident: SimId,
        object: DefinitionId,
        affordance: DefinitionId,
        priority: i32,
    ) {
        if self.player_tasks.contains_key(&task) {
            self.emit(WorldEventKind::PlayerCommandRejected {
                task,
                reason: PlayerCommandRejection::DuplicateTask,
            });
            return;
        }
        if !self.residents.contains_key(&resident) {
            self.emit(WorldEventKind::PlayerCommandRejected {
                task,
                reason: PlayerCommandRejection::UnknownResident,
            });
            return;
        }
        // This command represents one semantic household order, rather than
        // a generic "use any affordance" escape hatch. It must therefore use
        // the resident's conduct-resolved toilet plan exactly.
        let is_toilet_target = self
            .autonomous_toilet_plans
            .get(&resident)
            .is_some_and(|plan| plan.object == object && plan.affordance == affordance);
        if !is_toilet_target {
            self.emit(WorldEventKind::PlayerCommandRejected {
                task,
                reason: PlayerCommandRejection::InvalidUseTarget,
            });
            return;
        }

        // Player orders own the resident's next action, so a competing
        // autonomous request is naturally suppressed by band and by the
        // non-urgent yield in `choose_autonomous_toilet_plans`; a busy resident
        // simply queues the order behind its current work.
        self.player_tasks.insert(task, PlayerTaskState::Queued);
        self.player_task_queue
            .entry(resident)
            .or_default()
            .push_back(QueuedPlayerTask {
                task,
                order: QueuedOrder::UseToilet {
                    object,
                    affordance,
                    priority,
                },
            });
        self.emit(WorldEventKind::PlayerCommandAccepted { task });
    }

    fn ingest_cancel_player_task(&mut self, task: PlayerTaskId) {
        let Some(state) = self.player_tasks.get(&task).copied() else {
            self.emit(WorldEventKind::PlayerCommandRejected {
                task,
                reason: PlayerCommandRejection::UnknownTask,
            });
            return;
        };
        if !matches!(
            state,
            PlayerTaskState::Queued | PlayerTaskState::Active | PlayerTaskState::Paused
        ) {
            self.emit(WorldEventKind::PlayerCommandRejected {
                task,
                reason: PlayerCommandRejection::TaskNotCancellable,
            });
            return;
        }
        let Some((resident, order)) = self.locate_queued_task(task) else {
            // A live task is always in exactly one resident's queue.
            self.emit(WorldEventKind::PlayerCommandRejected {
                task,
                reason: PlayerCommandRejection::UnknownTask,
            });
            return;
        };

        self.emit(WorldEventKind::PlayerCommandAccepted { task });

        // Dispatched as the resident's active movement.
        if self
            .go_to
            .get(&resident)
            .and_then(|state| state.player_task)
            == Some(task)
        {
            let destination = self
                .go_to
                .get(&resident)
                .map(|state| state.destination)
                .expect("dispatched go-to was just observed");
            self.go_to.remove(&resident);
            self.finish_player_task(resident, task, PlayerTaskState::Cancelled);
            self.emit(WorldEventKind::GoToCancelled {
                task,
                resident,
                destination,
            });
            return;
        }
        // Dispatched as an active object use: release at the safe boundary.
        if self
            .active_object_uses
            .get(&resident)
            .and_then(|active| active.player_task)
            == Some(task)
        {
            let active = self
                .active_object_uses
                .remove(&resident)
                .expect("active object use was just observed");
            self.object_slot_claims
                .remove(&(active.object.clone(), active.slot.clone()));
            self.capability_claims
                .remove(&(resident, active.capability));
            self.finish_player_task(resident, task, PlayerTaskState::Cancelled);
            self.emit(WorldEventKind::TaskCancelled {
                task,
                resident,
                object: active.object,
                affordance: active.affordance,
            });
            return;
        }
        // Dispatched as a not-yet-claimed use request.
        if let Some(index) = self
            .use_requests
            .iter()
            .position(|request| request.player_task == Some(task))
        {
            let request = self.use_requests.remove(index);
            self.finish_player_task(resident, task, PlayerTaskState::Cancelled);
            self.emit(WorldEventKind::TaskCancelled {
                task,
                resident,
                object: request.object,
                affordance: request.affordance,
            });
            return;
        }

        // Not dispatched: a tail-queued or urgent-paused order. Remove it in
        // place; its resident keeps its remaining queue.
        self.finish_player_task(resident, task, PlayerTaskState::Cancelled);
        match order {
            QueuedOrder::GoTo { destination, .. } => {
                self.emit(WorldEventKind::GoToCancelled {
                    task,
                    resident,
                    destination,
                });
            }
            QueuedOrder::UseToilet {
                object, affordance, ..
            } => {
                self.emit(WorldEventKind::TaskCancelled {
                    task,
                    resident,
                    object,
                    affordance,
                });
            }
        }
    }

    fn tick_go_to(&mut self) {
        let mut claims = self
            .go_to
            .iter()
            .filter_map(|(resident, state)| {
                if state.traversal.is_some() {
                    return None;
                }
                let origin = self.resident_position(*resident)?;
                let target = state.path.get(state.next_step).copied()?;
                if self.occupancy.contains_key(&target)
                    || self
                        .portal_between(origin, target)
                        .is_some_and(|portal| self.portal_occupancy.contains_key(&portal.id))
                {
                    return None;
                }
                Some(MovementClaim {
                    resident: *resident,
                    target,
                    priority: state.priority,
                    band: state.band,
                    request_age: state.request_age,
                })
            })
            .collect::<Vec<_>>();
        claims.sort_by(|left, right| {
            left.target
                .cmp(&right.target)
                .then_with(|| compare_movement_claims(left, right))
        });

        let mut approved = BTreeSet::new();
        let mut waited = BTreeMap::new();
        for claim in claims {
            if let Some(winner) = approved.iter().copied().find(|winner| {
                self.go_to
                    .get(winner)
                    .is_some_and(|state| state.path.get(state.next_step) == Some(&claim.target))
            }) {
                waited.insert(claim.resident, (winner, claim.target));
            } else {
                approved.insert(claim.resident);
            }
        }

        let residents = self.go_to.keys().copied().collect::<Vec<_>>();
        let mut processed = BTreeSet::new();
        for resident in approved {
            self.tick_one_go_to(resident);
            processed.insert(resident);
        }
        for resident in residents {
            if processed.contains(&resident) {
                continue;
            }
            if let Some((blocked_by, position)) = waited.get(&resident).copied() {
                self.emit(WorldEventKind::GoToWaited {
                    resident,
                    blocked_by,
                    position,
                });
            } else {
                self.tick_one_go_to(resident);
            }
        }
    }

    fn tick_object_uses(&mut self) {
        let active_residents = self.active_object_uses.keys().copied().collect::<Vec<_>>();
        for resident in active_residents {
            let mut active = self
                .active_object_uses
                .remove(&resident)
                .expect("active resident was collected from active uses");
            active.ticks_remaining = active.ticks_remaining.saturating_sub(1);
            if active.ticks_remaining == 0 {
                let recovers_toilet_need =
                    self.matches_resolved_toilet_plan(resident, &active.object, &active.affordance);
                self.object_slot_claims
                    .remove(&(active.object.clone(), active.slot.clone()));
                self.capability_claims
                    .remove(&(resident, active.capability));
                if let Some(task) = active.player_task {
                    self.finish_player_task(resident, task, PlayerTaskState::Completed);
                }
                self.emit(WorldEventKind::ObjectUseCompleted {
                    resident,
                    object: active.object,
                    affordance: active.affordance,
                });
                if recovers_toilet_need {
                    self.recover_toilet_need(resident);
                }
            } else {
                self.active_object_uses.insert(resident, active);
            }
        }

        self.use_requests.sort_by(compare_use_requests);
        let requests = std::mem::take(&mut self.use_requests);
        for request in requests {
            let Some(object) = self.objects.get(&request.object) else {
                continue;
            };
            let Some(affordance) = object
                .affordances
                .iter()
                .find(|candidate| candidate.id == request.affordance)
            else {
                continue;
            };
            let slot_key = (request.object.clone(), affordance.slot.clone());
            let capability_key = (request.resident, affordance.capability);
            let blocked_by = self.object_slot_claims.get(&slot_key).copied().or_else(|| {
                self.capability_claims
                    .get(&capability_key)
                    .map(|_| request.resident)
            });
            if let Some(blocked_by) = blocked_by {
                self.emit(WorldEventKind::ObjectUseWaited {
                    resident: request.resident,
                    object: request.object.clone(),
                    affordance: request.affordance.clone(),
                    blocked_by,
                });
                self.use_requests.push(request);
                continue;
            }

            self.object_slot_claims.insert(slot_key, request.resident);
            self.capability_claims
                .insert(capability_key, request.object.clone());
            self.active_object_uses.insert(
                request.resident,
                ActiveObjectUse {
                    object: request.object.clone(),
                    affordance: request.affordance.clone(),
                    slot: affordance.slot.clone(),
                    capability: affordance.capability,
                    ticks_remaining: affordance.duration_ticks.max(1),
                    player_task: request.player_task,
                },
            );
            if let Some(task) = request.player_task {
                self.player_tasks.insert(task, PlayerTaskState::Active);
            }
            let participant = request.resident;
            let took_pargeter_seat =
                self.is_pargeter_seat(&request.object) && self.time_of_day() >= PUB_OPENS_AT;
            self.emit(WorldEventKind::ObjectUseStarted {
                resident: request.resident,
                object: request.object,
                affordance: request.affordance,
            });
            if took_pargeter_seat {
                self.record_pargeter_seat_moment(participant);
            }
        }
    }

    fn is_pargeter_seat(&self, object: &DefinitionId) -> bool {
        self.objects
            .get(object)
            .is_some_and(|object| object.object_type == DefinitionId::new("object_type.seat"))
    }

    /// Records the distinct participant and witness perceptions of taking the
    /// corner seat, and the household knowledge it establishes. This is the
    /// first, deliberately narrow slice of the wider social-consequences model.
    fn record_pargeter_seat_moment(&mut self, participant: SimId) {
        let witnesses = self
            .residents
            .keys()
            .copied()
            .filter(|resident| *resident != participant && self.resident_in_pub_region(*resident))
            .collect::<Vec<_>>();
        self.perceptions
            .insert(participant, ClientPerception::TookPargeterSeat);
        for witness in &witnesses {
            self.perceptions
                .insert(*witness, ClientPerception::WitnessedPargeterSeat);
        }
        self.household_knowledge
            .insert(HouseholdKnowledge::PargeterSeatCustom);
        self.emit(WorldEventKind::PargeterSeatTaken {
            participant,
            witnessed_by: witnesses,
        });
    }

    fn resident_in_pub_region(&self, resident: SimId) -> bool {
        self.resident_position(resident)
            .is_some_and(|position| position.floor == 0 && position.x >= PUB_REGION_MIN_X)
    }

    fn recover_toilet_need(&mut self, resident: SimId) {
        let Some(value) = self.toilet_needs.get_mut(&resident).map(|need| {
            need.value = need.value.saturating_sub(need.recovery);
            need.value
        }) else {
            return;
        };
        self.emit(WorldEventKind::ToiletNeedRecovered { resident, value });
    }

    pub(crate) fn matches_resolved_toilet_plan(
        &self,
        resident: SimId,
        object: &DefinitionId,
        affordance: &DefinitionId,
    ) -> bool {
        self.autonomous_toilet_plans
            .get(&resident)
            .is_some_and(|plan| plan.object == *object && plan.affordance == *affordance)
    }

    fn tick_one_go_to(&mut self, resident: SimId) {
        let Some(mut state) = self.go_to.remove(&resident) else {
            return;
        };
        let origin = self
            .resident_position(resident)
            .expect("go-to state only exists for residents");

        if let Some(mut traversal) = state.traversal.take() {
            traversal.ticks_remaining = traversal.ticks_remaining.saturating_sub(1);
            if traversal.ticks_remaining == 0 {
                self.portal_occupancy.remove(&traversal.portal);
                self.move_resident(resident, origin, traversal.destination);
                state.next_step += 1;
                self.finish_or_continue_go_to(resident, state);
            } else {
                state.traversal = Some(traversal);
                self.go_to.insert(resident, state);
            }
            return;
        }

        if state.path.is_empty() {
            if let Some(task) = state.player_task {
                self.finish_player_task(resident, task, PlayerTaskState::Completed);
            }
            self.emit(WorldEventKind::GoToFailed {
                resident,
                destination: state.destination,
            });
            return;
        }
        if origin == state.destination {
            if let Some(task) = state.player_task {
                self.finish_player_task(resident, task, PlayerTaskState::Completed);
            }
            self.emit(WorldEventKind::GoToArrived {
                resident,
                destination: state.destination,
            });
            return;
        }

        let Some(next) = state.path.get(state.next_step).copied() else {
            if let Some(task) = state.player_task {
                self.finish_player_task(resident, task, PlayerTaskState::Completed);
            }
            self.emit(WorldEventKind::GoToFailed {
                resident,
                destination: state.destination,
            });
            return;
        };
        if let Some(blocked_by) = self.occupancy.get(&next).copied() {
            if let Some(path) =
                self.find_path_avoiding_occupied_tiles(resident, origin, state.destination)
            {
                // The route was made against static map geometry. A resident
                // can subsequently occupy its next step, so replace it with
                // a deterministic live route instead of needlessly waiting.
                state.path = path;
                state.next_step = 1;
                self.go_to.insert(resident, state);
                return;
            }
            self.emit(WorldEventKind::GoToWaited {
                resident,
                blocked_by,
                position: next,
            });
            self.go_to.insert(resident, state);
            return;
        }

        if let Some(portal) = self.portal_between(origin, next).cloned() {
            if let Some(blocked_by) = self.portal_occupancy.get(&portal.id).copied() {
                self.emit(WorldEventKind::GoToWaited {
                    resident,
                    blocked_by,
                    position: next,
                });
                self.go_to.insert(resident, state);
                return;
            }
            self.portal_occupancy.insert(portal.id.clone(), resident);
            state.traversal = Some(PortalTraversal {
                portal: portal.id,
                destination: next,
                ticks_remaining: portal.traversal_ticks.max(1),
            });
            self.go_to.insert(resident, state);
            return;
        }

        self.move_resident(resident, origin, next);
        state.next_step += 1;
        self.finish_or_continue_go_to(resident, state);
    }

    fn finish_or_continue_go_to(&mut self, resident: SimId, state: GoToState) {
        if self.resident_position(resident) == Some(state.destination) {
            if let Some(task) = state.player_task {
                self.finish_player_task(resident, task, PlayerTaskState::Completed);
            }
            self.emit(WorldEventKind::GoToArrived {
                resident,
                destination: state.destination,
            });
        } else {
            self.go_to.insert(resident, state);
        }
    }

    fn move_resident(&mut self, resident: SimId, origin: TilePosition, destination: TilePosition) {
        self.occupancy.remove(&origin);
        self.occupancy.insert(destination, resident);
        let entity = self.residents[&resident];
        self.world
            .entity_mut(entity)
            .get_mut::<Position>()
            .expect("resident has position")
            .0 = destination;
    }

    fn emit(&mut self, kind: WorldEventKind) {
        let event = WorldEvent {
            tick: self.tick,
            kind,
        };
        self.event_ledger.push(event.clone());
        self.pending_events.push(event);
    }

    fn is_walkable(&self, position: TilePosition) -> bool {
        self.map
            .floors
            .iter()
            .find(|floor| floor.floor == position.floor)
            .is_some_and(|floor| {
                position.x >= 0
                    && position.x < floor.width
                    && position.y >= 0
                    && position.y < floor.height
                    && !floor.blocked.contains(&position)
            })
    }

    fn portal_between(&self, from: TilePosition, to: TilePosition) -> Option<&PortalDefinition> {
        self.map.portals.iter().find(|portal| {
            (portal.from == from && portal.to == to) || (portal.to == from && portal.from == to)
        })
    }

    fn neighbours(&self, position: TilePosition) -> Vec<TilePosition> {
        let mut neighbours = [
            TilePosition {
                floor: position.floor,
                x: position.x - 1,
                y: position.y,
            },
            TilePosition {
                floor: position.floor,
                x: position.x + 1,
                y: position.y,
            },
            TilePosition {
                floor: position.floor,
                x: position.x,
                y: position.y - 1,
            },
            TilePosition {
                floor: position.floor,
                x: position.x,
                y: position.y + 1,
            },
        ]
        .into_iter()
        .filter(|candidate| self.is_walkable(*candidate))
        .collect::<Vec<_>>();
        for portal in &self.map.portals {
            if portal.from == position {
                neighbours.push(portal.to);
            } else if portal.to == position {
                neighbours.push(portal.from);
            }
        }
        neighbours.sort();
        neighbours
    }

    pub(crate) fn find_path(
        &self,
        origin: TilePosition,
        destination: TilePosition,
    ) -> Option<Vec<TilePosition>> {
        if !self.is_walkable(origin) || !self.is_walkable(destination) {
            return None;
        }
        let mut open = BinaryHeap::new();
        let mut costs = BTreeMap::from([(origin, 0_u32)]);
        let mut came_from = BTreeMap::new();
        open.push(Reverse((
            self.heuristic(origin, destination),
            0_u32,
            origin,
        )));
        while let Some(Reverse((_estimated, cost, current))) = open.pop() {
            if current == destination {
                let mut path = vec![current];
                let mut cursor = current;
                while let Some(previous) = came_from.get(&cursor).copied() {
                    path.push(previous);
                    cursor = previous;
                }
                path.reverse();
                return Some(path);
            }
            if costs.get(&current).copied() != Some(cost) {
                continue;
            }
            for neighbour in self.neighbours(current) {
                let next_cost = cost + 1;
                if costs.get(&neighbour).is_none_or(|known| next_cost < *known) {
                    costs.insert(neighbour, next_cost);
                    came_from.insert(neighbour, current);
                    open.push(Reverse((
                        next_cost + self.heuristic(neighbour, destination),
                        next_cost,
                        neighbour,
                    )));
                }
            }
        }
        None
    }

    /// Replans around tiles occupied by other residents. Initial routes stay
    /// occupancy-agnostic so simultaneous movement claims remain fair.
    pub(crate) fn find_path_avoiding_occupied_tiles(
        &self,
        resident: SimId,
        origin: TilePosition,
        destination: TilePosition,
    ) -> Option<Vec<TilePosition>> {
        if !self.is_walkable(origin)
            || !self.is_walkable(destination)
            || self
                .occupancy
                .get(&destination)
                .is_some_and(|occupant| *occupant != resident)
        {
            return None;
        }
        let mut open = BinaryHeap::new();
        let mut costs = BTreeMap::from([(origin, 0_u32)]);
        let mut came_from = BTreeMap::new();
        open.push(Reverse((
            self.heuristic(origin, destination),
            0_u32,
            origin,
        )));
        while let Some(Reverse((_estimated, cost, current))) = open.pop() {
            if current == destination {
                let mut path = vec![current];
                let mut cursor = current;
                while let Some(previous) = came_from.get(&cursor).copied() {
                    path.push(previous);
                    cursor = previous;
                }
                path.reverse();
                return Some(path);
            }
            if costs.get(&current).copied() != Some(cost) {
                continue;
            }
            for neighbour in self.neighbours(current).into_iter().filter(|candidate| {
                self.occupancy
                    .get(candidate)
                    .is_none_or(|occupant| *occupant == resident)
                    && !self.tile_is_next_movement_target(*candidate, resident)
            }) {
                let next_cost = cost + 1;
                if costs.get(&neighbour).is_none_or(|known| next_cost < *known) {
                    costs.insert(neighbour, next_cost);
                    came_from.insert(neighbour, current);
                    open.push(Reverse((
                        next_cost + self.heuristic(neighbour, destination),
                        next_cost,
                        neighbour,
                    )));
                }
            }
        }
        None
    }

    /// A rerouting resident must also avoid the next tile another resident
    /// has already committed to approaching. This is a soft, one-step
    /// reservation used only for replanning; normal movement claims still
    /// decide simultaneous approaches by priority.
    fn tile_is_next_movement_target(&self, tile: TilePosition, resident: SimId) -> bool {
        self.go_to.iter().any(|(other, state)| {
            *other != resident
                && state
                    .traversal
                    .as_ref()
                    .map(|traversal| traversal.destination == tile)
                    .unwrap_or_else(|| state.path.get(state.next_step) == Some(&tile))
        })
    }

    fn heuristic(&self, from: TilePosition, to: TilePosition) -> u32 {
        from.x.abs_diff(to.x) + from.y.abs_diff(to.y) + u32::from(from.floor != to.floor)
    }
}

pub(crate) fn resolve_human_toilet_plan(
    person: &PersonDefinition,
    conducts: &BTreeMap<DefinitionId, ConductAsset>,
    plans: &BTreeMap<DefinitionId, PlanAsset>,
    objects: &BTreeMap<DefinitionId, SmartObjectDefinition>,
) -> Result<ToiletPlan, ContentError> {
    let conduct_id = person
        .conducts
        .first()
        .ok_or_else(|| ContentError::MissingConduct {
            person: person.id.clone(),
            conduct: DefinitionId::new("conduct.human"),
        })?;
    let conduct = conducts
        .get(conduct_id)
        .ok_or_else(|| ContentError::MissingConduct {
            person: person.id.clone(),
            conduct: conduct_id.clone(),
        })?;
    let method = conduct
        .methods
        .iter()
        .filter(|method| method.slot == DefinitionId::new("conduct.use_toilet"))
        .max_by_key(|method| method.priority)
        .ok_or_else(|| ContentError::MissingToiletMethod {
            conduct: conduct.id.clone(),
        })?;
    let plan = plans
        .get(&method.plan)
        .ok_or_else(|| ContentError::MissingToiletPlan {
            conduct: conduct.id.clone(),
            plan: method.plan.clone(),
        })?;
    let is_valid = objects.get(&plan.object).is_some_and(|object| {
        object
            .affordances
            .iter()
            .any(|affordance| affordance.id == plan.affordance)
    });
    if !is_valid {
        return Err(ContentError::InvalidToiletPlan {
            plan: plan.id.clone(),
        });
    }
    Ok(ToiletPlan {
        object: plan.object.clone(),
        affordance: plan.affordance.clone(),
        priority: plan.priority + method.priority,
    })
}
