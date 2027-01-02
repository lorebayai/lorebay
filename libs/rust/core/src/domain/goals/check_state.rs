use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use chrono::{DateTime, FixedOffset, NaiveDate};
use sea_orm::{DatabaseTransaction, DbErr};
use uuid::Uuid;

use super::pursuit::named_agents;
use super::words::{Names, api_time, person};
use super::{
    GoalAgent, GoalCheck, GoalDecider, GoalError, GoalEvidence, GoalEvidenceFile, GoalFinding,
    GoalFindingSource, GoalInPlace, GoalReading,
};
use crate::domain::agent_file_stores::file_scopes;
use crate::domain::agent_names::{agent_name, agent_names_for, qualified_token_name};
use crate::domain::file_gone::{erased_values_with_by, gone_line};
use crate::domain::key::{KeyKind, format_key};
use crate::domain::notification_reads::format_month_day;
use crate::domain::people::people_names;
use crate::domain::short_links::{LinkKind, short_link};
use crate::domain::space_files::FileVisibility;
use crate::entity::{
    space_agent_file, space_agent_file_version, space_goal, space_goal_finding,
    space_goal_term_check, space_goal_terms,
};
use crate::repository::{
    AgentFileRepository, AgentFileVersionRepository, GoalFindingRepository,
    GoalTermCheckRepository, GoalTermsRepository, MemberRepository, unique_uuids,
};
use crate::{Caller, LibraryState, PersonRef, SpaceRole};

pub(super) const CLAIMED_PASS: &str = "claimed_pass";
pub(super) const FAILED: &str = "failed";
pub(super) const NOT_CHECKED: &str = "not_checked";
pub(super) const PASSED: &str = "passed";
/// A run of failures names the weekday it began while that is less than this long ago.
const WEEKDAY_DAYS: i64 = 7;

/// Why a named decider can't decide now.
#[derive(Clone, Copy, Debug)]
pub(super) enum Absence {
    Left,
    Viewer,
}

/// A goal's findings, with what their checks and words need.
#[derive(Clone, Debug)]
pub(super) struct Board {
    /// The last finding of each check on each wording.
    latest: Vec<space_goal_finding::Model>,
    recent: Vec<space_goal_finding::Model>,
    setters: HashMap<Uuid, space_goal_finding::Model>,
    /// The checks as worded when the findings were recorded.
    pub(super) worded: Vec<space_goal_term_check::Model>,
    agents: HashMap<Uuid, GoalAgent>,
    /// The wording versions that reopening an achieved goal made.
    reopened: Vec<i64>,
    absent: HashMap<Uuid, Absence>,
    evidence_files: HashMap<Uuid, GoalEvidenceFile>,
    owner: Uuid,
    space: String,
    today: NaiveDate,
    as_of: Option<DateTime<FixedOffset>>,
}

impl Board {
    /// Reads the findings behind a goal's checks at a terms version, and `named` ones beside them.
    pub(super) async fn load(
        (tx, state, caller): (&DatabaseTransaction, &LibraryState, Option<&Caller>),
        row: &space_goal::Model,
        space_name: &str,
        (checks, version, mut deciders): (&[space_goal_term_check::Model], i64, Vec<Uuid>),
        named: &[space_goal_finding::Model],
    ) -> Result<Self, GoalError> {
        let repository = GoalFindingRepository::builder().connection(tx).build();
        let bounds = super::periods::finding_bounds(tx, &[row.id], state.read_time()).await?;
        let bound = bounds.get(&row.id).copied();
        let latest = repository.latest_by_wording(row.id, bound).await?;
        let shown = state.settings().core.check_findings_shown;
        let mut recent = repository.recent(row.id, version, shown).await?;
        recent.retain(|r| {
            bound.is_none_or(|(from, through)| (from..=through).contains(&r.created_at))
        });
        let ids: Vec<_> = latest
            .iter()
            .filter_map(|finding| finding.state_finding_id)
            .collect();
        let setters: HashMap<_, _> = repository
            .by_ids(&unique_uuids(&ids))
            .await?
            .into_iter()
            .map(|finding| (finding.id, finding))
            .collect();
        let shown = || recent.iter().chain(setters.values()).chain(named);
        let worded = load_wordings(tx, row.id, shown()).await?;
        let reopened = reopened_versions(tx, row.id, checks).await?;
        let agents: Vec<_> = shown()
            .flat_map(|f| f.agent_id.into_iter().chain(f.evidence_agent_id))
            .collect();
        let tenant = row.tenant_id.to_string();
        let agents = named_agents(
            (tx, state),
            &tenant,
            &[row.space_id],
            &unique_uuids(&agents),
            caller,
        )
        .await?;
        // A repeat may name the decider of an earlier wording.
        for check in checks.iter().chain(&worded) {
            deciders.extend(check.decider_person_id);
        }
        let absent = absent_deciders(tx, row.space_id, &deciders).await?;
        let file_ids: Vec<_> = shown()
            .filter_map(|finding| finding.evidence_file_id)
            .collect();
        let evidence_files = load_evidence_files(tx, state, &tenant, &file_ids).await?;
        Ok(Self {
            latest,
            recent,
            setters,
            worded,
            agents,
            reopened,
            absent,
            evidence_files,
            owner: row.owner_person_id,
            space: space_name.to_owned(),
            today: state.read_time().date_naive(),
            as_of: None,
        })
    }

