use anyhow::Result;
use futures_util::future::BoxFuture;
use lorebay_core::{
    ACHIEVEMENT_REQUESTS_SURFACE, Caller, LibraryState, PageOptions, PersonRequestError,
    PersonRequestListItem, PersonRequestStatus, RequestAsker, RequestWords, TenantKind,
    WaitingRequestFilters, list_waiting_requests, notification_names_in, space_address,
};
use lorebay_database::{Database, begin_read};
use lorebay_http::ApiTime;
use lorebay_messages::{Message, Value, message};
use lorebay_notifications::{
    Action, DigestAsk, DigestContributions, DigestRequest, DigestSections, Link, QuoteLimits,
    RenderedText, email_quote, personal_org, qualified_agent,
};
use url::Url;
use uuid::Uuid;

mod goals;

use crate::messages;
use crate::notification_directory::recipient_caller;

/// Reads a digest's requests from Core, with the access its recipient has as it is sent.
pub(crate) struct ServerDigestSections {
    database: Database,
    library: LibraryState,
    web_base: Url,
    quote: QuoteLimits,
    goal_limit: usize,
}

impl ServerDigestSections {
    pub(crate) fn new(
        database: Database,
        library: LibraryState,
        web_base: Url,
        (quote, goal_limit): (QuoteLimits, usize),
    ) -> Self {
        Self {
            database,
            library,
            web_base,
            quote,
            goal_limit,
        }
    }

    async fn requests(&self, ask: &DigestAsk) -> Result<Vec<DigestRequest>> {
        let tx = begin_read(self.database.connection()).await?;
        let namespace = (ask.tenant_id, ask.person_id);
        let caller = recipient_caller(&tx, ask.account_id, namespace).await?;
        let mut names = notification_names_in(&tx, &[ask.tenant_id]).await?;
        tx.commit().await?;
        let Some(caller) = caller else {
            return Ok(Vec::new());
        };
        let name = Value::Text(names.remove(&ask.tenant_id).unwrap_or_default());
        let namespace = match caller.tenant_kind {
            TenantKind::Org => name,
            TenantKind::Personal => Value::Message(personal_org(name)),
        };
        let mut waiting = self.waiting(&caller).await?;
        // With the surface off, nobody can answer an Achievement request left open.
        let released = &self.library.settings().released;
        let answerable = released.contains(ACHIEVEMENT_REQUESTS_SURFACE);
        waiting
            .retain(|item| answerable || !matches!(item.words, Some(RequestWords::Achievement(_))));
        // Blocking first, then by when the asker needs an answer, then the oldest.
        waiting.sort_by_key(|item| (!item.blocking, item.due.is_none(), item.due, item.asked_at));
        Ok(waiting
            .into_iter()
            .map(|item| {
                let link = request_link(&item, self.web_base.as_str(), ask.tenant_id);
                row(item, (ask.person_id, &namespace), (link, self.quote))
            })
            .collect())
    }

    /// Every request waiting on the caller, since Core pages them by age alone.
    async fn waiting(&self, caller: &Caller) -> Result<Vec<PersonRequestListItem>> {
        let mut options = PageOptions::builder()
            .page_size(self.library.settings().core.pages.largest)
            .cursor(None)
            .build();
        let mut waiting = Vec::new();
        loop {
            let filters = WaitingRequestFilters::default();
            let page = list_waiting_requests(&self.library, caller, options.clone(), filters, None);
            let page = match page.await {
                Ok(page) => page,
                Err(PersonRequestError::Caller(_)) => return Ok(Vec::new()),
                Err(error) => return Err(error.into()),
            };
            waiting.extend(page.items);
            if page.next_cursor.is_none() {
                return Ok(waiting);
            }
            options.cursor = page.next_cursor;
        }
    }
}

impl DigestSections for ServerDigestSections {
    fn sections<'a>(&'a self, ask: &'a DigestAsk) -> BoxFuture<'a, Result<DigestContributions>> {
        Box::pin(async move {
            Ok(DigestContributions {
                requests: self.requests(ask).await?,
                goals: self.goals(ask).await?,
            })
        })
    }
}

