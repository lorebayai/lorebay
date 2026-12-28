use lorebay_core::{GoalDigestRow, GoalDigestSpace, read_goal_changes_in, space_address};
use lorebay_messages::{Message, TimeStyle, Value, message};
use lorebay_notifications::DigestSpace;

use super::*;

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
        let address = space_address(
            self.web_base.as_str(),
            &ask.tenant_id.to_string(),
            &space.id.to_string(),
        );
        let activity = Url::parse(&format!("{address}/feed"))?;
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
        let outside = (space.done > 0 || space.failed > 0).then(|| {
            linked(
                message!(
                    messages,
                    "server-digest-goals-outside",
                    space = Value::Text(space.name.clone()),
                    done = Value::Count(space.done),
                    failed = Value::Count(space.failed)
                ),
                activity,
            )
        });
        let goals = space
            .goals
            .into_iter()
            .map(|goal| self.goal_row(ask, &address, goal))
            .collect::<Result<_>>()?;
        Ok(DigestSpace {
            name: space.name,
            goals,
            more,
            outside,
        })
    }

    fn goal_row(
        &self,
        ask: &DigestAsk,
        address: &str,
        goal: GoalDigestRow,
    ) -> Result<RenderedText> {
        let title = message!(
            messages,
            "server-digest-row-keyed-title",
            key = Value::Text(goal.key.clone()),
            title = Value::Text(goal.title.clone())
        );
        let link = Url::parse(&format!("{address}/goals/{}", goal.key))?;
        let mut text = linked(title, link);
        text.lines = self.goal_lines(ask, &goal);
        Ok(text)
    }

    fn goal_lines(&self, ask: &DigestAsk, goal: &GoalDigestRow) -> Vec<Message> {
        let mut lines = Vec::new();
        lines.push(update_line(goal, ask, self.quote_limit));
        if goal
            .update
            .as_ref()
            .is_some_and(|update| goal.health.as_deref() != Some(&update.health))
        {
            lines.push(message!(
                messages,
                "server-digest-goals-derived",
                health = Value::Message(health(goal.health.as_deref()))
            ));
        }
        if goal.results > 0 || goal.answers > 0 || goal.knowledge > 0 {
            let recent = goal
                .update
                .as_ref()
                .is_some_and(|update| update.at >= ask.window.start);
            let counts = if recent {
                message!(
                    messages,
                    "server-digest-goals-counts",
                    results = Value::Count(goal.results),
                    answers = Value::Count(goal.answers),
                    knowledge = Value::Count(goal.knowledge)
                )
            } else {
                message!(
                    messages,
                    "server-digest-goals-other-counts",
                    answers = Value::Count(goal.answers),
                    knowledge = Value::Count(goal.knowledge)
                )
            };
            if recent || goal.answers > 0 || goal.knowledge > 0 {
                lines.push(counts);
            }
        }
        for (unit, amount) in &goal.spend {
            lines.push(message!(
                messages,
                "server-digest-goals-spend",
                amount = Value::Text(reported_amount(*amount, unit))
            ));
        }
        lines
    }
}

fn linked(subject: Message, url: Url) -> RenderedText {
    RenderedText {
        subject: subject.clone(),
        preheader: None,
        lines: Vec::new(),
        action: Some(Action {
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

fn health(value: Option<&str>) -> Message {
    message!(
        messages,
        "server-digest-goals-health",
        health = Value::Text(value.unwrap_or_default().into())
    )
}

fn update_line(goal: &GoalDigestRow, ask: &DigestAsk, limit: usize) -> Message {
    match &goal.update {
        Some(update) if update.at >= ask.window.start => message!(
            messages,
            "server-digest-goals-update",
            headline = Value::Quote(email_quote(&update.headline, limit).unwrap_or_default()),
            author = Value::Text(update.author.clone()),
            health = Value::Message(health(Some(&update.health)))
        ),
        Some(update) => message!(
            messages,
            "server-digest-goals-no-update-since",
            date = Value::Time {
                at: update.at,
                zone: Some(ask.zone.clone()),
                style: TimeStyle::ShortDate
            },
            results = Value::Count(goal.results)
        ),
        None => message!(
            messages,
            "server-digest-goals-no-update",
            results = Value::Count(goal.results)
        ),
    }
}

fn reported_amount(amount: f64, unit: &str) -> String {
    let amount = format!("{amount:.2}");
    let amount = amount.trim_end_matches('0').trim_end_matches('.');
    if unit.eq_ignore_ascii_case("usd") {
        format!("${amount}")
    } else {
        format!("{amount} {unit}")
    }
}