    pub(super) async fn load_with_cache(
        (tx, state, caller): (&DatabaseTransaction, &LibraryState, Option<&Caller>),
        (row, space_name): (&space_goal::Model, &str),
        (checks, version, mut deciders): (&[space_goal_term_check::Model], i64, Vec<Uuid>),
        named: &[space_goal_finding::Model],
        cache: &super::cache::GoalCache,
    ) -> Result<Self, GoalError> {
        let bound = cache.finding_bound_at(state.read_time());
        let shown_limit = state.settings().core.check_findings_shown.get() as usize;
        let (latest, recent, setters) = cached_findings(cache, version, bound, shown_limit);
        let shown = || recent.iter().chain(setters.values()).chain(named);
        let versions: HashSet<_> = shown().map(|f| f.wording_version).collect();
        let worded: Vec<_> = cache
            .term_checks
            .iter()
            .filter(|c| versions.contains(&c.version))
            .cloned()
            .collect();
        let reopened = cache.reopened_versions(checks);
        let agent_ids: Vec<_> = shown()
            .flat_map(|f| f.agent_id.into_iter().chain(f.evidence_agent_id))
            .collect();
        let agents = cache.named_agents_in_memory(caller, &unique_uuids(&agent_ids))?;
        for check in checks.iter().chain(&worded) {
            deciders.extend(check.decider_person_id);
        }
        let absent = cache.absent_deciders(&deciders);
        let file_ids: Vec<_> = shown().filter_map(|f| f.evidence_file_id).collect();
        let evidence_files = if file_ids.is_empty() {
            HashMap::new()
        } else {
            load_evidence_files(tx, state, &row.tenant_id.to_string(), &file_ids).await?
        };
        Ok(Self {
            latest,
            recent,
            setters,
            worded,
            agents,
            reopened,
            absent,
            evidence_files,
            owner: row.owner_person_id,
            space: space_name.to_owned(),
            today: state.read_time().date_naive(),
            as_of: None,
        })
    }

    pub(super) fn at(
        &self,
        rows: &[space_goal_finding::Model],
        (from, at): (Option<DateTime<FixedOffset>>, DateTime<FixedOffset>),
        version: i64,
        shown: usize,
    ) -> Self {
        let mut board = self.clone();
        let rows = rows
            .iter()
            .filter(|r| {
                from.is_none_or(|from| r.created_at >= from)
                    && r.created_at <= at
                    && r.wording_version <= version
            })
            .cloned()
            .collect::<Vec<_>>();
        board.latest = latest_findings_by_wording(&rows, (from, at), Some(version));
        board.setters = rows.iter().map(|r| (r.id, r.clone())).collect();
        board.recent = recent_findings(&rows, version, None, shown);
        board.absent.clear();
        board.today = at.date_naive();
        board.as_of = Some(at);
        board
    }

