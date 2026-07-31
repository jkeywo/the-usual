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
    /// Invitations whose host has already been sent to the door. They are not
    /// delivered until someone speaks to that host.
    pub(crate) calling_neighbours: BTreeSet<usize>,
    pub(crate) commitments: BTreeMap<SimId, QuizCommitment>,
    /// Residents who are not the player's household. They act on their own
    /// account and take no orders.
    pub(crate) outsiders: BTreeSet<SimId>,
    /// The object id each interactable person is registered under.
    pub(crate) person_interactables: BTreeMap<SimId, DefinitionId>,
    /// What each resident is presently caught up in. Entries expire; the
    /// durable record of the same event is a memory.
    pub(crate) moments: BTreeMap<SimId, Moment>,
    /// Authored temperament per resident, which weights how fast they forget.
    pub(crate) traits: BTreeMap<SimId, Vec<PersonTrait>>,
    /// What each resident has come to think of another, keyed by
    /// (believer, subject, topic). Directional like the ledger it reads.
    pub(crate) beliefs: BTreeMap<(SimId, SimId, BeliefTopic), Belief>,
    /// Each resident's episodic memories, newest last. Memories lapse when
    /// their salience runs out.
    pub(crate) memories: BTreeMap<SimId, Vec<Memory>>,
    /// What one resident holds about another, directionally: the key is
    /// (observer, subject), so the two directions are independent.
    pub(crate) relationships: BTreeMap<(SimId, SimId), BTreeMap<RelationshipDimension, i16>>,
    pub(crate) social_outcomes: SocialOutcomesAsset,
    /// The people this scenario defines, kept so a restored village can spawn
    /// its saved roster without re-reading content.
    pub(crate) definitions: BTreeMap<DefinitionId, PersonDefinition>,
    /// A fingerprint of the authored content this village is running against.
    pub(crate) content_digest: u64,
    pub(crate) household_knowledge: BTreeSet<HouseholdKnowledge>,
    pub(crate) next_sim_id: u64,
    pub(crate) residents: BTreeMap<SimId, Entity>,
    pub(crate) map: MapAsset,
    pub(crate) objects: BTreeMap<DefinitionId, SmartObjectDefinition>,
    /// Tiles filled by solid furniture. Held separately from `objects` because
    /// walkability is asked on every step of every path.
    pub(crate) solid_tiles: BTreeSet<TilePosition>,
    /// What each cupboard currently holds. Stocks live here rather than on the
    /// object definition because they are state, not content: they run down.
    pub(crate) stocks: BTreeMap<DefinitionId, BTreeMap<DefinitionId, u8>>,
    /// What each resident is carrying. One thing at a time.
    pub(crate) carrying: BTreeMap<SimId, DefinitionId>,
    /// How much the thing somebody is carrying will answer, once the optional
    /// ingredients that went in are counted.
    pub(crate) cooking_quality: BTreeMap<SimId, u8>,
    pub(crate) recipe_definitions: BTreeMap<DefinitionId, RecipeDefinition>,
    pub(crate) initiative_definitions: BTreeMap<DefinitionId, InitiativeDefinition>,
    /// How each village situation is going.
    pub(crate) initiatives: BTreeMap<DefinitionId, InitiativeState>,
    /// What is pinned to the noticeboard, which is the whole of what the
    /// village has made public.
    pub(crate) notices: Vec<(DefinitionId, String)>,
    /// Which of those the household have actually read. The player learns of
    /// an initiative on the same terms as anything else they are not
    /// entitled to simply know.
    pub(crate) read_notices: BTreeSet<DefinitionId>,
    pub(crate) coordinator_definitions: BTreeMap<DefinitionId, CoordinatorDefinition>,
    /// Coordinators that have already handed their roles out. Something that
    /// needs several people is arranged once, not re-arranged every tick.
    pub(crate) started_coordinators: BTreeSet<DefinitionId>,
    /// Who is holding which role. A role is a request, not a state a person is
    /// put into, so this is only ever read alongside the ordinary table of
    /// intentions rather than instead of it.
    pub(crate) role_assignments: BTreeMap<SimId, DefinitionId>,
    pub(crate) item_definitions: BTreeMap<DefinitionId, ItemDefinition>,
    pub(crate) occupancy: BTreeMap<TilePosition, SimId>,
    pub(crate) portal_occupancy: BTreeMap<DefinitionId, SimId>,
    pub(crate) go_to: BTreeMap<SimId, GoToState>,
    pub(crate) use_requests: Vec<UseRequest>,
    pub(crate) active_object_uses: BTreeMap<SimId, ActiveObjectUse>,
    /// Every resident's needs, keyed by whose and which.
    pub(crate) needs: BTreeMap<(SimId, NeedKind), NeedState>,
    /// Everything anybody might want, scored afresh each tick.
    pub(crate) intention_definitions: Vec<IntentionDefinition>,
    pub(crate) plan_definitions: BTreeMap<DefinitionId, PlanAsset>,
    pub(crate) conduct_definitions: BTreeMap<DefinitionId, ConductAsset>,
    /// Which conducts each resident holds, outermost layer answering first.
    pub(crate) conducts_of: BTreeMap<SimId, Vec<DefinitionId>>,
    /// The plan each resident is presently working through.
    pub(crate) active_plans: BTreeMap<SimId, ActivePlan>,
    /// Residents whose driving need has crossed its urgent threshold.
    pub(crate) urgent_intentions: BTreeSet<SimId>,
    pub(crate) player_command_inbox: Vec<PlayerCommand>,
    pub(crate) player_tasks: BTreeMap<PlayerTaskId, PlayerTaskState>,
    pub(crate) player_task_queue: BTreeMap<SimId, VecDeque<QueuedPlayerTask>>,
    pub(crate) object_slot_claims: BTreeMap<(DefinitionId, DefinitionId), SimId>,
    pub(crate) capability_claims: BTreeMap<(SimId, Capability), DefinitionId>,
    pub(crate) pending_events: Vec<WorldEvent>,
    pub(crate) ingested_events: Vec<WorldEvent>,
    pub(crate) event_ledger: Vec<WorldEvent>,
}

