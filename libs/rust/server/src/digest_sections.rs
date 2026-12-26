use anyhow::Result;
use futures_util::future::BoxFuture;
use lorebay_core::{
    ACHIEVEMENT_REQUESTS_SURFACE, Caller, LibraryState, MAX_PAGE_SIZE, PageOptions,
    PersonRequestError, PersonRequestListItem, PersonRequestStatus, RequestAsker, RequestWords,
    TenantKind, WaitingRequestFilters, list_waiting_requests, namespace_slugs_in,
    notification_names_in, space_address,
};
use lorebay_database::{Database, begin_read};
use lorebay_http::ApiTime;
use lorebay_messages::{Message, Value, message};
use lorebay_notifications::{
    Action, DigestAsk, DigestContributions, DigestRequest, DigestSections, Link, RenderedText,
    email_quote, personal_org, qualified_agent,
};
use url::Url;
use uuid::Uuid;

use crate::messages;
use crate::notification_directory::recipient_caller;

/// Reads a digest's requests from Core, with the access its recipient has as it is sent.
pub(crate) struct ServerDigestSections {
    database: Database,
    library: LibraryState,
    web_base: Url,
    quote_limit: usize,
}

impl ServerDigestSections {
    pub(crate) fn new(
        database: Database,
        library: LibraryState,
        web_base: Url,
        quote_limit: usize,
    ) -> Self {
        Self {
            database,
            library,
            web_base,
            quote_limit,
        }
    }

    async fn requests(&self, ask: &DigestAsk) -> Result<Vec<DigestRequest>> {
        let tx = begin_read(self.database.connection()).await?;
        let namespace = (ask.tenant_id, ask.person_id);
        let caller = recipient_caller(&tx, ask.account_id, namespace).await?;
        let mut names = notification_names_in(&tx, &[ask.tenant_id]).await?;
        let mut slugs = namespace_slugs_in(&tx, &[ask.tenant_id]).await?;
        tx.commit().await?;
        let Some(caller) = caller else {
            return Ok(Vec::new());
        };
        let name = Value::Text(names.remove(&ask.tenant_id).unwrap_or_default());
        let namespace = match caller.tenant_kind {
            TenantKind::Org => name,
            TenantKind::Personal => Value::Message(personal_org(name)),
        };
        let slug = slugs.remove(&ask.tenant_id).unwrap_or_default();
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
                let link = request_link(&item, self.web_base.as_str(), &slug);
                row(item, (ask.person_id, &namespace), (link, self.quote_limit))
            })
            .collect())
    }

    /// Every request waiting on the caller, since Core pages them by age alone.
    async fn waiting(&self, caller: &Caller) -> Result<Vec<PersonRequestListItem>> {
        let mut options = PageOptions::builder()
            .page_size(MAX_PAGE_SIZE)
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
            // TODO(#447): the goal rows.
            Ok(DigestContributions {
                requests: self.requests(ask).await?,
                goals: Vec::new(),
            })
        })
    }
}

/// The request's short link, or its own page where the server makes none.
fn request_link(item: &PersonRequestListItem, web_base: &str, namespace: &str) -> Option<Url> {
    if let Some(link) = &item.short_link {
        return Url::parse(link).ok();
    }
    let address = match (&item.space, &item.key) {
        (Some(space), Some(key)) => {
            let space = space_address(web_base, namespace, &space.slug);
            format!("{space}/requests/{key}")
        }
        _ => format!(
            "{}/inbox?namespace={namespace}&request={}",
            web_base.trim_end_matches('/'),
            item.id
        ),
    };
    Url::parse(&address).ok()
}