    /// Renames loaded agents for `reader_person`, adding another person's name.
    pub(super) async fn qualify_agents_for(
        &mut self,
        tx: &DatabaseTransaction,
        (tenant, space): (&str, Uuid),
        reader_person: &str,
    ) -> Result<(), GoalError> {
        if self.agents.is_empty() {
            return Ok(());
        }
        let names = agent_names_for(tx, tenant, &[space], reader_person).await?;
        self.qualify_agents_with(&names)
    }

    pub(super) fn qualify_agents_with(
        &mut self,
        names: &HashMap<Uuid, String>,
    ) -> Result<(), GoalError> {
        for (&id, agent) in &mut self.agents {
            agent.name = agent_name(names, id)?;
        }
        Ok(())
    }

    /// The finding that sets a check's state on its current wording, if one does.
    pub(super) fn setter_of(
        &self,
        row: &space_goal_term_check::Model,
    ) -> Result<Option<&space_goal_finding::Model>, GoalError> {
        self.current(row)
            .filter(|finding| finding.state != NOT_CHECKED)
            .map(|finding| self.setter(finding))
            .transpose()
    }

    /// The check's last finding on its current wording.
    fn current(&self, row: &space_goal_term_check::Model) -> Option<&space_goal_finding::Model> {
        self.latest.iter().find(|finding| {
            finding.check_id == row.check_id && finding.wording_version == row.wording_version
        })
    }

    fn finding_evidence_by(
        &self,
        row: &space_goal_finding::Model,
        names: &Names,
        source: &GoalFindingSource,
    ) -> Result<PersonRef, GoalError> {
        let evidence_by = row
            .evidence_agent_id
            .map(|id| {
                self.agent(id)
                    .map(|agent| PersonRef::builder().id(id).name(agent.name.clone()).build())
            })
            .transpose()?
            .unwrap_or_else(|| source.by.clone());
        Ok(
            if let Some((id, (name, person_id))) = row.evidence_token_id.zip(
                row.evidence_token_name
                    .as_deref()
                    .zip(row.evidence_token_person_id),
            ) {
                PersonRef::builder()
                    .id(id)
                    .name(qualified_token_name(name, &person(names, person_id)?.name))
                    .build()
            } else if let Some(token) = &source.token {
                PersonRef::builder()
                    .id(token.id)
                    .name(qualified_token_name(&token.name, &source.by.name))
                    .build()
            } else {
                evidence_by
            },
        )
    }

    /// Every finding whose author the board may name.
    pub(super) fn findings(&self) -> impl Iterator<Item = &space_goal_finding::Model> {
        self.recent.iter().chain(self.setters.values())
    }

    /// Fills in what the findings say about one check.
    pub(super) fn fill(
        &self,
        check: &mut GoalCheck,
        row: &space_goal_term_check::Model,
        names: &Names,
    ) -> Result<(), GoalError> {
        let on = |finding: &&space_goal_finding::Model| finding.check_id == row.check_id;
        let current = self.current(row);
        check.state = current.map_or(NOT_CHECKED, |finding| &finding.state).into();
        check.reset = if check.state == NOT_CHECKED {
            self.latest
                .iter()
                .filter(on)
                .filter(|finding| {
                    finding.wording_version < row.wording_version && finding.state == PASSED
                })
                .max_by_key(|finding| finding.wording_version)
                .map(|finding| {
                    let day = format_month_day(self.setter(finding)?.created_at);
                    Ok::<_, GoalError>(if self.reopened.contains(&row.wording_version) {
                        format!("passed {day} · before it was reopened")
                    } else {
                        format!("passed {day} on version {}", finding.wording_version)
                    })
                })
                .transpose()?
        } else {
            None
        };
        check.decider = row
            .decider_person_id
            .map(|named| self.decider(named, names))
            .transpose()?;
        let setter = self.setter_of(row)?;
        check.state_finding = setter.map(|finding| finding.id);
        check.state_line = match setter {
            Some(setter) => {
                let author = self.author(setter, names)?;
                let checker = self.checker(setter, names)?;
                state_words(
                    setter,
                    self.worded(setter)?,
                    (&author, &checker),
                    self.evidence_name(setter, names)?.as_deref(),
                )?
            }
            None => match &check.reset {
                Some(reset) => reset.clone(),
                None => unchecked_words(row, check.decider.as_ref())?,
            },
        };
        check.findings = self
            .recent
            .iter()
            .filter(on)
            .chain(
                setter.filter(|setter| !self.recent.iter().any(|finding| finding.id == setter.id)),
            )
            .map(|finding| self.finding(finding, names))
            .collect::<Result<_, _>>()?;
        Ok(())
    }

