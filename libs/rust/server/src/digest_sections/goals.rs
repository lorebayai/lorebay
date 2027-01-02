use lorebay_core::{
    ACTIVITY_SURFACE, GoalDigestRow, GoalDigestSpace, read_goal_changes_in, space_address,
};
use lorebay_messages::{Message, TimeStyle, Value, message};
use lorebay_notifications::{DigestGoal, DigestSpace, DigestUpdates};
use lorebay_types::Surface;

use super::*;

const SPACE_PAGES_SURFACE: Surface = Surface("space_pages");
const GOAL_PAGE_SURFACE: Surface = Surface("goal_page");

impl ServerDigestSections {
    pub(super) async fn goals(&self, ask: &DigestAsk) -> Result<Vec<DigestSpace>> {
        let tx = begin_read(self.database.connection()).await?;
        let caller = recipient_caller(&tx, ask.account_id, (ask.tenant_id, ask.person_id)).await?;
        let Some(caller) = caller else {
            return Ok(Vec::new());
        };
        let spaces = read_goal_changes_in(
            &tx,
            &self.library,
            &caller,
            ask.window.clone(),
            self.goal_limit,
        )
        .await?;
        tx.commit().await?;
        spaces
            .into_iter()
            .map(|space| self.goal_space(ask, space))
            .collect()
    }

    fn goal_space(&self, ask: &DigestAsk, space: GoalDigestSpace) -> Result<DigestSpace> {
        let released = &self.library.settings().released;
        let address = space_address(
            self.web_base.as_str(),
            &ask.tenant_id.to_string(),
            &space.id.to_string(),
        );
        let activity = released
            .contains(ACTIVITY_SURFACE)
            .then(|| Url::parse(&format!("{address}/feed")))
            .transpose()?;
        let goals_url = released
            .contains(SPACE_PAGES_SURFACE)
            .then(|| Url::parse(&format!("{address}/goals")))
            .transpose()?;
        let more = (space.more > 0).then(|| {
            linked(
                message!(
                    messages,
                    "server-digest-goals-more",
                    count = count(space.more),
                    space = Value::Text(space.name.clone())
                ),
                activity.clone(),
            )
        });
        let (done, failed) = outside_counts(&space, &ask.updates);
        let outside = (done > 0 || failed > 0).then(|| {
            linked(
                message!(
                    messages,
                    "server-digest-goals-outside",
                    space = Value::Text(space.name.clone()),
                    done = Value::Count(done),
                    failed = Value::Count(failed)
                ),
                activity,
            )
        });
        let goal_pages = released.contains(GOAL_PAGE_SURFACE);
        let goals = space
            .goals
            .into_iter()
            .map(|goal| self.goal_row(ask, &address, goal_pages, goal))
            .collect();
        Ok(DigestSpace {
            name: space.name,
            goals,
            goals_url,
            more_count: space.more,
            off_track_count: space.off_track,
            at_risk_count: space.at_risk,
            on_track_count: space.on_track,
            total_goals: space.total_goals,
            done,
            failed,
            more,
            outside,
        })
    }

    fn goal_row(
        &self,
        ask: &DigestAsk,
        space_url: &str,
        goal_pages: bool,
        goal: GoalDigestRow,
    ) -> DigestGoal {
        let name = message!(
            messages,
            "server-digest-row-title",
            title = Value::Text(large_words(&goal.title, self.quote.line))
        );
        let url = goal_pages
            .then(|| {
                goal.short_link
                    .as_deref()
                    .and_then(|link| Url::parse(link).ok())
                    .or_else(|| Url::parse(&format!("{space_url}/goals/{}", goal.key)).ok())
            })
            .flatten();
        let (checks_passed, checks_total) = if goal.checks_total > 0 {
            (Some(goal.checks_passed), Some(goal.checks_total))
        } else {
            (None, None)
        };
        let (status_lead, status_danger, note) = goal_status(&goal, ask, self.quote.text);
        DigestGoal {
            name,
            url,
            checks_passed,
            checks_total,
            state: Some(goal.state),
            health: goal.health,
            status_lead,
            status_danger,
            note: Some(note),
        }
    }
}

fn outside_counts(space: &GoalDigestSpace, updates: &DigestUpdates) -> (i64, i64) {
    let done = space
        .done_tasks
        .iter()
        .map(|(id, count)| {
            let overlap = updates.counted_results.get(id).copied().unwrap_or(0);
            i64::try_from(u64::try_from(*count).unwrap_or(0).saturating_sub(overlap))
                .unwrap_or(i64::MAX)
        })
        .sum();
    let failed = space
        .failed_tasks
        .iter()
        .map(|(id, count)| {
            let overlap = updates.counted_failed.get(id).copied().unwrap_or(0);
            i64::try_from(u64::try_from(*count).unwrap_or(0).saturating_sub(overlap))
                .unwrap_or(i64::MAX)
        })
        .sum();
    (done, failed)
}

fn linked(subject: Message, url: Option<Url>) -> RenderedText {
    RenderedText {
        subject: subject.clone(),
        preheader: None,
        lines: Vec::new(),
        action: url.map(|url| Action {
            sentence: None,
            link: Some(Link {
                label: subject,
                url,
            }),
        }),
    }
}

fn count(value: usize) -> Value {
    Value::Count(i64::try_from(value).unwrap_or(i64::MAX))
}

fn health(value: &str) -> Message {
    message!(
        messages,
        "server-digest-goals-health",
        health = Value::Text(value.into())
    )
}

fn state_lead(value: &str) -> Message {
    message!(
        messages,
        "server-digest-goals-state",
        health = Value::Message(health(value))
    )
}

fn goal_status(
    goal: &GoalDigestRow,
    ask: &DigestAsk,
    limit: usize,
) -> (Option<Message>, bool, Message) {
    let finished = matches!(goal.state.as_str(), "achieved" | "dropped");
    match &goal.update {
        Some(update) if update.at >= ask.window.start => {
            let headline = Value::Quote(email_quote(&update.headline, limit).unwrap_or_default());
            let author = Value::Text(update.author.clone());
            let key = if finished {
                goal.state.as_str()
            } else {
                goal.health.as_deref().unwrap_or(update.health.as_str())
            };
            let lead = Some(state_lead(key));
            let danger = !finished && key == "off_track";
            let note = message!(
                messages,
                "server-digest-goals-update",
                headline = headline,
                author = author
            );
            (lead, danger, note)
        }
        Some(update) => {
            let date = Value::Time {
                at: update.at,
                zone: Some(ask.zone.clone()),
                style: TimeStyle::LongMonthDay,
            };
            let lead = goal.health.as_deref().map(state_lead);
            let danger = !finished && goal.health.as_deref() == Some("off_track");
            let note = message!(
                messages,
                "server-digest-goals-no-update-since",
                date = date,
                results = Value::Count(if goal.health.is_some() {
                    0
                } else {
                    goal.results
                })
            );
            (lead, danger, note)
        }
        None => {
            let lead = goal.health.as_deref().map(state_lead);
            let danger = !finished && goal.health.as_deref() == Some("off_track");
            let note = message!(
                messages,
                "server-digest-goals-no-update",
                results = Value::Count(if goal.health.is_some() {
                    0
                } else {
                    goal.results
                })
            );
            (lead, danger, note)
        }
    }
}
