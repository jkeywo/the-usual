//! Choosing what to do, and doing it.
//!
//! Everything a person might want — a bodily need, an accepted commitment —
//! is an intention, scored against every other one each tick through an
//! authored curve. The winner's conduct slot is answered by the conduct stack,
//! and the plan that comes back is executed as a stack of frames so a step can
//! expand into another plan or ask the stack again.
//!
//! Two earlier rules are gone rather than moved: a commitment no longer
//! outranks appetite by fiat, and a belief no longer reaches behaviour through
//! a special case in venue-tile choice. Both are now scores on one table.

use std::collections::BTreeMap;

use crate::*;

/// Where a plan has got to. Steps are issued once and then waited on, so the
/// engine can tell "not started" from "in flight" without inspecting the
/// execution engine's internals.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub(crate) enum StepState {
    NotStarted,
    InFlight,
}

/// One level of an expanding plan.
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub(crate) struct PlanFrame {
    pub(crate) plan: DefinitionId,
    pub(crate) step: usize,
    pub(crate) state: StepState,
}

/// A plan a resident is presently working through.
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub(crate) struct ActivePlan {
    /// Why they are doing it, which is what the client reports and what
    /// hysteresis is keyed on.
    pub(crate) intention: DefinitionId,
    pub(crate) frames: Vec<PlanFrame>,
    pub(crate) band: ActionBand,
    pub(crate) priority: i32,
}

/// How deep a plan may expand before the simulation gives up. A plan that
/// decomposes into itself is a content mistake, and an unbounded loop would
/// hang the tick rather than report it.
const MAX_PLAN_DEPTH: usize = 8;

impl Simulation {
    /// Scores every intention for every resident, chooses each one's best, and
    /// advances the plan it produced.
    pub(crate) fn run_autonomy(&mut self) {
        let residents = self.residents.keys().copied().collect::<Vec<_>>();
        for resident in residents {
            self.choose_intention(resident);
            self.advance_plan(resident);
        }
    }

    /// The score of one intention for one resident, or `None` when it does not
    /// apply to them at all — a need they do not have, a commitment they never
    /// accepted.
    pub(crate) fn score_intention(
        &self,
        resident: SimId,
        definition: &IntentionDefinition,
    ) -> Option<i32> {
        let input = match definition.source {
            IntentionSource::Need(kind) => i32::from(self.needs.get(&(resident, kind))?.value),
            IntentionSource::CommitmentDue => {
                let commitment = self.commitments.get(&resident)?;
                // Minutes until the hour, going negative once it has passed so
                // a curve can make lateness press harder than anticipation.
                i32::try_from(commitment.active_from.minute_of_day()).ok()?
                    - i32::try_from(self.time_of_day().minute_of_day()).ok()?
            }
        };
        let mut score = definition.curve.score(input);
        for modifier in &definition.modifiers {
            if self.modifier_holds(resident, modifier.when) {
                score += modifier.delta;
            }
        }
        // Staying with what you started, so a rival that is barely ahead does
        // not pull somebody off something halfway done.
        if self
            .active_plans
            .get(&resident)
            .is_some_and(|plan| plan.intention == definition.id)
        {
            score += definition.commitment_bonus;
        }
        Some(score)
    }

    fn modifier_holds(&self, resident: SimId, condition: ModifierCondition) -> bool {
        match condition {
            ModifierCondition::AnotherAttendeeIsDisapprovedOf => {
                self.commitments.keys().any(|other| {
                    *other != resident
                        && self.holds_label(resident, *other, BeliefTopic::Inconsiderate)
                })
            }
        }
    }

