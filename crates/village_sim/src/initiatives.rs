//! Village situations larger than one person.
//!
//! An initiative is a graph of stages that advances when a stage's authored
//! condition is met — enough support, enough opposition, or a date arriving —
//! rather than by a script deciding what happens next. Neglect is therefore an
//! outcome: a licensing meeting that nobody spoke at resolves the matter just
//! as surely as a campaign would.
//!
//! Nobody stores an opinion they were given. Where a resident stands is worked
//! out from the relationship ledger and the labels the belief model produced,
//! so changing somebody's mind means changing their experience of the people
//! involved rather than setting a field.

use std::collections::BTreeMap;

use crate::*;

/// How an initiative is going, and who has said what.
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub(crate) struct InitiativeState {
    pub(crate) stage: DefinitionId,
    /// Who has spoken, and which way. One villager, one voice: speaking again
    /// does not count twice.
    pub(crate) spoken: BTreeMap<SimId, Stance>,
}

/// Which way somebody came down.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub enum Stance {
    For,
    Against,
}

/// The strength of feeling below which somebody simply has no view. Having met
/// nobody involved leaves you with nothing to say, rather than with a neutral
/// opinion that still counts as a body in the room.
const INDIFFERENCE: i32 = 8;

impl Simulation {
    /// How strongly a resident feels about an initiative: positive for,
    /// negative against, and near zero when they have no view worth the name.
    ///
    /// It is read from what they already hold about the proposer — the ledger
    /// the corner seat wrote to, and the labels the belief model settled on —
    /// so it is never stored and never assigned.
    #[must_use]
    pub fn stance_strength(&self, resident: SimId, initiative: &DefinitionId) -> i32 {
        let Some(definition) = self.initiative_definitions.get(initiative) else {
            return 0;
        };
        let Some(proposer) = self.resident_by_definition(&definition.proposer) else {
            return 0;
        };
        if proposer == resident {
            // Your own application is not something you have views about; it
            // is something you are doing.
            return 0;
        }
        let mut feeling = 0;
        if let Some(held) = self.relationship(resident, proposer) {
            for (dimension, score) in held {
                feeling += match dimension {
                    RelationshipDimension::Respect
                    | RelationshipDimension::Affection
                    | RelationshipDimension::Trust => i32::from(*score),
                    RelationshipDimension::Grievance => -i32::from(*score),
                    // Familiarity says you know them, not that you like them.
                    _ => 0,
                };
            }
        }
        // A settled bad opinion outweighs the arithmetic that produced it,
        // because a label is what somebody has actually concluded rather than
        // a running total. It is deliberately heavy enough to turn ordinary
        // regard around: having decided the man is inconsiderate, a villager
        // does not go on backing his application because he was once civil.
        if self.holds_label(resident, proposer, BeliefTopic::Inconsiderate) {
            feeling -= 40;
        }
        feeling
    }

    /// Whether a resident has a view worth voicing, and which way.
    #[must_use]
    pub fn stance_of(&self, resident: SimId, initiative: &DefinitionId) -> Option<Stance> {
        let feeling = self.stance_strength(resident, initiative);
        if feeling >= INDIFFERENCE {
            Some(Stance::For)
        } else if feeling <= -INDIFFERENCE {
            Some(Stance::Against)
        } else {
            None
        }
    }

    /// Records that a resident has spoken. One villager, one voice.
    pub(crate) fn speak_on_initiative(&mut self, resident: SimId, initiative: &DefinitionId) {
        let Some(stance) = self.stance_of(resident, initiative) else {
            return;
        };
        let Some(state) = self.initiatives.get_mut(initiative) else {
            return;
        };
        if state.spoken.insert(resident, stance).is_some() {
            return;
        }
        self.emit(WorldEventKind::SpokeOnInitiative {
            resident,
            initiative: initiative.clone(),
            stance,
        });
    }

