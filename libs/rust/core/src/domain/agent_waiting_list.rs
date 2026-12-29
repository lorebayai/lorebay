use lorebay_types::{CursorBinding, Reference, SortKey, is_id_shaped, sha256_hex};
use sea_orm::DatabaseTransaction;
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_only;
use super::agent_waiting::{
    closing_lines, readable_waiting_spaces, waiting_words_input, worded_request,
};
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::person_request_list::{RequestProjectionMode, project_requests_at};
use super::space_access::check_active_person;
use crate::entity::space_person_request;
use crate::repository::{
    SpaceReach, SpaceSlugRepository, WaitingAccess, WaitingAfter, WaitingRequestRepository,
    WaitingSelection, WaitingSpace,
};
use crate::{
    CallTarget, Caller, CallerError, LibraryState, OperationHandle, PageOptions,
    PersonRequestError, PersonRequestListItem, RequestAudience, ServerWordPlace, WaitingRequest,
    WaitingRequestFilters, WaitingRequestOrder, WaitingRequestView,
};

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentWaitingRequestsPage {
    pub server_time: i64,
    pub text: String,
    pub items: Vec<WaitingRequest>,
    pub next_cursor: Option<String>,
    pub elsewhere: u64,
}

/// Lists the sponsor's waiting requests with details only in the agent's admitted, policy-allowed spaces.
pub async fn list_agent_waiting_requests(
    state: &LibraryState,
    caller: &Caller,
    options: PageOptions,
    filters: WaitingRequestFilters,
) -> Result<AgentWaitingRequestsPage, PersonRequestError> {
    options.validate(state.settings().core.pages.largest)?;
    filters.validate()?;
    state
        .run_read(caller, "list_requests", CallTarget::None, async |handle| {
            check_active_person(handle, caller).await?;
            caller.agent()?;
            if filters.view != WaitingRequestView::Waiting {
                caller.person()?;
            }
            let audience = state
                .request_audience(handle.transaction(), caller)
                .await
                .map_err(audience_refusal)?;
            validate_audience_filters(audience, &filters)?;
            agent_page(
                state,
                handle,
                caller,
                AgentWaitingRead {
                    options: &options,
                    filters,
                    audience,
                },
            )
            .await
        })
        .await
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct WaitingCounts {
    total: u64,
    also: u64,
    elsewhere: u64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct AgentWaitingRead<'a> {
    options: &'a PageOptions,
    filters: WaitingRequestFilters,
    audience: RequestAudience,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct WaitingSummary {
    server_time: i64,
    items: Vec<PersonRequestListItem>,
    counts: WaitingCounts,
    next_cursor: Option<String>,
}

async fn agent_page(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    read: AgentWaitingRead<'_>,
) -> Result<AgentWaitingRequestsPage, PersonRequestError> {
    let now = super::request_decide::live_database_now(handle.transaction()).await?;
    let repository = WaitingRequestRepository::builder()
        .now(now)
        .connection(handle.transaction())
        .tenant(caller.tenant_id.as_str())
        .person(caller.person_id())
        .access(WaitingAccess::EligibleSponsor)
        .build();
    let eligible = repository.sponsor_spaces().await?;
    let allowed = readable_waiting_spaces(
        state,
        handle.transaction(),
        caller,
        "list_requests",
        &eligible,
    )
    .await?;
    let mut filters = read.filters;
    let (space, binding) =
        agent_waiting_scope(handle.transaction(), caller, &mut filters, &allowed).await?;
    let selection = WaitingSelection {
        space,
        agent: filters.agent.as_deref(),
        kind: filters.kind.as_deref(),
        reach: Some(SpaceReach::Inside(&allowed)),
    };
    let after = position(&repository, &selection, read.options, &binding).await?;
    let mut rows = repository
        .page(
            &selection,
            (filters.view, filters.order),
            after.as_ref(),
            read.options.page_size + 1,
        )
        .await?;
    let more = rows.len() as u64 > read.options.page_size;
    rows.truncate(read.options.page_size as usize);
    let summaries = agent_summaries((handle, state), caller, &repository, &rows, &allowed).await?;
    let next_cursor = rows
        .last()
        .filter(|_| more)
        .map(|row| encode_keyset(&binding, SortKey::Integer(0), row.id));
    agent_answer(
        state,
        handle,
        caller,
        WaitingSummary {
            server_time: now.timestamp_millis(),
            items: summaries,
            counts: waiting_counts(&repository, &selection, &allowed).await?,
            next_cursor,
        },
        read.audience,
    )
    .await
}

async fn agent_waiting_scope(
    tx: &DatabaseTransaction,
    caller: &Caller,
    filters: &mut WaitingRequestFilters,
    allowed: &[Uuid],
) -> Result<(Option<WaitingSpace>, CursorBinding), PersonRequestError> {
    let space = if let Some(reference) = filters.space.as_deref() {
        let id = match Reference::parse(reference) {
            Reference::Id(id) => Some(id),
            Reference::Name(name) if is_id_shaped(name) => None,
            Reference::Name(name) => SpaceSlugRepository::builder()
                .connection(tx)
                .build()
                .by_slug(&caller.tenant_id, name)
                .await?
                .filter(|row| row.retained_at.is_none())
                .map(|row| row.space_id),
        };
        Some(
            id.filter(|id| allowed.contains(id))
                .map_or(WaitingSpace::Unavailable, WaitingSpace::Id),
        )
    } else {
        None
    };
    filters.space = match space {
        Some(WaitingSpace::Id(id)) => Some(id.to_string()),
        _ => None,
    };
    let scope =
        serde_json::to_string(&(&caller.tenant_id, filters)).map_err(anyhow::Error::from)?;
    let binding = cursor_binding(
        format!("agent-waiting-requests:{}", sha256_hex(&scope)),
        2,
        caller,
    );
    Ok((space, binding))
}

async fn agent_summaries(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    caller: &Caller,
    repository: &WaitingRequestRepository<'_, DatabaseTransaction>,
    rows: &[space_person_request::Model],
    allowed: &[Uuid],
) -> Result<Vec<PersonRequestListItem>, PersonRequestError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let counts = repository
        .agent_counts_in(&WaitingSelection {
            reach: Some(SpaceReach::Inside(allowed)),
            ..Default::default()
        })
        .await?;
    let sponsor = Caller {
        agent: None,
        agent_sign_in_id: None,
        ..caller.clone()
    };
    let projection = (RequestProjectionMode::AgentSummary(caller), repository.now);
    let mut items = project_requests_at(
        (handle, state),
        &sponsor.tenant_id,
        Some(&sponsor),
        rows,
        projection,
    )
    .await?;
    for (item, row) in items.iter_mut().zip(rows) {
        item.agent_open_count = row
            .requester_agent_id
            .filter(|_| {
                row.waits_on
                    .is_some_and(|id| id.to_string() == caller.person_id())
            })
            .and_then(|agent| counts.get(&(row.requested_by, agent)).copied())
            .filter(|count| *count > i64::from(state.settings().core.requests.collapse_after));
    }
    Ok(items)
}

async fn waiting_counts(
    repository: &WaitingRequestRepository<'_, DatabaseTransaction>,
    selection: &WaitingSelection<'_>,
    allowed: &[Uuid],
) -> Result<WaitingCounts, PersonRequestError> {
    let (total, _) = repository.head(selection).await?;
    let also = repository.also_count(selection).await?;
    let (elsewhere, _) = repository
        .head(&WaitingSelection {
            reach: Some(SpaceReach::Outside(allowed)),
            ..Default::default()
        })
        .await?;
    Ok(WaitingCounts {
        total,
        also,
        elsewhere,
    })
}

async fn agent_answer(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    summary: WaitingSummary,
    audience: RequestAudience,
) -> Result<AgentWaitingRequestsPage, PersonRequestError> {
    let words = waiting_words_input(
        state.settings(),
        handle.transaction(),
        caller,
        &caller
            .agent
            .as_ref()
            .ok_or(CallerError::AgentNotNamed)?
            .name,
    )
    .await?;
    let concealed =
        super::request_reads::conceals_request_details(state, handle.transaction(), caller).await?;
    let mut lines = vec![if summary.counts.total == 1 {
        "1 request waits on you:".to_owned()
    } else {
        format!("{} requests wait on you:", summary.counts.total)
    }];
    let items = summary
        .items
        .into_iter()
        .map(|item| {
            let (item, line) = worded_request(
                item,
                &words,
                (audience == RequestAudience::SharedChannel, concealed),
            );
            lines.push(line);
            item
        })
        .collect();
    lines.push(if summary.counts.also == 1 {
        "1 request you can also decide.".into()
    } else {
        format!("{} requests you can also decide.", summary.counts.also)
    });
    let tail = state
        .settings()
        .server_words
        .render(ServerWordPlace::InboxTail, &words);
    lines.extend(closing_lines(
        0,
        summary.counts.elsewhere,
        &words.agent,
        &if tail.is_empty() {
            tail
        } else {
            format!(" {tail}")
        },
    ));
    Ok(AgentWaitingRequestsPage {
        server_time: summary.server_time,
        text: lines.join("\n"),
        items,
        next_cursor: summary.next_cursor,
        elsewhere: summary.counts.elsewhere,
    })
}

pub(super) fn validate_audience_filters(
    audience: RequestAudience,
    filters: &WaitingRequestFilters,
) -> Result<(), PersonRequestError> {
    if audience != RequestAudience::SharedChannel {
        return Ok(());
    }
    let field = if filters.kind.is_some() {
        Some("kind")
    } else if filters.agent.is_some() {
        Some("agent")
    } else if filters.order == WaitingRequestOrder::Kind {
        Some("order")
    } else {
        None
    };
    match field {
        Some(field) => Err(PersonRequestError::Validation {
            field,
            detail: agent_only("Shared-channel sign-ins cannot select concealed request details."),
        }),
        None => Ok(()),
    }
}

pub(super) fn audience_refusal(error: anyhow::Error) -> PersonRequestError {
    match error.downcast::<CallerError>() {
        Ok(error) => error.into(),
        Err(error) => error.into(),
    }
}

async fn position(
    repository: &WaitingRequestRepository<'_, DatabaseTransaction>,
    selection: &WaitingSelection<'_>,
    options: &PageOptions,
    binding: &CursorBinding,
) -> Result<Option<WaitingAfter>, PersonRequestError> {
    let Some(position) = decode_keyset(
        binding,
        options.cursor.as_deref(),
        PersonRequestError::InvalidCursor,
    )?
    else {
        return Ok(None);
    };
    if position.sort_key != SortKey::Integer(0) {
        return Err(PersonRequestError::InvalidCursor);
    }
    repository
        .position(selection, position.id)
        .await?
        .map(Some)
        .ok_or(PersonRequestError::InvalidCursor)
}