    /// Picks the resident's best-scoring intention and, if it has changed,
    /// resolves its conduct slot into a fresh plan.
    fn choose_intention(&mut self, resident: SimId) {
        let best = self
            .intention_definitions
            .iter()
            .filter_map(|definition| {
                self.score_intention(resident, definition)
                    .map(|score| (score, definition.clone()))
            })
            // Ties break on the authored order, so the choice is deterministic
            // rather than dependent on how the table happens to iterate.
            .max_by(|left, right| left.0.cmp(&right.0))
            .filter(|(score, _)| *score > 0);

        let Some((_, definition)) = best else {
            // Nothing wanted. An in-flight plan is left to finish rather than
            // abandoned mid-step, which would strand its claims.
            return;
        };
        if self
            .active_plans
            .get(&resident)
            .is_some_and(|plan| plan.intention == definition.id)
        {
            return;
        }
        // A new intention takes over. Whatever the old plan was doing is left
        // to the ordinary safe-boundary machinery.
        let urgent = self.intention_is_urgent(resident, &definition);
        let Some(plan) = self.resolve_conduct(resident, &definition.conduct) else {
            return;
        };
        let priority = self
            .plan_definitions
            .get(&plan)
            .map_or(0, |definition| definition.priority);
        self.active_plans.insert(
            resident,
            ActivePlan {
                intention: definition.id.clone(),
                frames: vec![PlanFrame {
                    plan,
                    step: 0,
                    state: StepState::NotStarted,
                }],
                band: if urgent {
                    ActionBand::Urgent
                } else {
                    ActionBand::Autonomous
                },
                priority,
            },
        );
    }

    /// Whether the need behind an intention has crossed its urgent threshold.
    /// Only a bodily need escalates; a commitment presses but never overrides.
    fn intention_is_urgent(&self, resident: SimId, definition: &IntentionDefinition) -> bool {
        let IntentionSource::Need(kind) = definition.source else {
            return false;
        };
        self.needs
            .get(&(resident, kind))
            .is_some_and(|need| need.value >= need.urgent_at)
    }

    /// Asks the conduct stack how this person does a thing. Contextual
    /// conducts answer before persistent ones and persistent before intrinsic;
    /// within a layer, the highest priority wins.
    pub(crate) fn resolve_conduct(
        &self,
        resident: SimId,
        slot: &DefinitionId,
    ) -> Option<DefinitionId> {
        let held = self.conducts_of.get(&resident)?;
        held.iter()
            .filter_map(|id| self.conduct_definitions.get(id))
            .flat_map(|conduct| {
                conduct
                    .methods
                    .iter()
                    .filter(|method| method.slot == *slot)
                    .map(move |method| (conduct.layer, method.priority, method.plan.clone()))
            })
            .max_by(|left, right| left.0.cmp(&right.0).then(left.1.cmp(&right.1)))
            .map(|(_, _, plan)| plan)
    }

    /// Works the resident's plan forward by as much as this tick allows.
    fn advance_plan(&mut self, resident: SimId) {
        let Some(plan) = self.active_plans.get(&resident) else {
            return;
        };
        let urgent = plan.band == ActionBand::Urgent;
        // Autonomy yields entirely to a player order unless the need behind it
        // has become urgent, in which case the queue head is paused instead.
        if self.resident_has_player_queue(resident) {
            if !urgent {
                // A player order owns the resident until their queue drains,
                // so autonomous work in flight stands down rather than merely
                // declining to start. A walk can stop where it is; a use is
                // left to finish at its own safe boundary, because abandoning
                // it mid-way would strand its claims. The step is reset, so
                // the plan picks up again once the player is done.
                if self
                    .go_to
                    .get(&resident)
                    .is_some_and(|state| state.player_task.is_none())
                {
                    self.go_to.remove(&resident);
                    self.restart_step(resident);
                }
                return;
            }
            if !self.resident_engaged_with_plan(resident) {
                self.pause_player_head_for_urgent(resident);
            }
        }

        for _ in 0..MAX_PLAN_DEPTH {
            let Some(frame) = self
                .active_plans
                .get(&resident)
                .and_then(|p| p.frames.last())
            else {
                self.active_plans.remove(&resident);
                return;
            };
            let (plan_id, index, state) = (frame.plan.clone(), frame.step, frame.state);
            let step = self
                .plan_definitions
                .get(&plan_id)
                .and_then(|definition| definition.steps.get(index))
                .cloned();

            let Some(step) = step else {
                // This plan is finished; hand back to whatever expanded it.
                self.pop_plan_frame(resident);
                continue;
            };

            match step {
                PlanStep::Plan { plan } => {
                    self.push_plan_frame(resident, plan);
                }
                PlanStep::Conduct { slot } => {
                    let Some(plan) = self.resolve_conduct(resident, &slot) else {
                        // Nothing answers this. Abandoning is the honest
                        // outcome; the intention will be scored again next
                        // tick and may pick something else.
                        self.active_plans.remove(&resident);
                        return;
                    };
                    self.push_plan_frame(resident, plan);
                }
                PlanStep::GoTo { tile } => {
                    if self.step_is_settled(resident, state, |simulation| {
                        let band = simulation.plan_band(resident);
                        let priority = simulation.plan_priority(resident);
                        simulation.begin_go_to_banded(resident, tile, priority, band, None);
                    }) {
                        self.advance_step(resident);
                        continue;
                    }
                    return;
                }
                PlanStep::Use { object, affordance } => {
                    let settled = self.step_is_settled(resident, state, |simulation| {
                        let Some(target) = simulation
                            .objects
                            .get(&object)
                            .map(|object| object.position)
                        else {
                            return;
                        };
                        let Some(destination) = simulation.use_approach_tile(resident, target)
                        else {
                            return;
                        };
                        let band = simulation.plan_band(resident);
                        let priority = simulation.plan_priority(resident);
                        if simulation.resident_position(resident) != Some(destination) {
                            simulation.begin_go_to_banded(
                                resident,
                                destination,
                                priority,
                                band,
                                None,
                            );
                            return;
                        }
                        simulation.begin_use_object_banded(
                            resident,
                            &object,
                            &affordance,
                            priority,
                            band,
                            None,
                        );
                    });
                    if settled {
                        // Arriving is not using. The step only completes once
                        // the resident is standing where they need to be and
                        // has finished the use itself.
                        if self.use_step_is_done(resident, &object, &affordance) {
                            self.advance_step(resident);
                            continue;
                        }
                        // They have arrived but not yet used it. Re-issue in
                        // the same tick rather than waiting for the next one,
                        // or every approach would cost a tick of standing
                        // about in front of the thing.
                        self.restart_step(resident);
                        continue;
                    }
                    return;
                }
            }
        }
    }