    fn evidence_name(
        &self,
        row: &space_goal_finding::Model,
        names: &Names,
    ) -> Result<Option<String>, GoalError> {
        if let Some((token, person_id)) = row
            .evidence_token_name
            .as_deref()
            .zip(row.evidence_token_person_id)
        {
            return Ok(Some(qualified_token_name(
                token,
                &person(names, person_id)?.name,
            )));
        }
        row.evidence_agent_id
            .map(|id| self.agent(id).map(|agent| agent.name.clone()))
            .transpose()
    }

    pub(super) fn finding(
        &self,
        row: &space_goal_finding::Model,
        names: &Names,
    ) -> Result<GoalFinding, GoalError> {
        let attributed = person(names, row.person_id)?;
        let source = match row.agent_id {
            Some(id) => {
                let agent = self.agent(id)?;
                GoalFindingSource {
                    token: None,
                    by: PersonRef::builder().id(id).name(agent.name.clone()).build(),
                    vendor: (!agent.vendor.is_empty()).then(|| agent.vendor.clone()),
                    sponsor: Some(attributed),
                }
            }
            None => GoalFindingSource {
                token: row
                    .token_id
                    .zip(row.token_name.as_ref())
                    .map(|(id, name)| PersonRef::builder().id(id).name(name.clone()).build()),
                by: attributed,
                vendor: None,
                sponsor: None,
            },
        };
        let evidence_by = self.finding_evidence_by(row, names, &source)?;
        let file = row
            .evidence_file_id
            .and_then(|id| self.evidence_files.get(&id).cloned());
        let evidence = has_evidence(row).then(|| GoalEvidence {
            link: row.evidence_link.clone(),
            note: row.evidence_note.clone(),
            file,
            by: evidence_by,
            at: api_time(row.created_at),
        });
        Ok(GoalFinding {
            id: row.id,
            goal: row.goal_id,
            check: row.check_id,
            wording_version: row.wording_version,
            source,
            independent: row.independent,
            verdict: row.verdict.clone(),
            reading: finding_reading(row),
            sets_state: row.sets_state,
            evidence,
            recorded_at: api_time(row.created_at),
            words: self.words(row, names)?,
        })
    }

    /// A finding's display line, and the line for its whole run when it ends one.
    pub(super) fn words(
        &self,
        row: &space_goal_finding::Model,
        names: &Names,
    ) -> Result<String, GoalError> {
        let mut words = if let Some(since) = row.failing_since.filter(|_| row.failures > 1) {
            let since = since.to_utc().date_naive();
            let format = if self.as_of.is_none() && (self.today - since).num_days() < WEEKDAY_DAYS {
                "%a"
            } else {
                "%b %-d"
            };
            format!("Failed {}× since {}", row.failures, since.format(format))
        } else {
            self.entry_words(row, names)?
        };
        if row.agent_id.is_some() && !has_evidence(row) {
            words.push_str(" · no evidence linked");
        }
        Ok(words)
    }

    /// How one finding reads apart from any run of failures it ends.
    pub(super) fn entry_words(
        &self,
        row: &space_goal_finding::Model,
        names: &Names,
    ) -> Result<String, GoalError> {
        let worded = self.worded(row)?;
        let author = self.author(row, names)?;
        let newer_reading = row
            .reading_value
            .zip(row.reading_unit.as_ref())
            .filter(|_| row.state_finding_id.is_some_and(|setter| setter != row.id));
        Ok(if worded.kind == "judgment" && !row.sets_state {
            let is = if row.verdict == FAILED {
                "it isn't"
            } else {
                "it's"
            };
            format!("{author} says {is} ready")
        } else if let Some((value, unit)) = newer_reading {
            let day = format_month_day(row.created_at);
            format!("{author} reports {value} {unit} · {day}")
        } else {
            state_words(
                row,
                worded,
                (&author, &self.checker(row, names)?),
                self.evidence_name(row, names)?.as_deref(),
            )?
        })
    }