fn row(
    item: PersonRequestListItem,
    (person, namespace): (Uuid, &Value),
    (link, quote_limit): (Option<Url>, usize),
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
            Some(key) => Value::Message(message!(
                messages,
                "server-digest-row-keyed-title",
                key = text(key),
                title = text(&target.title),
            )),
            None => text(&target.title),
        },
        None => item
            .space
            .as_ref()
            .map_or_else(|| namespace.clone(), |space| text(&space.name)),
    };
    let (line, preheader) = row_words(&item, asker, quote_limit);
    let person = person.to_string();
    let waiting_since = item
        .assignments
        .iter()
        .filter(|assignment| assignment.to.as_ref().is_some_and(|to| to.id == person))
        .map(|assignment| assignment.at)
        .max()
        .and_then(ApiTime::from_millis)
        .unwrap_or(item.asked_at)
        .0;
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
    let quote = |words: &str| email_quote(words, quote_limit).map(Value::Text);
    let named = asker.clone();
    let preview = move |words: &Value| {
        message!(
            messages,
            "server-digest-row-preview",
            asker = named.clone(),
            words = words.clone(),
        )
    };
    match &item.words {
        Some(RequestWords::Achievement(words)) => to_confirm(asker, quote(&words.wordings())),
        Some(RequestWords::Approval(words)) => to_approve(asker, quote(&words.action), preview),
        Some(RequestWords::Proposal(_)) => {
            let why = rationale(item).and_then(|why| quote(&why));
            proposed(asker, why, preview)
        }
        Some(RequestWords::Question(words)) => asked(asker, quote(&words.question), preview),
        Some(RequestWords::Result(words)) => {
            delivered(asker, words.version, quote(&words.headline), preview)
        }
        None => asked(asker, None, preview),
    }
}

fn to_confirm(asker: Value, words: Option<Value>) -> (Message, Option<Message>) {
    match words {
        Some(words) => {
            let line = message!(
                messages,
                "server-digest-row-confirm-quoted",
                asker = asker,
                words = words,
            );
            // The words are the goal's checks, which the asker didn't write.
            (line.clone(), Some(line))
        }
        None => (
            message!(messages, "server-digest-row-confirm", asker = asker),
            None,
        ),
    }
}

fn to_approve(
    asker: Value,
    words: Option<Value>,
    preview: impl Fn(&Value) -> Message,
) -> (Message, Option<Message>) {
    match words {
        Some(words) => {
            let preview = preview(&words);
            let line = message!(
                messages,
                "server-digest-row-approve-quoted",
                asker = asker,
                words = words,
            );
            (line, Some(preview))
        }
        None => (
            message!(messages, "server-digest-row-approve", asker = asker),
            None,
        ),
    }
}

fn proposed(
    asker: Value,
    words: Option<Value>,
    preview: impl Fn(&Value) -> Message,
) -> (Message, Option<Message>) {
    match words {
        Some(words) => {
            let preview = preview(&words);
            let line = message!(
                messages,
                "server-digest-row-propose-quoted",
                asker = asker,
                words = words,
            );
            (line, Some(preview))
        }
        None => (
            message!(messages, "server-digest-row-propose", asker = asker),
            None,
        ),
    }
}

fn delivered(
    asker: Value,
    version: i64,
    words: Option<Value>,
    preview: impl Fn(&Value) -> Message,
) -> (Message, Option<Message>) {
    let version = Value::Count(version);
    match words {
        Some(words) => {
            let preview = preview(&words);
            let line = message!(
                messages,
                "server-digest-row-deliver-quoted",
                asker = asker,
                version = version,
                words = words,
            );
            (line, Some(preview))
        }
        None => {
            let line = message!(
                messages,
                "server-digest-row-deliver",
                asker = asker,
                version = version,
            );
            (line, None)
        }
    }
}

fn asked(
    asker: Value,
    words: Option<Value>,
    preview: impl Fn(&Value) -> Message,
) -> (Message, Option<Message>) {
    match words {
        Some(words) => {
            let preview = preview(&words);
            let line = message!(
                messages,
                "server-digest-row-ask-quoted",
                asker = asker,
                words = words,
            );
            (line, Some(preview))
        }
        None => (
            message!(messages, "server-digest-row-ask", asker = asker),
            None,
        ),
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