    /// Whether a step that was issued has finished doing whatever it started.
    /// A step is settled when the resident is neither walking nor using.
    fn step_is_settled(
        &mut self,
        resident: SimId,
        state: StepState,
        issue: impl FnOnce(&mut Self),
    ) -> bool {
        if state == StepState::NotStarted {
            issue(self);
            self.mark_step_in_flight(resident);
            return false;
        }
        !self.go_to.contains_key(&resident)
            && !self.active_object_uses.contains_key(&resident)
            && !self
                .use_requests
                .iter()
                .any(|request| request.resident == resident)
    }

    /// Whether the resident has actually completed this use, as opposed to
    /// merely having stopped walking towards it.
    fn use_step_is_done(
        &self,
        resident: SimId,
        object: &DefinitionId,
        affordance: &DefinitionId,
    ) -> bool {
        self.event_ledger.iter().rev().take(24).any(|event| {
            matches!(
                &event.kind,
                WorldEventKind::ObjectUseCompleted {
                    resident: who,
                    object: used,
                    affordance: how,
                } if *who == resident && used == object && how == affordance
            )
        })
    }

    fn plan_band(&self, resident: SimId) -> ActionBand {
        self.active_plans
            .get(&resident)
            .map_or(ActionBand::Autonomous, |plan| plan.band)
    }

    fn plan_priority(&self, resident: SimId) -> i32 {
        self.active_plans
            .get(&resident)
            .map_or(0, |plan| plan.priority)
    }

    /// Whether the work in flight for a resident belongs to their own plan
    /// rather than to a player order. Autonomous work carries no player task,
    /// which is what tells the two apart — without the distinction an urgent
    /// need would mistake the player's walk for its own and never preempt it.
    fn resident_engaged_with_plan(&self, resident: SimId) -> bool {
        if self
            .go_to
            .get(&resident)
            .is_some_and(|state| state.player_task.is_none())
        {
            return true;
        }
        self.active_object_uses
            .get(&resident)
            .is_some_and(|active| active.player_task.is_none())
    }

    fn mark_step_in_flight(&mut self, resident: SimId) {
        if let Some(frame) = self
            .active_plans
            .get_mut(&resident)
            .and_then(|plan| plan.frames.last_mut())
        {
            frame.state = StepState::InFlight;
        }
    }