    /// The check as worded when the finding was recorded.
    pub(super) fn worded(
        &self,
        finding: &space_goal_finding::Model,
    ) -> Result<&space_goal_term_check::Model, GoalError> {
        self.worded
            .iter()
            .find(|row| row.check_id == finding.check_id && row.version == finding.wording_version)
            .ok_or_else(|| anyhow::anyhow!("Missing the finding's check").into())
    }

    pub(super) fn author(
        &self,
        finding: &space_goal_finding::Model,
        names: &Names,
    ) -> Result<String, GoalError> {
        Ok(match finding.agent_id {
            Some(id) => self.agent(id)?.name.clone(),
            None => {
                let person = person(names, finding.person_id)?.name;
                finding.token_name.as_deref().map_or_else(
                    || person.clone(),
                    |token| qualified_token_name(token, &person),
                )
            }
        })
    }

    /// Who a `checked this` line names: a person, or an agent with its vendor.
    fn checker(
        &self,
        finding: &space_goal_finding::Model,
        names: &Names,
    ) -> Result<String, GoalError> {
        Ok(match finding.agent_id {
            Some(id) => self.agent(id)?.label(),
            None => {
                let person = person(names, finding.person_id)?.name;
                finding.token_name.as_deref().map_or_else(
                    || person.clone(),
                    |token| qualified_token_name(token, &person),
                )
            }
        })
    }

    /// The name of the person who decides a judgment check now.
    pub(super) fn deciding_name(
        &self,
        row: &space_goal_term_check::Model,
        names: &Names,
    ) -> Result<String, GoalError> {
        let named = row
            .decider_person_id
            .ok_or_else(|| anyhow::anyhow!("Missing judgment decider"))?;
        Ok(person(names, deciding(named, self.owner, &self.absent))?.name)
    }

    fn agent(&self, id: Uuid) -> Result<&GoalAgent, GoalError> {
        self.agents
            .get(&id)
            .ok_or_else(|| anyhow::anyhow!("Missing finding agent").into())
    }

    fn setter(
        &self,
        finding: &space_goal_finding::Model,
    ) -> Result<&space_goal_finding::Model, GoalError> {
        finding
            .state_finding_id
            .and_then(|id| self.setters.get(&id))
            .ok_or_else(|| anyhow::anyhow!("Missing the finding that set a state").into())
    }

    fn decider(&self, named: Uuid, names: &Names) -> Result<GoalDecider, GoalError> {
        let decider = person(names, named)?;
        Ok(GoalDecider {
            id: decider.id,
            name: decider.name,
            in_place: self.in_place(named, names)?,
        })
    }

    pub(super) fn in_place(
        &self,
        named: Uuid,
        names: &Names,
    ) -> Result<Option<GoalInPlace>, GoalError> {
        self.absent
            .get(&named)
            .map(|absence| {
                let decider = person(names, named)?;
                let by = person(names, self.owner)?;
                let why = match absence {
                    Absence::Left => format!("{} left {}", decider.name, self.space),
                    Absence::Viewer => {
                        format!("{} became a Viewer of {}", decider.name, self.space)
                    }
                };
                let words = format!("{} decides in {}'s place · {why}", by.name, decider.name);
                Ok::<_, GoalError>(GoalInPlace { by, words })
            })
            .transpose()
    }
}

/// The named deciders who are no longer Contributors or higher in the space.
pub(super) async fn absent_deciders(
    tx: &DatabaseTransaction,
    space: Uuid,
    named: &[Uuid],
) -> Result<HashMap<Uuid, Absence>, DbErr> {
    let named = unique_uuids(named);
    let members = MemberRepository::builder()
        .connection(tx)
        .build()
        .active_sponsors_in_spaces(&[space], &named)
        .await?;
    Ok(named
        .into_iter()
        .filter_map(|person| {
            let member = members.iter().find(|member| member.account_id == person);
            match member {
                None => Some((person, Absence::Left)),
                Some(member) if member.role == SpaceRole::Viewer.as_str() => {
                    Some((person, Absence::Viewer))
                }
                Some(_) => None,
            }
        })
        .collect())
}