    /// Voices a view on anything the person just spoken to has proposed.
    pub(crate) fn speak_on_initiatives_proposed_by(&mut self, host: &DefinitionId, speaker: SimId) {
        let theirs = self
            .initiative_definitions
            .values()
            .filter(|initiative| initiative.proposer == *host)
            .map(|initiative| initiative.id.clone())
            .collect::<Vec<_>>();
        for initiative in theirs {
            self.speak_on_initiative(speaker, &initiative);
        }
    }

    /// Advances every initiative whose current stage has a condition that now
    /// holds. Conditions are tried in authored order, so an earlier edge wins
    /// a tie and the graph stays deterministic.
    pub(crate) fn advance_initiatives(&mut self) {
        let now = self.time_of_day();
        let live = self.initiatives.keys().cloned().collect::<Vec<_>>();
        for id in live {
            let Some(definition) = self.initiative_definitions.get(&id).cloned() else {
                continue;
            };
            let Some(state) = self.initiatives.get(&id) else {
                continue;
            };
            let Some(stage) = definition
                .stages
                .iter()
                .find(|stage| stage.id == state.stage)
            else {
                continue;
            };
            if stage.concluded {
                continue;
            }
            let (support, opposition) = self.voices(&id);
            let next = stage
                .transitions
                .iter()
                .find(|transition| match transition.when {
                    InitiativeCondition::SupportAtLeast(count) => support >= u32::from(count),
                    InitiativeCondition::OppositionAtLeast(count) => opposition >= u32::from(count),
                    InitiativeCondition::OnOrAfter(hour) => {
                        now.minute_of_day() >= hour.minute_of_day()
                    }
                });
            let Some(transition) = next else {
                continue;
            };
            let to = transition.to.clone();
            if let Some(state) = self.initiatives.get_mut(&id) {
                state.stage = to.clone();
            }
            self.emit(WorldEventKind::InitiativeMoved {
                initiative: id.clone(),
                stage: to.clone(),
            });
            // Whatever is now posted becomes readable on the board.
            self.refresh_notices();
        }
    }

    /// How many have spoken each way.
    #[must_use]
    pub fn voices(&self, initiative: &DefinitionId) -> (u32, u32) {
        let Some(state) = self.initiatives.get(initiative) else {
            return (0, 0);
        };
        state
            .spoken
            .values()
            .fold((0, 0), |(for_it, against), stance| match stance {
                Stance::For => (for_it + 1, against),
                Stance::Against => (for_it, against + 1),
            })
    }

    /// The stage an initiative currently sits at.
    #[must_use]
    pub fn initiative_stage(&self, initiative: &DefinitionId) -> Option<DefinitionId> {
        self.initiatives
            .get(initiative)
            .map(|state| state.stage.clone())
    }

    /// Rebuilds what is posted on the noticeboard from the stages initiatives
    /// currently sit at. Only stages that author a notice are public; the rest
    /// of an initiative's state is nobody's business.
    pub(crate) fn refresh_notices(&mut self) {
        let mut posted = Vec::new();
        for (id, state) in &self.initiatives {
            let Some(definition) = self.initiative_definitions.get(id) else {
                continue;
            };
            let Some(stage) = definition.stages.iter().find(|s| s.id == state.stage) else {
                continue;
            };
            if let Some(notice) = &stage.notice {
                posted.push((id.clone(), notice.clone()));
            }
        }
        self.notices = posted;
    }

    /// What is pinned to the noticeboard, in a stable order. This is the whole
    /// of what the village makes public — who privately supports what is not
    /// written on it, so it cannot leak through it either.
    #[must_use]
    pub fn notices(&self) -> &[(DefinitionId, String)] {
        &self.notices
    }

    /// Whether the household have read a notice, and so may be shown it.
    #[must_use]
    pub fn household_knows_of(&self, initiative: &DefinitionId) -> bool {
        self.read_notices.contains(initiative)
    }

