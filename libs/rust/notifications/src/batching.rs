use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, SubsecRound, TimeDelta, Utc};
use sea_orm::{DatabaseTransaction, DbErr, Set};
use uuid::Uuid;

use crate::delivery::{BATCHED_PURPOSE, EXPIRY, REQUEST_PURPOSE, event_key};
use crate::entity::notification_batch_window::ActiveModel;
use crate::repository::notification_batch_window::BatchWindowRows;
use crate::repository::notification_delivery::{BatchFilter, DeliveryRows};

const ONE_HOUR: TimeDelta = TimeDelta::hours(1);
const WINDOW_RETENTION: TimeDelta = TimeDelta::hours(2);
const INDIVIDUAL_LIMIT: i32 = 5;

pub(crate) struct BatchMoment<'a> {
    pub(crate) event: Uuid,
    pub(crate) tenant: Uuid,
    pub(crate) agent: Uuid,
    pub(crate) occurred_at: DateTime<Utc>,
    pub(crate) recipients: &'a BTreeMap<Uuid, Uuid>,
}

pub(crate) struct BatchIntent {
    pub(crate) start: DateTime<Utc>,
    pub(crate) kind: BatchIntentKind,
}

pub(crate) enum BatchIntentKind {
    Request,
    Summary,
}

impl BatchMoment<'_> {
    pub(crate) async fn admit(
        &self,
        transaction: &DatabaseTransaction,
        now: DateTime<Utc>,
    ) -> Result<BTreeMap<Uuid, BatchIntent>, DbErr> {
        if self.recipients.is_empty() || self.occurred_at + EXPIRY <= now {
            return Ok(BTreeMap::new());
        }
        let rows = DeliveryRows::new(transaction);
        let accounts: Vec<_> = self.recipients.values().copied().collect();
        let duplicates: BTreeSet<_> = rows
            .existing_recipients(&event_key(self.event), REQUEST_PURPOSE, &accounts)
            .await?
            .into_iter()
            .collect();
        let people: Vec<_> = self
            .recipients
            .iter()
            .filter_map(|(&person, account)| (!duplicates.contains(account)).then_some(person))
            .collect();
        if people.is_empty() {
            return Ok(BTreeMap::new());
        }

        let at = self.occurred_at.trunc_subsecs(6);
        let filter = BatchFilter {
            people: &people,
            tenant: self.tenant,
            agent: self.agent,
            after: (at - ONE_HOUR).fixed_offset(),
            through: at.fixed_offset(),
        };
        let windows = BatchWindowRows::new(transaction);
        let mut history = History::default();
        for (person, start) in windows.anchors(&filter).await? {
            history.record(person, start.to_utc(), None);
        }
        for (person, start, purpose) in rows.batch_associations(&filter).await? {
            history.record(person, start.to_utc(), Some(&purpose));
        }
        self.advance(&windows, &filter, history, now).await
    }

    async fn advance(
        &self,
        windows: &BatchWindowRows<'_, DatabaseTransaction>,
        filter: &BatchFilter<'_>,
        mut history: History,
        now: DateTime<Utc>,
    ) -> Result<BTreeMap<Uuid, BatchIntent>, DbErr> {
        let mut intents = BTreeMap::new();
        let mut members = Vec::new();
        for &person in filter.people {
            let window = history.0.remove(&person).unwrap_or(Window {
                start: filter.through.to_utc(),
                requests: 0,
                has_summary: false,
            });
            if window.start + WINDOW_RETENTION > now {
                members.push(self.row(person, window.start, Some(self.event), None)?);
            } else if !window.has_summary {
                // Expired aggregate counts have no readers. Intents preserve the window's disposition.
                insert_intent(&mut intents, person, window.start, window.requests + 1);
            }
        }
        let admitted = windows.admit_members(members).await?;
        let increments = admitted
            .into_iter()
            .map(|member| {
                self.row(
                    member.person_id,
                    member.hour_started_at.to_utc(),
                    None,
                    Some(1),
                )
            })
            .collect::<Result<_, _>>()?;
        for window in windows.increment(increments).await? {
            let count = window
                .count
                .ok_or_else(|| DbErr::Custom("missing batching aggregate count".into()))?;
            insert_intent(
                &mut intents,
                window.person_id,
                window.hour_started_at.to_utc(),
                count,
            );
        }
        Ok(intents)
    }

    fn row(
        &self,
        person: Uuid,
        start: DateTime<Utc>,
        event: Option<Uuid>,
        count: Option<i32>,
    ) -> Result<ActiveModel, DbErr> {
        let account = self
            .recipients
            .get(&person)
            .ok_or_else(|| DbErr::Custom("batching member without a recipient account".into()))?;
        Ok(ActiveModel {
            id: Set(Uuid::now_v7()),
            person_id: Set(person),
            account_id: Set(*account),
            tenant_id: Set(self.tenant),
            agent_id: Set(self.agent),
            hour_started_at: Set(start.fixed_offset()),
            event_id: Set(event),
            count: Set(count),
        })
    }
}

#[derive(Default)]
struct History(BTreeMap<Uuid, Window>);

struct Window {
    start: DateTime<Utc>,
    requests: i32,
    has_summary: bool,
}

impl History {
    fn record(&mut self, person: Uuid, start: DateTime<Utc>, purpose: Option<&str>) {
        let window = self.0.entry(person).or_insert(Window {
            start,
            requests: 0,
            has_summary: false,
        });
        if start > window.start {
            *window = Window {
                start,
                requests: 0,
                has_summary: false,
            };
        }
        if start == window.start {
            window.requests += i32::from(purpose == Some(REQUEST_PURPOSE));
            window.has_summary |= purpose == Some(BATCHED_PURPOSE);
        }
    }
}

fn insert_intent(
    intents: &mut BTreeMap<Uuid, BatchIntent>,
    person: Uuid,
    start: DateTime<Utc>,
    count: i32,
) {
    let kind = match count {
        1..=INDIVIDUAL_LIMIT => BatchIntentKind::Request,
        6 => BatchIntentKind::Summary,
        _ => return,
    };
    intents.insert(person, BatchIntent { start, kind });
}