/// The named decider while they can decide, otherwise the goal's owner.
pub(super) fn deciding(named: Uuid, owner: Uuid, absent: &HashMap<Uuid, Absence>) -> Uuid {
    if absent.contains_key(&named) {
        owner
    } else {
        named
    }
}

/// Fills a new finding's state and run of failures from the check's last one on the same wording.
pub(super) fn advance(
    previous: Option<&space_goal_finding::Model>,
    row: &mut space_goal_finding::Model,
) {
    let failed = row.verdict == FAILED;
    // Evidence that sets nothing neither starts nor continues a run of failures.
    let counts = failed && row.sets_state;
    let run = previous.filter(|previous| {
        counts
            && previous.sets_state
            && previous.verdict == FAILED
            && (previous.agent_id, previous.person_id, previous.token_id)
                == (row.agent_id, row.person_id, row.token_id)
    });
    row.failures = if counts {
        run.map_or(0, |run| run.failures) + 1
    } else {
        0
    };
    row.failing_since = counts.then(|| {
        run.and_then(|run| run.failing_since)
            .unwrap_or(row.created_at)
    });
    let (state, setter) = previous.map_or((NOT_CHECKED, None), |previous| {
        (previous.state.as_str(), previous.state_finding_id)
    });
    let next = if !row.sets_state || (!failed && !has_evidence(row)) {
        None
    } else if failed {
        Some(FAILED)
    } else if row.independent {
        Some(PASSED)
    } else {
        matches!(state, NOT_CHECKED | CLAIMED_PASS).then_some(CLAIMED_PASS)
    };
    row.state = next.unwrap_or(state).into();
    row.state_finding_id = next.map_or(setter, |_| Some(row.id));
}

pub(super) fn has_evidence(row: &space_goal_finding::Model) -> bool {
    row.evidence_link.is_some() || row.evidence_note.is_some() || row.evidence_file_id.is_some()
}

async fn load_wordings<'a>(
    tx: &DatabaseTransaction,
    goal_id: Uuid,
    findings: impl Iterator<Item = &'a space_goal_finding::Model>,
) -> Result<Vec<space_goal_term_check::Model>, DbErr> {
    let mut wordings: Vec<_> = findings
        .map(|finding| (goal_id, finding.wording_version))
        .collect();
    wordings.sort_unstable();
    wordings.dedup();
    GoalTermCheckRepository::builder()
        .connection(tx)
        .build()
        .for_versions(&wordings)
        .await
}

async fn load_evidence_files(
    tx: &DatabaseTransaction,
    state: &LibraryState,
    tenant: &str,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, GoalEvidenceFile>, DbErr> {
    use lorebay_storage::{Scope, ScopeKind};
    let unique = unique_uuids(ids);
    if unique.is_empty() {
        return Ok(HashMap::new());
    }
    let files = AgentFileRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&unique)
        .await?;
    let versions = AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .current_for_files(&files)
        .await?;
    let scopes = files
        .iter()
        .flat_map(|file| file_scopes(file.tenant_id, file))
        .chain(versions.values().map(|version| Scope {
            kind: ScopeKind::Version,
            id: version.id,
        }));
    let covered = FileVisibility::load_covered(tx, scopes).await?;
    let removers = load_removers(tx, tenant, &versions).await?;
    Ok(files
        .into_iter()
        .map(|file| {
            let version = versions.get(&file.id);
            let entry = build_evidence_file(state, &file, version, &covered, &removers);
            (file.id, entry)
        })
        .collect())
}

async fn load_removers(
    tx: &DatabaseTransaction,
    tenant: &str,
    versions: &HashMap<Uuid, space_agent_file_version::Model>,
) -> Result<HashMap<String, String>, DbErr> {
    let remover_ids: Vec<_> = versions
        .values()
        .filter_map(|version| version.removed_by)
        .map(|id| id.to_string())
        .collect();
    if remover_ids.is_empty() {
        Ok(HashMap::new())
    } else {
        people_names(tx, tenant, &remover_ids).await
    }
}