/// The request's short link, or its own page where the server makes none.
fn request_link(item: &PersonRequestListItem, web_base: &str, namespace_id: Uuid) -> Option<Url> {
    if let Some(link) = &item.short_link {
        return Url::parse(link).ok();
    }
    let address = match (&item.space, &item.key) {
        (Some(space), Some(key)) => {
            let space = space_address(web_base, &namespace_id.to_string(), &space.id);
            format!("{space}/requests/{key}")
        }
        _ => format!(
            "{}/inbox?namespace={namespace_id}&request={}",
            web_base.trim_end_matches('/'),
            item.id
        ),
    };
    Url::parse(&address).ok()
}

fn row(
    item: PersonRequestListItem,
    (person, namespace): (Uuid, &Value),
    (link, quote): (Option<Url>, QuoteLimits),
) -> DigestRequest {
    let text = |words: &str| Value::Text(words.into());
    let asker = match &item.asker {
        RequestAsker::Agent { name, sponsor, .. } if sponsor.id != person.to_string() => {
            Value::Message(qualified_agent(text(name), text(&sponsor.name)))
        }
        RequestAsker::Agent { name, .. } | RequestAsker::Person { name, .. } => text(name),
    };
    // A join's target is the agent asking, so its row names the space it asks to work in.
    let target = item.target.as_ref().filter(|_| item.agent_join.is_none());
    let title = match target {
        Some(target) => match &target.key {
            Some(key) if key != &target.title => Value::Message(message!(
                messages,
                "server-digest-row-keyed-title",
                key = text(key),
                title = text(&target.title),
            )),
            _ => text(&target.title),
        },
        None if item.source_task_deleted => {
            Value::Message(message!(messages, "server-digest-a-task"))
        }
        None => item
            .space
            .as_ref()
            .map_or_else(|| namespace.clone(), |space| text(&space.name)),
    };
    let (line, preheader) = row_words(&item, asker.clone(), quote.text);
    let question = request_question(&item, &asker, &title, quote.text);
    let subject_question = request_question(&item, &asker, &title, quote.line);
    let asker_line = message!(messages, "server-digest-asker", asker = asker);
    let person = person.to_string();
    let waiting_since = waiting_since(&item, &person).0;
    let action = link.map(|url| Action {
        sentence: None,
        link: Some(Link {
            label: message!(messages, "server-digest-row-open", title = title.clone()),
            url,
        }),
    });
    DigestRequest {
        text: RenderedText {
            subject: message!(messages, "server-digest-row-title", title = title),
            preheader,
            lines: vec![line],
            action,
        },
        blocking: item.blocking,
        waiting_since,
        question: Some(question),
        subject_question: Some(subject_question),
        asker: Some(asker_line),
    }
}

fn waiting_since(item: &PersonRequestListItem, person: &str) -> ApiTime {
    item.assignments
        .iter()
        .filter(|assignment| assignment.to.as_ref().is_some_and(|to| to.id == person))
        .map(|assignment| assignment.at)
        .max()
        .and_then(ApiTime::from_millis)
        .unwrap_or(item.asked_at)
}

/// Short question line for the daily email; quotes only author-written request words.
fn request_question(
    item: &PersonRequestListItem,
    asker: &Value,
    title: &Value,
    quote_limit: usize,
) -> Message {
    if item.agent_join.is_some() {
        return message!(
            messages,
            "server-digest-question-join",
            asker = asker.clone(),
            space = title.clone()
        );
    }
    let (quoted, raw) = match &item.words {
        Some(RequestWords::Achievement(words)) => (false, Some(words.wordings())),
        Some(RequestWords::BlockedGoal { needs }) => (true, Some(needs.clone())),
        Some(RequestWords::Ownership { ask, .. }) => (true, Some(ask.clone())),
        Some(RequestWords::Approval(words)) => (true, Some(words.action.clone())),
        Some(RequestWords::Proposal(_)) => (true, rationale(item)),
        Some(RequestWords::Question(words)) => (true, Some(words.question.clone())),
        Some(RequestWords::Result(words)) => (true, Some(words.headline.clone())),
        None => (false, None),
    };
    let clipped = raw.and_then(|words| email_quote(&words, quote_limit).map(Value::Text));
    match (quoted, clipped) {
        (true, Some(words)) => {
            message!(messages, "server-digest-question-quoted", words = words)
        }
        (false, Some(words)) => message!(messages, "server-digest-question-words", words = words),
        (_, None) => fallback_question(item.words.as_ref(), title),
    }
}

