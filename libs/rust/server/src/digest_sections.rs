use anyhow::Result;
use futures_util::future::BoxFuture;
use lorebay_core::{
    ACHIEVEMENT_REQUESTS_SURFACE, AchievementCheck, Caller, GoalTextPart, LibraryState,
    MAX_PAGE_SIZE, PageOptions, PersonRequestError, PersonRequestListItem, PersonRequestStatus,
    RequestAsker, RequestWords, WaitingRequestFilters, list_waiting_requests, namespace_name,
    namespace_slugs_in, notification_names_in, qualified_agent_name, space_address,
};
use lorebay_database::{Database, begin_read};
use lorebay_http::ApiTime;
use lorebay_notifications::{
    Action, DigestAsk, DigestContributions, DigestRequest, DigestSections, Link, RenderedText,
    email_quote,
};
use url::Url;
use uuid::Uuid;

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
        let name = names.remove(&ask.tenant_id).unwrap_or_default();
        let namespace = namespace_name(caller.tenant_kind, name).name;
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
    (person, namespace): (Uuid, &str),
    (link, quote_limit): (Option<Url>, usize),
) -> DigestRequest {
    let asker = match &item.asker {
        RequestAsker::Agent { name, sponsor, .. } if sponsor.id != person.to_string() => {
            qualified_agent_name(name, Some(&sponsor.name))
        }
        RequestAsker::Agent { name, .. } | RequestAsker::Person { name, .. } => name.clone(),
    };
    // A join's target is the agent asking, so its row names the space it asks to work in.
    let target = item.target.as_ref().filter(|_| item.agent_join.is_none());
    let title = match target {
        Some(target) => match &target.key {
            Some(key) => format!("{key} {}", target.title),
            None => target.title.clone(),
        },
        None => item
            .space
            .as_ref()
            .map_or(namespace, |space| &space.name)
            .to_owned(),
    };
    let (verb, words) = asked(&item);
    let words = words.and_then(|words| email_quote(&words, quote_limit));
    let line = match &words {
        Some(words) => format!("{asker} {verb}: \"{words}\""),
        None => format!("{asker} {verb}"),
    };
    let preheader = words.map(|words| format!("{asker}: \"{words}\""));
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
        sentence: String::new(),
        link: Some(Link {
            label: format!("Open {title}"),
            url,
        }),
    });
    DigestRequest {
        text: RenderedText {
            subject: title,
            preheader,
            lines: vec![line],
            action,
        },
        blocking: item.blocking,
        waiting_since,
    }
}

/// What the asker wants, and their own words for it.
fn asked(item: &PersonRequestListItem) -> (String, Option<String>) {
    if item.agent_join.is_some() {
        return ("asks to join".into(), None);
    }
    match &item.words {
        Some(RequestWords::Achievement(words)) => {
            ("asks to confirm".into(), Some(wordings(&words.checks)))
        }
        Some(RequestWords::Approval(words)) => {
            ("asks to approve".into(), Some(words.action.clone()))
        }
        Some(RequestWords::Proposal(_)) => {
            let why = item
                .proposals
                .iter()
                .filter(|proposal| proposal.status == PersonRequestStatus::Pending)
                .filter_map(|proposal| proposal.rationale.clone())
                .find(|why| !why.trim().is_empty());
            match why {
                Some(why) => ("proposes".into(), Some(why)),
                None => ("proposes a change".into(), None),
            }
        }
        Some(RequestWords::Question(words)) => ("asks".into(), Some(words.question.clone())),
        Some(RequestWords::Result(words)) => (
            format!("delivered result v{}", words.version),
            Some(words.headline.clone()),
        ),
        None => ("asks".into(), None),
    }
}

fn wordings(checks: &[AchievementCheck]) -> String {
    let worded = |check: &AchievementCheck| {
        let parts = check.wording.parts.iter().map(|part| match part {
            GoalTextPart::Inferred { inferred } => inferred.as_str(),
            GoalTextPart::Quoted { quoted, .. } => quoted.as_str(),
        });
        parts.collect::<String>()
    };
    checks.iter().map(worded).collect::<Vec<_>>().join("; ")
}