fn build_evidence_file(
    state: &LibraryState,
    file: &space_agent_file::Model,
    version: Option<&space_agent_file_version::Model>,
    covered: &HashMap<lorebay_storage::Scope, (&'static str, DateTime<FixedOffset>)>,
    removers: &HashMap<String, String>,
) -> GoalEvidenceFile {
    let removed = FileVisibility::tombstone_at(file, version, covered).map(|(code, at)| {
        let by = version
            .and_then(|v| v.removed_by)
            .and_then(|id| removers.get(&id.to_string()).map(String::as_str));
        let values = erased_values_with_by(None, at, by);
        gone_line(code, &values).english()
    });
    let link = removed
        .is_none()
        .then(|| short_link(state.settings(), LinkKind::File, &file.link_token))
        .flatten();
    let name = file
        .check_name
        .clone()
        .or_else(|| file.file_name.clone())
        .unwrap_or_default();
    GoalEvidenceFile {
        id: file.id,
        key: format_key(KeyKind::File, file.number),
        name,
        short_link: link,
        removed,
    }
}

/// A check's target, such as `at most 120 ms`.
fn target_words(row: &space_goal_term_check::Model) -> Result<String, GoalError> {
    let (Some(direction), Some(value), Some(unit)) =
        (&row.target_direction, row.target_value, &row.target_unit)
    else {
        return Err(anyhow::anyhow!("Missing goal target fields").into());
    };
    let direction = if direction == "at_most" {
        "at most"
    } else {
        "at least"
    };
    Ok(format!("{direction} {value} {unit}"))
}

/// Extracts the measured reading and whether it met the target from a finding row.
pub(in crate::domain) fn finding_reading(row: &space_goal_finding::Model) -> Option<GoalReading> {
    row.reading_value
        .zip(row.reading_unit.clone())
        .map(|(value, unit)| GoalReading {
            value,
            unit,
            meets_target: row.verdict == PASSED,
        })
}

/// How a check reads when this finding set its state.
pub(in crate::domain) fn state_words(
    finding: &space_goal_finding::Model,
    worded: &space_goal_term_check::Model,
    (author, checker): (&str, &str),
    evidence_agent: Option<&str>,
) -> Result<String, GoalError> {
    let failed = finding.verdict == FAILED;
    let checked = finding.independent && has_evidence(finding);
    let day = format_month_day(finding.created_at);
    let day = evidence_agent.map_or_else(
        || day.clone(),
        |agent| format!("{day} · {agent}'s evidence"),
    );
    if let Some((value, unit)) = finding.reading_value.zip(finding.reading_unit.as_ref()) {
        let reading = format!("{value} {unit} · {}", target_words(worded)?);
        return Ok(if checked {
            format!("{reading} · {checker} checked this · {day}")
        } else {
            format!("{author} reports {reading}")
        });
    }
    Ok(match (worded.kind.as_str(), failed) {
        ("judgment", true) => format!("{author} decided it isn't ready · {day}"),
        ("judgment", false) => format!("{author} decided it's ready · {day}"),
        (_, true) => format!("failure reported by {author}"),
        (_, false) if checked => format!("{checker} checked this · {day}"),
        (_, false) => format!("{author} says it passes"),
    })
}

/// How a check reads before any finding on its wording sets a state.
fn unchecked_words(
    row: &space_goal_term_check::Model,
    decider: Option<&GoalDecider>,
) -> Result<String, GoalError> {
    Ok(match row.kind.as_str() {
        "target" => format!("No reading yet · {}", target_words(row)?),
        "judgment" => {
            let decider = decider.ok_or_else(|| anyhow::anyhow!("Missing judgment decider"))?;
            match &decider.in_place {
                Some(in_place) => format!(
                    "{} decides in {}'s place · not decided yet",
                    in_place.by.name, decider.name
                ),
                None => format!("{} decides · not decided yet", decider.name),
            }
        }
        _ => "Not checked".into(),
    })
}

async fn reopened_versions(
    tx: &DatabaseTransaction,
    goal: Uuid,
    checks: &[space_goal_term_check::Model],
) -> Result<Vec<i64>, GoalError> {
    let mut set_at: Vec<_> = checks
        .iter()
        .map(|check| (goal, check.wording_version))
        .collect();
    set_at.sort_unstable();
    set_at.dedup();
    Ok(GoalTermsRepository::builder()
        .connection(tx)
        .build()
        .current_for(&set_at)
        .await?
        .into_iter()
        .filter(|terms| terms.reopened_from_achieved)
        .map(|terms| terms.version)
        .collect())
}

fn cached_findings(
    cache: &super::cache::GoalCache,
    version: i64,
    bound: Option<(DateTime<FixedOffset>, DateTime<FixedOffset>)>,
    shown_limit: usize,
) -> (
    Vec<space_goal_finding::Model>,
    Vec<space_goal_finding::Model>,
    HashMap<Uuid, space_goal_finding::Model>,
) {
    let mut latest_map = HashMap::<(Uuid, i64), &space_goal_finding::Model>::new();
    for finding in &cache.findings {
        if bound.is_none_or(|(from, through)| (from..=through).contains(&finding.created_at)) {
            let slot = latest_map
                .entry((finding.check_id, finding.wording_version))
                .or_insert(finding);
            if finding.number > slot.number {
                *slot = finding;
            }
        }
    }
    let latest: Vec<_> = latest_map.into_values().cloned().collect();
    let recent = recent_findings(&cache.findings, version, bound, shown_limit);
    let setter_ids: HashSet<_> = latest.iter().filter_map(|f| f.state_finding_id).collect();
    let setters: HashMap<_, _> = cache
        .findings
        .iter()
        .filter(|f| setter_ids.contains(&f.id))
        .map(|f| (f.id, f.clone()))
        .collect();
    (latest, recent, setters)
}

pub(super) fn latest_findings_by_wording(
    rows: &[space_goal_finding::Model],
    (from, at): (Option<DateTime<FixedOffset>>, DateTime<FixedOffset>),
    version: Option<i64>,
) -> Vec<space_goal_finding::Model> {
    let mut latest = HashMap::new();
    for row in rows.iter().filter(|r| {
        from.is_none_or(|from| r.created_at >= from)
            && r.created_at <= at
            && version.is_none_or(|v| r.wording_version <= v)
    }) {
        let key = (row.check_id, row.wording_version);
        let previous: &mut space_goal_finding::Model =
            latest.entry(key).or_insert_with(|| row.clone());
        if row.number > previous.number {
            *previous = row.clone();
        }
    }
    latest.into_values().collect()
}

/// Independent-pass and total check counts at `at` using the terms version in force then.
pub(super) fn counts_at(
    (row, at, from): (
        &space_goal::Model,
        DateTime<FixedOffset>,
        Option<DateTime<FixedOffset>>,
    ),
    terms: &[space_goal_terms::Model],
    term_checks: &[space_goal_term_check::Model],
    findings: &[space_goal_finding::Model],
) -> (usize, usize) {
    let version = terms
        .iter()
        .filter(|t| t.made_at <= at)
        .max_by_key(|t| t.version)
        .map_or(row.terms_version, |t| t.version);
    let latest = latest_findings_by_wording(findings, (from, at), None);
    let mut passed = 0;
    let mut total = 0;
    for check in term_checks.iter().filter(|c| c.version == version) {
        total += 1;
        if latest.iter().any(|finding| {
            finding.check_id == check.check_id
                && finding.wording_version == check.wording_version
                && finding.state == PASSED
        }) {
            passed += 1;
        }
    }
    (passed, total)
}

fn recent_findings(
    findings: &[space_goal_finding::Model],
    version: i64,
    bound: Option<(DateTime<FixedOffset>, DateTime<FixedOffset>)>,
    shown_limit: usize,
) -> Vec<space_goal_finding::Model> {
    let continued: HashSet<_> = findings
        .iter()
        .filter(|next| next.failures > 1)
        .filter_map(|next| next.number.checked_sub(1).map(|prev| (next.check_id, prev)))
        .collect();
    let mut recent: Vec<_> = findings
        .iter()
        .filter(|f| f.wording_version <= version && !continued.contains(&(f.check_id, f.number)))
        .cloned()
        .collect();
    recent.sort_by_key(|r| Reverse(r.number));
    let mut per_check = HashMap::<Uuid, usize>::new();
    recent.retain(|r| {
        let count = per_check.entry(r.check_id).or_insert(0);
        *count += 1;
        *count <= shown_limit
    });
    if let Some((from, through)) = bound {
        recent.retain(|r| (from..=through).contains(&r.created_at));
    }
    recent
}