/// How much further off somebody stands at an event from a person they
/// disapprove of. Far enough to read as deliberate, close enough that they are
/// still plainly at the same gathering.
pub(crate) const KEEPING_DISTANCE_TILES: i32 = 4;

/// Whether a label is applied, given how confident somebody is and whether
/// they held it a moment ago. Two thresholds rather than one: crossing up
/// applies it, and only falling past the lower one removes it, so an opinion
/// resting at the boundary does not flicker on and off.
pub(crate) fn label_applies(confidence: u8, held: bool, belief: &BeliefDefinition) -> bool {
    if held {
        confidence > belief.exit_at
    } else {
        confidence >= belief.enter_at
    }
}

/// Scales an authored decay rate by a resident's traits, in integer arithmetic
/// throughout. A trait that slows forgetting must never round a rate down to
/// nothing, or the memory would never lapse at all, so the result is at least
/// one while the authored rate is non-zero.
pub(crate) fn weighted_decay(authored: u8, traits: &[PersonTrait]) -> u8 {
    if authored == 0 {
        return 0;
    }
    let (mut numerator, mut denominator) = (u32::from(authored), 1_u32);
    for weight in traits {
        let (trait_numerator, trait_denominator) = weight.decay_weight();
        numerator *= trait_numerator;
        denominator *= trait_denominator;
    }
    (numerator / denominator).clamp(1, u32::from(u8::MAX)) as u8
}

/// Whether a tile is inside one of the map's places and not walled off. It is
/// a free function so content validation can reach it before a `Simulation`
/// exists.
pub(crate) fn map_tile_is_walkable(map: &MapAsset, position: TilePosition) -> bool {
    map.place(position.place)
        .is_some_and(|place| !place.is_wall(position.x, position.y))
}

/// The small, immutable read model consumed by the Cottage client.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CottageSnapshot {
    pub tick: u64,
    pub time_of_day: TimeOfDay,
    /// Whether the household has learned the corner-seat custom. This is the
    /// visible knowledge result of the witnessed pub moment.
    pub household_knows_pargeter_custom: bool,
    pub places: Vec<PlaceDefinition>,
    /// The thresholds between places, so the client can draw a stair where a
    /// stair is and a door where a door is rather than leaving the player to
    /// guess where a place connects.
    pub portals: Vec<PortalDefinition>,
    pub objects: Vec<SmartObjectDefinition>,
    pub residents: Vec<ClientResidentSnapshot>,
    /// What the household have read off the noticeboard. Posted notices they
    /// have not read are absent, because learning of a village matter happens
    /// by reading the board like anybody else.
    pub notices: Vec<String>,
}

/// A resident as the player may see them. ECS entity IDs remain private, and
/// so does everything in `private` unless this is one of the household.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClientResidentSnapshot {
    pub id: SimId,
    pub definition_id: DefinitionId,
    pub display_name: String,
    pub position: TilePosition,
    /// Whether this resident is one of the player's household. Outsiders take
    /// no orders; the player interacts with them instead.
    pub household: bool,
    /// What the player knows of this person's inner life. `Some` for the
    /// household, and for everyone under the developer projection. It is
    /// absent rather than blanked for anyone else, so there is no private
    /// field here to read carelessly.
    pub private: Option<HouseholdPrivateSnapshot>,
}

/// The half of a resident only their own household can see.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HouseholdPrivateSnapshot {
    /// Every need this resident carries, with how pressing each is.
    pub needs: Vec<(NeedKind, u8)>,
    /// What they are presently trying to do, in the words the intention was
    /// authored with.
    pub autonomous_intention: Option<String>,
    /// The resident's ordered player task queue, head first. Each entry is
    /// individually cancellable by its stable id.
    pub player_tasks: Vec<ClientPlayerTaskSnapshot>,
    /// The resident's most recent subjective social perception, if any.
    pub recent_perception: Option<ClientPerception>,
    /// Whether the resident holds an accepted, not-yet-fulfilled commitment to
    /// attend the pub quiz.
    pub attending_quiz: bool,
    /// What this resident still remembers, sharpest first, and what they hold
    /// about the people those memories are about.
    pub memories: Vec<ClientMemorySnapshot>,
    /// The opinions this resident has settled into about other people.
    pub labels: Vec<ClientLabelSnapshot>,
    /// What they have in their hands. One thing at a time.
    pub carrying: Option<String>,
    /// The job they have been asked to do, if anybody has asked. It is shown
    /// as something they are holding rather than something they are under,
    /// because that is what it is: a more pressing need still wins.
    pub role: Option<String>,
}

/// A label one resident currently applies to another, with how firmly it is
/// held and which way it is moving.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClientLabelSnapshot {
    /// The display name of the person the label is about.
    pub about: String,
    pub topic: BeliefTopic,
    pub confidence: u8,
    pub trend: BeliefTrend,
    /// How many incidents it rests on.
    pub evidence: usize,
}