    fn restart_step(&mut self, resident: SimId) {
        if let Some(frame) = self
            .active_plans
            .get_mut(&resident)
            .and_then(|plan| plan.frames.last_mut())
        {
            frame.state = StepState::NotStarted;
        }
    }

    fn advance_step(&mut self, resident: SimId) {
        if let Some(frame) = self
            .active_plans
            .get_mut(&resident)
            .and_then(|plan| plan.frames.last_mut())
        {
            frame.step += 1;
            frame.state = StepState::NotStarted;
        }
    }

    fn push_plan_frame(&mut self, resident: SimId, plan: DefinitionId) {
        if let Some(active) = self.active_plans.get_mut(&resident) {
            if active.frames.len() >= MAX_PLAN_DEPTH {
                active.frames.clear();
                return;
            }
            active.frames.push(PlanFrame {
                plan,
                step: 0,
                state: StepState::NotStarted,
            });
        }
    }

    fn pop_plan_frame(&mut self, resident: SimId) {
        let Some(active) = self.active_plans.get_mut(&resident) else {
            return;
        };
        active.frames.pop();
        if let Some(parent) = active.frames.last_mut() {
            parent.step += 1;
            parent.state = StepState::NotStarted;
        }
    }

    /// The display name of what a resident is presently trying to do.
    #[must_use]
    pub fn intention_label(&self, resident: SimId) -> Option<&str> {
        let active = self.active_plans.get(&resident)?;
        self.intention_definitions
            .iter()
            .find(|definition| definition.id == active.intention)
            .map(|definition| definition.display_name.as_str())
    }

    /// Every intention that applies to a resident with its current score,
    /// strongest first. Exposed for the developer view and for tests.
    #[must_use]
    pub fn intention_scores(&self, resident: SimId) -> Vec<(DefinitionId, i32)> {
        let mut scored = self
            .intention_definitions
            .iter()
            .filter_map(|definition| {
                self.score_intention(resident, definition)
                    .map(|score| (definition.id.clone(), score))
            })
            .collect::<Vec<_>>();
        scored.sort_by(|left, right| right.1.cmp(&left.1).then(left.0.cmp(&right.0)));
        scored
    }
}

/// Checks at load that every intention a person can hold has an answer.
///
/// Conduct resolution happens at runtime so a contextual conduct can change
/// the answer, but that would otherwise turn a missing method into a resident
/// who silently wants something and never acts. This asks the question once,
/// up front, while there is still somebody to tell.
pub(crate) fn validate_conducts_answer_every_intention(
    person: &PersonDefinition,
    intentions: &[IntentionDefinition],
    conducts: &BTreeMap<DefinitionId, ConductAsset>,
    plans: &BTreeMap<DefinitionId, PlanAsset>,
) -> Result<(), ContentError> {
    for intention in intentions {
        // Only the intentions this person can actually hold.
        if let IntentionSource::Need(kind) = intention.source
            && !person.needs.iter().any(|need| need.kind == kind)
        {
            continue;
        }
        let answered = person
            .conducts
            .iter()
            .filter_map(|id| conducts.get(id))
            .any(|conduct| {
                conduct
                    .methods
                    .iter()
                    .any(|method| method.slot == intention.conduct)
            });
        if !answered {
            return Err(ContentError::NoConductAnswersIntention {
                person: person.id.clone(),
                intention: intention.id.clone(),
                slot: intention.conduct.clone(),
            });
        }
    }
    // Every plan a conduct offers must name fixtures that exist, or the
    // failure surfaces mid-evening as somebody standing still.
    for conduct in person.conducts.iter().filter_map(|id| conducts.get(id)) {
        for method in &conduct.methods {
            if !plans.contains_key(&method.plan) {
                return Err(ContentError::MissingNeedPlan {
                    conduct: conduct.id.clone(),
                    plan: method.plan.clone(),
                });
            }
        }
    }
    Ok(())
}

/// Indexes the authored plan and conduct tables for runtime lookup.
pub(crate) fn index_definitions<T: Clone>(
    items: &[T],
    key: impl Fn(&T) -> DefinitionId,
) -> BTreeMap<DefinitionId, T> {
    items.iter().map(|item| (key(item), item.clone())).collect()
}