    /// Records that somebody read the board. What they learn is what is on it.
    pub(crate) fn read_the_noticeboard(&mut self, resident: SimId) {
        if self.outsiders.contains(&resident) {
            return;
        }
        let posted = self
            .notices
            .iter()
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>();
        for id in posted {
            if self.read_notices.insert(id.clone()) {
                self.emit(WorldEventKind::NoticeRead {
                    resident,
                    initiative: id,
                });
            }
        }
    }
}

/// Arranging things that need more than one person.
///
/// A coordinator hands out roles when an initiative reaches the stage that
/// calls for them. What it hands out is a request and a way of going about it,
/// never a schedule: the role becomes an ordinary intention scored on the same
/// table as hunger and tiredness, so a more pressing need still wins and
/// somebody can simply not turn up.
impl Simulation {
    /// Starts any coordinator whose initiative has reached its stage.
    pub(crate) fn advance_coordinators(&mut self) {
        let waiting = self
            .coordinator_definitions
            .values()
            .filter(|coordinator| !self.started_coordinators.contains(&coordinator.id))
            .filter(|coordinator| {
                self.initiatives
                    .values()
                    .any(|state| state.stage == coordinator.starts_when)
            })
            .cloned()
            .collect::<Vec<_>>();
        for coordinator in waiting {
            self.hand_out_roles(&coordinator);
        }
    }

    /// Gives each role to somebody, in authored order, one each. Only the
    /// household are asked: an outsider keeping their own bar is not somebody
    /// the village can hand a job to.
    fn hand_out_roles(&mut self, coordinator: &CoordinatorDefinition) {
        self.started_coordinators.insert(coordinator.id.clone());
        let mut available = self
            .residents
            .keys()
            .copied()
            .filter(|resident| !self.outsiders.contains(resident))
            .filter(|resident| !self.role_assignments.contains_key(resident))
            .collect::<Vec<_>>()
            .into_iter();
        for role in &coordinator.roles {
            let Some(resident) = available.next() else {
                // Fewer people than jobs. The rest of the roles go unfilled,
                // which is a thing that happens rather than an error.
                break;
            };
            self.role_assignments.insert(resident, role.id.clone());
            // How you fill a role is a conduct like any other, so it goes on
            // the stack rather than into a special execution path.
            let held = self.conducts_of.entry(resident).or_default();
            if !held.contains(&role.conduct) {
                held.push(role.conduct.clone());
            }
            self.emit(WorldEventKind::RoleAccepted {
                resident,
                coordinator: coordinator.id.clone(),
                role: role.id.clone(),
            });
        }
    }

    /// Takes a role back once its plan has run to the end, along with the
    /// conduct that said how to do it.
    pub(crate) fn discharge_role(&mut self, resident: SimId) {
        let Some(role) = self.role_assignments.remove(&resident) else {
            return;
        };
        let conduct = self
            .coordinator_definitions
            .values()
            .flat_map(|coordinator| &coordinator.roles)
            .find(|definition| definition.id == role)
            .map(|definition| definition.conduct.clone());
        if let Some(conduct) = conduct
            && let Some(held) = self.conducts_of.get_mut(&resident)
        {
            held.retain(|id| *id != conduct);
        }
        self.emit(WorldEventKind::RoleDischarged { resident, role });
    }

    /// The role somebody is holding, if any.
    #[must_use]
    pub fn role_of(&self, resident: SimId) -> Option<&DefinitionId> {
        self.role_assignments.get(&resident)
    }

    /// What a role is called, for showing somebody what they have taken on.
    #[must_use]
    pub fn role_display_name(&self, role: &DefinitionId) -> Option<&str> {
        self.coordinator_definitions
            .values()
            .flat_map(|coordinator| &coordinator.roles)
            .find(|definition| definition.id == *role)
            .map(|definition| definition.display_name.as_str())
    }
}