fn fallback_question(kind: Option<&RequestWords>, title: &Value) -> Message {
    let title = title.clone();
    match kind {
        Some(RequestWords::Achievement(_)) => {
            message!(messages, "server-digest-question-confirm", title = title)
        }
        Some(RequestWords::Approval(_)) => {
            message!(messages, "server-digest-question-approve", title = title)
        }
        Some(RequestWords::Proposal(_)) => {
            message!(messages, "server-digest-question-propose", title = title)
        }
        Some(RequestWords::Result(result)) => message!(
            messages,
            "server-digest-question-deliver",
            version = Value::Count(result.version),
            title = title
        ),
        Some(RequestWords::Ownership { .. }) => {
            message!(messages, "server-digest-question-ownership", title = title)
        }
        _ => message!(messages, "server-digest-question-words", words = title),
    }
}

/// The row's line, and the preview it gives a digest where the asker has words.
fn row_words(
    item: &PersonRequestListItem,
    asker: Value,
    quote_limit: usize,
) -> (Message, Option<Message>) {
    if item.agent_join.is_some() {
        let line = message!(messages, "server-digest-row-join", asker = asker);
        return (line, None);
    }
    let words = match &item.words {
        Some(RequestWords::Achievement(words)) => Some(words.wordings()),
        Some(RequestWords::BlockedGoal { needs }) => Some(needs.clone()),
        Some(RequestWords::Ownership { ask, .. }) => Some(ask.clone()),
        Some(RequestWords::Approval(words)) => Some(words.action.clone()),
        Some(RequestWords::Proposal(_)) => rationale(item),
        Some(RequestWords::Question(words)) => Some(words.question.clone()),
        Some(RequestWords::Result(words)) => Some(words.headline.clone()),
        None => None,
    };
    let words = words.and_then(|words| email_quote(&words, quote_limit).map(Value::Text));
    let line = row_line(item.words.as_ref(), asker.clone(), words.clone());
    let preview = words.map(|words| match &item.words {
        // The words are the goal's checks, which the asker didn't write.
        Some(RequestWords::Achievement(_)) => line.clone(),
        _ => message!(
            messages,
            "server-digest-row-preview",
            asker = asker,
            words = words,
        ),
    });
    (line, preview)
}

fn row_line(kind: Option<&RequestWords>, asker: Value, words: Option<Value>) -> Message {
    match (kind, words) {
        (Some(RequestWords::Achievement(_)), Some(words)) => message!(
            messages,
            "server-digest-row-confirm-quoted",
            asker = asker,
            words = words,
        ),
        (Some(RequestWords::Achievement(_)), None) => {
            message!(messages, "server-digest-row-confirm", asker = asker)
        }
        (Some(RequestWords::Approval(_)), Some(words)) => message!(
            messages,
            "server-digest-row-approve-quoted",
            asker = asker,
            words = words,
        ),
        (Some(RequestWords::Approval(_)), None) => {
            message!(messages, "server-digest-row-approve", asker = asker)
        }
        (Some(RequestWords::Proposal(_)), Some(words)) => message!(
            messages,
            "server-digest-row-propose-quoted",
            asker = asker,
            words = words,
        ),
        (Some(RequestWords::Proposal(_)), None) => {
            message!(messages, "server-digest-row-propose", asker = asker)
        }
        (Some(RequestWords::Result(result)), Some(words)) => message!(
            messages,
            "server-digest-row-deliver-quoted",
            asker = asker,
            version = Value::Count(result.version),
            words = words,
        ),
        (Some(RequestWords::Result(result)), None) => message!(
            messages,
            "server-digest-row-deliver",
            asker = asker,
            version = Value::Count(result.version),
        ),
        (_, Some(words)) => message!(
            messages,
            "server-digest-row-ask-quoted",
            asker = asker,
            words = words,
        ),
        (_, None) => message!(messages, "server-digest-row-ask", asker = asker),
    }
}

/// Why the first change still waiting is proposed.
fn rationale(item: &PersonRequestListItem) -> Option<String> {
    item.proposals
        .iter()
        .filter(|proposal| proposal.status == PersonRequestStatus::Pending)
        .filter_map(|proposal| proposal.rationale.clone())
        .find(|why| !why.trim().is_empty())
}