/// One remembered moment, with the standing it left behind.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClientMemorySnapshot {
    pub perception: ClientPerception,
    /// The display name of the person the memory is about.
    pub about: String,
    pub salience: u8,
    /// The relationship the rememberer now holds about them, strongest first.
    pub standing: Vec<(RelationshipDimension, i16)>,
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
        // Fingerprint the authored assets before any of them are moved out of
        // `content`, so a save can later refuse to load against a different
        // village.
        let content_digest = content_digest(&content);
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
        content.map.validate()?;

        let objects = content
            .objects
            .objects
            .into_iter()
            .map(|object| (object.id.clone(), object))
            .collect::<BTreeMap<_, _>>();
        let mut solid_tiles = BTreeSet::new();
        for object_id in &content.scenario.objects {
            let Some(object) = objects.get(object_id) else {
                return Err(ContentError::MissingObject(object_id.clone()));
            };
            // A fixture authored inside a wall is unreachable whether it is
            // solid or not, so this check applies to both.
            if !map_tile_is_walkable(&content.map, object.position) {
                return Err(ContentError::ObjectInsideAWall {
                    object: object_id.clone(),
                    position: object.position,
                });
            }
            if !object.solid {
                continue;
            }
            // Solid furniture on a threshold or a starting tile would wall
            // somebody in, and the symptom — a resident who simply never goes
            // anywhere — says nothing about the cause.
            if content
                .map
                .portals
                .iter()
                .any(|portal| portal.from == object.position || portal.to == object.position)
            {
                return Err(ContentError::SolidFixtureBlocksAThreshold {
                    object: object_id.clone(),
                    position: object.position,
                });
            }
            if let Some(placement) = content
                .scenario
                .placements
                .iter()
                .find(|placement| placement.position == object.position)
            {
                return Err(ContentError::SolidFixtureBlocksAPlacement {
                    object: object_id.clone(),
                    person: placement.person.clone(),
                });
            }
            solid_tiles.insert(object.position);
        }

        let conducts_list = content.conducts.clone();
        let plans_list = content.plans.clone();

        // Stocks are state rather than content: they run down, so they are
        // lifted out of the authored objects once at load.
        let initial_stocks = objects
            .values()
            .filter(|object| !object.stocks.is_empty())
            .map(|object| {
                (
                    object.id.clone(),
                    object
                        .stocks
                        .iter()
                        .map(|stack| (stack.item.clone(), stack.count))
                        .collect(),
                )
            })
            .collect::<BTreeMap<_, BTreeMap<_, _>>>();

        let mut simulation = Self {
            world: World::new(),
            seed: content.scenario.seed,
            tick: 0,
            start_minute_of_day: content.scenario.start_time_of_day.minute_of_day(),
            invitations: content.scenario.invitations,
            fired_invitations: BTreeSet::new(),
            calling_neighbours: BTreeSet::new(),
            commitments: BTreeMap::new(),
            outsiders: BTreeSet::new(),
            person_interactables: BTreeMap::new(),
            moments: BTreeMap::new(),
            traits: BTreeMap::new(),
            beliefs: BTreeMap::new(),
            memories: BTreeMap::new(),
            relationships: BTreeMap::new(),
            social_outcomes: content.social_outcomes,
            definitions,
            content_digest,
            household_knowledge: BTreeSet::new(),
            next_sim_id: 1,
            residents: BTreeMap::new(),
            map: content.map,
            objects,
            solid_tiles,
            stocks: initial_stocks,
            carrying: BTreeMap::new(),
            cooking_quality: BTreeMap::new(),
            recipe_definitions: index_definitions(&content.recipes.recipes, |recipe| {
                recipe.id.clone()
            }),
            initiative_definitions: index_definitions(
                &content.initiatives.initiatives,
                |initiative| initiative.id.clone(),
            ),
            initiatives: content
                .initiatives
                .initiatives
                .iter()
                .map(|initiative| {
                    (
                        initiative.id.clone(),
                        InitiativeState {
                            stage: initiative.opens_at.clone(),
                            spoken: BTreeMap::new(),
                        },
                    )
                })
                .collect(),
            notices: Vec::new(),
            read_notices: BTreeSet::new(),
            coordinator_definitions: index_definitions(
                &content.coordinators.coordinators,
                |coordinator| coordinator.id.clone(),
            ),
            started_coordinators: BTreeSet::new(),
            role_assignments: BTreeMap::new(),
            item_definitions: index_definitions(&content.items.items, |item| item.id.clone()),
            occupancy: BTreeMap::new(),
            portal_occupancy: BTreeMap::new(),
            go_to: BTreeMap::new(),
            use_requests: Vec::new(),
            active_object_uses: BTreeMap::new(),
            needs: BTreeMap::new(),
            intention_definitions: content.intentions.intentions,
            plan_definitions: index_definitions(&plans_list, |plan| plan.id.clone()),
            conduct_definitions: index_definitions(&conducts_list, |conduct| conduct.id.clone()),
            conducts_of: BTreeMap::new(),
            active_plans: BTreeMap::new(),
            urgent_intentions: BTreeSet::new(),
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
            let person = simulation
                .definitions
                .get(&definition_id)
                .cloned()
                .ok_or_else(|| ContentError::MissingPerson(definition_id.clone()))?;
            let person = &person;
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
            validate_roles_bring_their_own_conduct(
                &content.coordinators.coordinators,
                &simulation.intention_definitions,
                &simulation.conduct_definitions,
                &simulation.plan_definitions,
            )?;
            validate_conducts_answer_every_intention(
                person,
                &simulation.intention_definitions,
                &simulation.conduct_definitions,
                &simulation.plan_definitions,
            )?;
            let sim_id = simulation.spawn_resident(person, placement.position);
            // Every authored need becomes a scalar. How it is answered is
            // resolved when the intention wins, not here, so a contextual
            // conduct can change the answer later in the evening.
            for need in &person.needs {
                simulation.needs.insert(
                    (sim_id, need.kind),
                    NeedState {
                        value: need.initial,
                        decay_per_tick: need.decay_per_tick,
                        activate_at: need.activate_at,
                        retain_above: need.retain_above,
                        recovery: need.recovery,
                        urgent_at: need.urgent_at,
                    },
                );
            }
        }

        simulation.refresh_notices();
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
        if !person.traits.is_empty() {
            self.traits.insert(sim_id, person.traits.clone());
        }
        if !person.conducts.is_empty() {
            self.conducts_of.insert(sim_id, person.conducts.clone());
        }
        if !person.household {
            self.outsiders.insert(sim_id);
        }
        // An interactable person is registered as an ordinary object keyed by
        // their own definition id, so talking to them contends for a slot on
        // exactly the terms using a fixture does. Their tile is kept in step
        // by `sync_person_interactables` as they move.
        if !person.affordances.is_empty() {
            self.person_interactables.insert(sim_id, person.id.clone());
            self.objects.insert(
                person.id.clone(),
                SmartObjectDefinition {
                    id: person.id.clone(),
                    display_name: person.display_name.clone(),
                    stocks: Vec::new(),
                    object_type: DefinitionId::new(PERSON_OBJECT_TYPE),
                    // A person is never solid: live tile occupancy already
                    // keeps two people off one tile, and marking them solid
                    // would strand whoever was standing there.
                    solid: false,
                    position,
                    slots: person.slots.clone(),
                    affordances: person.affordances.clone(),
                },
            );
        }
        sim_id
    }

    /// Moves each interactable person's object entry to wherever they now are,
    /// so an order to talk to someone targets the tile they are standing on.
    pub(crate) fn sync_person_interactables(&mut self) {
        for (resident, definition) in self.person_interactables.clone() {
            let Some(position) = self.resident_position(resident) else {
                continue;
            };
            if let Some(object) = self.objects.get_mut(&definition) {
                object.position = position;
            }
        }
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

    /// Projects what the player may know: the household in full, and everyone
    /// else by name, place, and what the household witnessed of them.
    #[must_use]
    pub fn cottage_snapshot(&self) -> CottageSnapshot {
        self.project(false)
    }

    /// The same projection with every resident's private state filled in, for
    /// a developer view. It is a separate method rather than a flag on
    /// `cottage_snapshot` so the ordinary path has no branch that could be
    /// taken wrongly.
    #[must_use]
    pub fn developer_snapshot(&self) -> CottageSnapshot {
        self.project(true)
    }

    fn project(&self, omniscient: bool) -> CottageSnapshot {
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
                let household = !self.outsiders.contains(id);
                ClientResidentSnapshot {
                    id: *id,
                    definition_id: resident.definition_id.clone(),
                    display_name: resident.display_name.clone(),
                    position,
                    household,
                    private: (household || omniscient).then(|| HouseholdPrivateSnapshot {
                        needs: self.needs_of(*id),
                        autonomous_intention: self.intention_label(*id).map(str::to_owned),
                        player_tasks: self.client_player_tasks(*id),
                        recent_perception: self.moments.get(id).map(|moment| moment.perception),
                        attending_quiz: self.commitments.contains_key(id),
                        memories: self.client_memories(*id),
                        labels: self.client_labels(*id),
                        carrying: self.carrying(*id).map(str::to_owned),
                        role: self
                            .role_of(*id)
                            .and_then(|role| self.role_display_name(role))
                            .map(str::to_owned),
                    }),
                }
            })
            .collect();
        CottageSnapshot {
            tick: self.tick,
            time_of_day: self.time_of_day(),
            household_knows_pargeter_custom: self
                .household_knowledge
                .contains(&HouseholdKnowledge::PargeterSeatCustom),
            places: self.map.places.clone(),
            portals: self.map.portals.clone(),
            objects: self.objects.values().cloned().collect(),
            residents,
            notices: self
                .notices
                .iter()
                .filter(|(id, _)| omniscient || self.read_notices.contains(id))
                .map(|(_, notice)| notice.clone())
                .collect(),
        }
    }

    /// Projects a resident's living memories and the standing each one left,
    /// sharpest first.
    fn client_memories(&self, resident: SimId) -> Vec<ClientMemorySnapshot> {
        self.memories(resident)
            .into_iter()
            .map(|memory| {
                let mut standing = self
                    .relationship(resident, memory.about)
                    .map(|entries| {
                        entries
                            .iter()
                            .map(|(dimension, score)| (*dimension, *score))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                standing.sort_by_key(|(_, score)| -score.abs());
                ClientMemorySnapshot {
                    perception: memory.perception,
                    about: self
                        .resident_display_name(memory.about)
                        .unwrap_or_else(|| String::from("someone")),
                    salience: memory.salience,
                    standing,
                }
            })
            .collect()
    }

    /// Projects the opinions a resident has settled into, firmest first.
    fn client_labels(&self, resident: SimId) -> Vec<ClientLabelSnapshot> {
        let mut labels = self
            .labels_held_by(resident)
            .into_iter()
            .map(|belief| ClientLabelSnapshot {
                about: self
                    .resident_display_name(belief.about)
                    .unwrap_or_else(|| String::from("someone")),
                topic: belief.topic,
                confidence: belief.confidence,
                trend: belief.trend,
                evidence: belief.evidence.len(),
            })
            .collect::<Vec<_>>();
        labels.sort_by_key(|label| std::cmp::Reverse(label.confidence));
        labels
    }

    /// Test and debug support for setting one side of a relationship.
    pub fn set_relationship(
        &mut self,
        observer: SimId,
        subject: SimId,
        dimension: RelationshipDimension,
        score: i16,
    ) {
        self.relationships
            .entry((observer, subject))
            .or_default()
            .insert(dimension, score);
    }

    /// Whether a resident still has player work outstanding.
    #[must_use]
    pub fn resident_has_open_task(&self, resident: SimId) -> bool {
        self.player_task_queue
            .get(&resident)
            .is_some_and(|queue| !queue.is_empty())
    }

    /// Whether a tile can be entered, taking walls and solid furniture into
    /// account. Exposed so a client or a test can ask the same question the
    /// navigator does rather than re-deriving it.
    #[must_use]
    pub fn is_walkable_tile(&self, position: TilePosition) -> bool {
        self.is_walkable(position)
    }

    /// The authored definition a spawned resident came from.
    #[must_use]
    pub fn resident_definition_id(&self, resident: SimId) -> Option<DefinitionId> {
        self.residents.get(&resident).and_then(|entity| {
            self.world
                .get::<Resident>(*entity)
                .map(|resident| resident.definition_id.clone())
        })
    }

    fn resident_display_name(&self, resident: SimId) -> Option<String> {
        self.residents.get(&resident).and_then(|entity| {
            self.world
                .get::<Resident>(*entity)
                .map(|resident| resident.display_name.clone())
        })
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
                approach: false,
            },
        );
        true
    }

    /// Where a resident must stand to use a fixture. Normally that is the
    /// fixture's own tile, but a tile holds one person: you cannot stand on
    /// the neighbour to talk to her, nor on a toilet someone else is using. In
    /// those cases the resident approaches an adjacent tile instead, chosen in
    /// a fixed order so the choice stays deterministic.
    pub(crate) fn use_approach_tile(
        &self,
        resident: SimId,
        target: TilePosition,
    ) -> Option<TilePosition> {
        let free = |tile: TilePosition| {
            self.is_walkable(tile)
                && self
                    .occupancy
                    .get(&tile)
                    .is_none_or(|occupant| *occupant == resident)
        };
        if free(target) {
            return Some(target);
        }
        let here = self.resident_position(resident);
        let adjacent = [
            TilePosition {
                x: target.x - 1,
                ..target
            },
            TilePosition {
                x: target.x + 1,
                ..target
            },
            TilePosition {
                y: target.y - 1,
                ..target
            },
            TilePosition {
                y: target.y + 1,
                ..target
            },
        ];
        // Already standing next to it is good enough; do not shuffle sideways.
        if let Some(here) = here
            && adjacent.contains(&here)
        {
            return Some(here);
        }
        adjacent.into_iter().find(|tile| free(*tile))
    }

    /// Walks a resident to a fixture as the approach leg of a use order. The
    /// order stays at the head of their queue while they travel, so arriving
    /// hands over to the use rather than finishing the task.
    fn begin_approach_walk(
        &mut self,
        resident: SimId,
        destination: TilePosition,
        priority: i32,
        player_task: PlayerTaskId,
    ) -> bool {
        if !self.begin_go_to_banded(
            resident,
            destination,
            priority,
            ActionBand::Player,
            Some(player_task),
        ) {
            return false;
        }
        if let Some(state) = self.go_to.get_mut(&resident) {
            state.approach = true;
        }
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

    /// A bounded need value, where higher means more pressing.
    #[must_use]
    pub fn need(&self, resident: SimId, kind: NeedKind) -> Option<u8> {
        self.needs.get(&(resident, kind)).map(|need| need.value)
    }

    /// Every need this resident has, in a stable order.
    #[must_use]
    pub fn needs_of(&self, resident: SimId) -> Vec<(NeedKind, u8)> {
        self.needs
            .iter()
            .filter(|((who, _), _)| *who == resident)
            .map(|((_, kind), need)| (*kind, need.value))
            .collect()
    }

    /// Test and debug support for setting a need directly.
    pub fn set_need(&mut self, resident: SimId, kind: NeedKind, value: u8) -> bool {
        let Some(need) = self.needs.get_mut(&(resident, kind)) else {
            return false;
        };
        need.value = value;
        true
    }

    /// The intention currently driving a resident, if any.
    #[must_use]
    pub fn intention(&self, resident: SimId) -> Option<DefinitionId> {
        self.active_plans
            .get(&resident)
            .map(|plan| plan.intention.clone())
    }

    /// Consumes exactly one deterministic 250 ms simulation tick.
    ///
    /// Events published by a preceding tick first become observable here;
    /// this tick's own event is deferred until the next call.
    pub fn advance_tick(&mut self) {
        self.ingested_events = std::mem::take(&mut self.pending_events);
        self.tick += 1;

        self.ingest_player_commands();
        self.send_invited_neighbours_to_the_door();
        self.sync_person_interactables();
        self.fade_memories();
        self.settle_beliefs();
        self.update_needs();
        self.run_autonomy();
        self.settle_arrivals();
        self.advance_initiatives();
        self.advance_coordinators();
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

    fn update_needs(&mut self) {
        for need in self.needs.values_mut() {
            need.value = need.value.saturating_add(need.decay_per_tick);
        }
    }

    /// Releases whatever dispatched player order holds the resident's execution
    /// slot at its safe boundary and marks it Paused, leaving it at the queue
    /// head to resume once the urgent need is satisfied.
    pub(crate) fn pause_player_head_for_urgent(&mut self, resident: SimId) {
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

    pub(crate) fn resident_has_player_queue(&self, resident: SimId) -> bool {
        self.player_task_queue
            .get(&resident)
            .is_some_and(|queue| !queue.is_empty())
    }

    pub(crate) fn resident_execution_slot_free(&self, resident: SimId) -> bool {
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
            if self.urgent_intentions.contains(&resident) {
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
                QueuedOrder::UseObject {
                    object,
                    affordance,
                    priority,
                } => {
                    // A fixture is used from its own tile. Now that any
                    // authored object is orderable, an order must walk the
                    // resident there first, or someone in the cottage could be
                    // served at the King's Head bar through two walls and a
                    // lane. The order stays at the queue head while they walk.
                    let target = self
                        .objects
                        .get(&object)
                        .map(|object| object.position)
                        .and_then(|target| self.use_approach_tile(resident, target));
                    match target {
                        Some(target) if self.resident_position(resident) != Some(target) => {
                            if self.begin_approach_walk(resident, target, priority, head.task) {
                                self.player_tasks.insert(head.task, PlayerTaskState::Active);
                            }
                        }
                        _ => {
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

    /// Sends each inviting neighbour to the household's door once the clock
    /// reaches their authored time. The invitation itself is not delivered by
    /// the clock: they walk there and wait to be spoken to.
    fn send_invited_neighbours_to_the_door(&mut self) {
        let now = self.time_of_day().minute_of_day();
        let due = self
            .invitations
            .iter()
            .enumerate()
            .filter(|(index, invitation)| {
                !self.fired_invitations.contains(index)
                    && !self.calling_neighbours.contains(index)
                    && now >= invitation.invite_at.minute_of_day()
            })
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        for index in due {
            let invitation = self.invitations[index].clone();
            let Some(host) = self.resident_by_definition(&invitation.host) else {
                continue;
            };
            self.calling_neighbours.insert(index);
            self.begin_go_to_banded(
                host,
                invitation.call_at_tile,
                0,
                ActionBand::Autonomous,
                None,
            );
        }
    }

    /// Delivers any invitation whose host has just been spoken to. This is the
    /// only path that publishes a NeighbourInvitation, so the household hears
    /// about the quiz because someone answered the door.
    fn deliver_invitation_from(&mut self, host_definition: &DefinitionId) {
        let due = self
            .invitations
            .iter()
            .enumerate()
            .filter(|(index, invitation)| {
                !self.fired_invitations.contains(index) && invitation.host == *host_definition
            })
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        for index in due {
            self.fired_invitations.insert(index);
            let invitation = self.invitations[index].clone();
            self.emit(WorldEventKind::NeighbourInvitation {
                host: invitation.host,
                event_at: invitation.event_at,
            });
            self.record_invitation_commitments(invitation.venue_tile, invitation.event_at);
        }
    }

    pub(crate) fn resident_by_definition(&self, definition: &DefinitionId) -> Option<SimId> {
        self.residents.iter().find_map(|(sim_id, entity)| {
            self.world
                .get::<Resident>(*entity)
                .filter(|resident| resident.definition_id == *definition)
                .map(|_| *sim_id)
        })
    }

    /// Turns a delivered invitation into a per-resident commitment: each
    /// household member gains a pursuit toward a distinct tile at the venue,
    /// active from the event time.
    fn record_invitation_commitments(&mut self, venue_tile: TilePosition, event_at: TimeOfDay) {
        // Only the household accepts. The neighbour who brought the invitation
        // has their own reasons for going, which are later work.
        let residents = self
            .residents
            .keys()
            .copied()
            .filter(|resident| !self.outsiders.contains(resident))
            .collect::<Vec<_>>();
        for (index, resident) in residents.iter().copied().enumerate() {
            // Somebody who thinks poorly of another attendee stands further
            // off than they otherwise would. One narrow choice, but it is the
            // point at which a belief reaches behaviour rather than only the
            // status card.
            let keeping_distance = residents.iter().any(|other| {
                *other != resident && self.holds_label(resident, *other, BeliefTopic::Inconsiderate)
            });
            let spread = if keeping_distance {
                KEEPING_DISTANCE_TILES
            } else {
                0
            };
            let offset = TilePosition {
                x: venue_tile.x + index as i32 + spread,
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
    /// Notices a resident reaching the event they committed to. Getting there
    /// is now the work of an ordinary scored intention and its plan; all that
    /// remains here is recognising arrival and letting the commitment go.
    fn settle_arrivals(&mut self) {
        let now = self.time_of_day();
        let arrived = self
            .commitments
            .iter()
            .filter(|(resident, commitment)| {
                now >= commitment.active_from
                    && self
                        .resident_position(**resident)
                        .is_some_and(|position| position.place == commitment.destination.place)
            })
            .map(|(resident, _)| *resident)
            .collect::<Vec<_>>();
        for resident in arrived {
            self.commitments.remove(&resident);
            self.emit(WorldEventKind::QuizArrived { resident });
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
                PlayerCommand::QueueUseObject {
                    task,
                    resident,
                    object,
                    affordance,
                    priority,
                } => self.ingest_queue_use_object(task, resident, object, affordance, priority),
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

    pub(crate) fn ingest_queue_use_object(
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
        // Any authored affordance on any authored object is a legitimate
        // order. A fixture is orderable precisely because it exists, so the
        // bar and the corner seat need no special case here.
        let target_exists = self
            .objects
            .get(&object)
            .is_some_and(|target| target.affordances.iter().any(|item| item.id == affordance));
        if !target_exists {
            self.emit(WorldEventKind::PlayerCommandRejected {
                task,
                reason: PlayerCommandRejection::InvalidUseTarget,
            });
            return;
        }

        // Player orders own the resident's next action, so a competing
        // autonomous request is naturally suppressed by band and by the
        // non-urgent yield in `choose_intentions`; a busy resident
        // simply queues the order behind its current work.
        self.player_tasks.insert(task, PlayerTaskState::Queued);
        self.player_task_queue
            .entry(resident)
            .or_default()
            .push_back(QueuedPlayerTask {
                task,
                order: QueuedOrder::UseObject {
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
            QueuedOrder::UseObject {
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
                // What a use does for a need is declared on the affordance,
                // so the simulation never holds a table of which fixture
                // serves which appetite.
                let recovery = self.authored_recovery(&active.object, &active.affordance);
                let restock = self.authored_restock(&active.object, &active.affordance);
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
                if let Some(recovery) = recovery {
                    self.recover_need(resident, recovery);
                }
                if let Some(restock) = restock {
                    self.restock_cupboard(resident, &restock);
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
            let seat = (self.is_pargeter_seat(&request.object)
                && self.time_of_day() >= PUB_OPENS_AT)
                .then(|| {
                    self.objects
                        .get(&request.object)
                        .map(|object| object.position)
                })
                .flatten();
            // Talking to someone is an ordinary object use, so an invitation
            // is delivered here rather than by a clock reaching its hour.
            let spoken_to = self
                .person_interactables
                .values()
                .any(|definition| *definition == request.object)
                .then(|| request.object.clone());
            let used_affordance = request.affordance.clone();
            self.emit(WorldEventKind::ObjectUseStarted {
                resident: request.resident,
                object: request.object,
                affordance: request.affordance,
            });
            if let Some(seat) = seat {
                self.record_pargeter_seat_moment(participant, seat);
            }
            if let Some(host) = spoken_to {
                self.deliver_invitation_from(&host);
                // Having a word with somebody whose application is out is how
                // a view gets voiced. Nothing is voiced by anyone who has no
                // view worth the name.
                self.speak_on_initiatives_proposed_by(&host, participant);
            }
            if used_affordance == DefinitionId::new("affordance.read_the_board") {
                self.read_the_noticeboard(participant);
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
    fn record_pargeter_seat_moment(&mut self, participant: SimId, seat: TilePosition) {
        let witnesses = self
            .residents
            .keys()
            .copied()
            .filter(|resident| {
                *resident != participant && self.resident_is_present_at(*resident, seat)
            })
            .collect::<Vec<_>>();
        // The participant's own memory is about themselves; each witness holds
        // one about him, which is what makes the entries directional.
        let own = self.social_outcomes.took_pargeter_seat.clone();
        self.record_moment(
            participant,
            participant,
            ClientPerception::TookPargeterSeat,
            &own,
        );
        let seen = self.social_outcomes.witnessed_pargeter_seat.clone();
        for witness in &witnesses {
            self.record_moment(
                *witness,
                participant,
                ClientPerception::WitnessedPargeterSeat,
                &seen,
            );
        }
        self.household_knowledge
            .insert(HouseholdKnowledge::PargeterSeatCustom);
        self.emit(WorldEventKind::PargeterSeatTaken {
            participant,
            witnessed_by: witnesses,
        });
    }

    /// Turns one observer's take on an event into an episodic memory and the
    /// directional relationship entries it moves. The memory fades; the entries
    /// it wrote outlast it.
    fn record_moment(
        &mut self,
        observer: SimId,
        about: SimId,
        perception: ClientPerception,
        outcome: &SocialOutcomeDefinition,
    ) {
        self.moments.insert(
            observer,
            Moment {
                perception,
                expires_tick: self.tick + u64::from(outcome.moment_ticks),
            },
        );
        self.memories.entry(observer).or_default().push(Memory {
            perception,
            about,
            formed_tick: self.tick,
            salience: outcome.salience,
        });
        let entry = self.relationships.entry((observer, about)).or_default();
        for change in &outcome.relationship {
            let score = entry.entry(change.dimension).or_insert(0);
            *score = score.saturating_add(change.delta);
        }
        // Seeing somebody else do it is grounds for an opinion about them.
        // Being the one who did it is not grounds for an opinion about
        // yourself, so a memory about oneself feeds no belief.
        if observer != about {
            self.record_belief_evidence(observer, about, BeliefTopic::Inconsiderate, perception);
        }
    }

    /// Adds one incident to what an observer thinks of somebody, raising their
    /// confidence and retaining the grounds for it.
    pub(crate) fn record_belief_evidence(
        &mut self,
        observer: SimId,
        about: SimId,
        topic: BeliefTopic,
        perception: ClientPerception,
    ) {
        let gain = self.social_outcomes.disapproval.confidence_per_evidence;
        let tick = self.tick;
        let belief = self
            .beliefs
            .entry((observer, about, topic))
            .or_insert_with(|| Belief {
                about,
                topic,
                evidence: Vec::new(),
                confidence: 0,
                trend: BeliefTrend::Steady,
                labelled: false,
            });
        belief.evidence.push(BeliefEvidence { tick, perception });
        belief.confidence = belief.confidence.saturating_add(gain).min(100);
    }

    /// Ebbs every belief a little, records whether it is hardening or
    /// softening, and applies or lifts its label under the two thresholds.
    fn settle_beliefs(&mut self) {
        let definition = self.social_outcomes.disapproval.clone();
        for belief in self.beliefs.values_mut() {
            let before = belief.confidence;
            belief.confidence = belief
                .confidence
                .saturating_sub(definition.confidence_decay_per_tick);
            belief.trend = match belief.confidence.cmp(&before) {
                std::cmp::Ordering::Greater => BeliefTrend::Hardening,
                std::cmp::Ordering::Equal => BeliefTrend::Steady,
                std::cmp::Ordering::Less => BeliefTrend::Softening,
            };
            belief.labelled = label_applies(belief.confidence, belief.labelled, &definition);
        }
        // A belief with nothing left behind it is no longer held at all.
        self.beliefs
            .retain(|_, belief| belief.confidence > 0 || belief.labelled);
    }

    /// Whether one resident currently labels another.
    #[must_use]
    pub fn holds_label(&self, observer: SimId, about: SimId, topic: BeliefTopic) -> bool {
        self.beliefs
            .get(&(observer, about, topic))
            .is_some_and(|belief| belief.labelled)
    }

    /// The labels a resident currently applies to other people.
    #[must_use]
    pub fn labels_held_by(&self, observer: SimId) -> Vec<&Belief> {
        self.beliefs
            .iter()
            .filter(|((holder, _, _), belief)| *holder == observer && belief.labelled)
            .map(|(_, belief)| belief)
            .collect()
    }

    /// Where a resident intends to stand at the event they committed to.
    #[must_use]
    pub fn commitment_destination(&self, resident: SimId) -> Option<TilePosition> {
        self.commitments
            .get(&resident)
            .map(|commitment| commitment.destination)
    }

    /// Drains salience from every memory and drops those that have run out. A
    /// lapsed memory leaves its relationship entries behind, so an evening can
    /// be forgotten while the residue of it remains.
    fn fade_memories(&mut self) {
        let tick = self.tick;
        // A moment is over when its window closes, whatever else is happening.
        self.moments.retain(|_, moment| moment.expires_tick > tick);

        let outcomes = &self.social_outcomes;
        let traits = &self.traits;
        self.memories.retain(|resident, memories| {
            let weights = traits.get(resident).map(Vec::as_slice).unwrap_or_default();
            memories.retain_mut(|memory| {
                let authored = outcomes.decay_for(memory.perception).unwrap_or(1);
                memory.salience = memory
                    .salience
                    .saturating_sub(weighted_decay(authored, weights));
                memory.salience > 0
            });
            !memories.is_empty()
        });
    }

    /// A resident's memories, sharpest first.
    #[must_use]
    pub fn memories(&self, resident: SimId) -> Vec<Memory> {
        let mut memories = self.memories.get(&resident).cloned().unwrap_or_default();
        memories.sort_by(|left, right| {
            right
                .salience
                .cmp(&left.salience)
                .then(right.formed_tick.cmp(&left.formed_tick))
        });
        memories
    }

    /// What one resident holds about another, if anything.
    #[must_use]
    pub fn relationship(
        &self,
        observer: SimId,
        subject: SimId,
    ) -> Option<&BTreeMap<RelationshipDimension, i16>> {
        self.relationships.get(&(observer, subject))
    }

    /// Whether a resident shares a place with a tile, and so is close enough to
    /// see what happens there. Co-presence is membership of the same authored
    /// place, not proximity in coordinates.
    fn resident_is_present_at(&self, resident: SimId, tile: TilePosition) -> bool {
        self.resident_position(resident)
            .is_some_and(|position| position.place == tile.place)
    }

    /// What an authored affordance does for a need, if anything.
    pub(crate) fn authored_recovery(
        &self,
        object: &DefinitionId,
        affordance: &DefinitionId,
    ) -> Option<NeedRecoveryDefinition> {
        self.objects
            .get(object)
            .and_then(|object| {
                object
                    .affordances
                    .iter()
                    .find(|candidate| candidate.id == *affordance)
            })
            .and_then(|affordance| affordance.recovers)
    }

    /// What an authored affordance puts back, if anything.
    fn authored_restock(
        &self,
        object: &DefinitionId,
        affordance: &DefinitionId,
    ) -> Option<RestockDefinition> {
        self.objects
            .get(object)
            .and_then(|object| {
                object
                    .affordances
                    .iter()
                    .find(|candidate| candidate.id == *affordance)
            })
            .and_then(|affordance| affordance.restocks.clone())
    }

    /// Brings a cupboard up to the authored levels. Never down: coming home
    /// with the shopping does not throw away what was already in the larder.
    fn restock_cupboard(&mut self, shopper: SimId, restock: &RestockDefinition) {
        let held = self.stocks.entry(restock.cupboard.clone()).or_default();
        let mut brought = 0u16;
        for stack in &restock.levels {
            let there = held.entry(stack.item.clone()).or_insert(0);
            if *there < stack.count {
                brought = brought.saturating_add(u16::from(stack.count - *there));
                *there = stack.count;
            }
        }
        if brought == 0 {
            return;
        }
        self.emit(WorldEventKind::CupboardRestocked {
            shopper,
            cupboard: restock.cupboard.clone(),
            brought,
        });
    }

    pub(crate) fn recover_need(&mut self, resident: SimId, recovery: NeedRecoveryDefinition) {
        let Some(value) = self.needs.get_mut(&(resident, recovery.need)).map(|need| {
            need.value = need.value.saturating_sub(recovery.amount);
            need.value
        }) else {
            return;
        };
        self.emit(WorldEventKind::NeedRecovered {
            resident,
            need: recovery.need,
            value,
        });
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
            if let Some(task) = state.player_task
                && !state.approach
            {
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
            if let Some(task) = state.player_task
                && !state.approach
            {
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

    pub(crate) fn emit(&mut self, kind: WorldEventKind) {
        let event = WorldEvent {
            tick: self.tick,
            kind,
        };
        self.event_ledger.push(event.clone());
        self.pending_events.push(event);
    }

    /// Whether a tile can be entered: inside a place, not walled off, and not
    /// filled by a solid fixture. Furniture shapes a route through a room
    /// rather than being scenery walked over.
    fn is_walkable(&self, position: TilePosition) -> bool {
        map_tile_is_walkable(&self.map, position) && !self.solid_tiles.contains(&position)
    }

    fn portal_between(&self, from: TilePosition, to: TilePosition) -> Option<&PortalDefinition> {
        self.map.portals.iter().find(|portal| {
            (portal.from == from && portal.to == to) || (portal.to == from && portal.from == to)
        })
    }

    fn neighbours(&self, position: TilePosition) -> Vec<TilePosition> {
        let mut neighbours = [
            TilePosition {
                place: position.place,
                x: position.x - 1,
                y: position.y,
            },
            TilePosition {
                place: position.place,
                x: position.x + 1,
                y: position.y,
            },
            TilePosition {
                place: position.place,
                x: position.x,
                y: position.y - 1,
            },
            TilePosition {
                place: position.place,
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
        from.x.abs_diff(to.x) + from.y.abs_diff(to.y) + u32::from(from.place != to.place)
    }
}
