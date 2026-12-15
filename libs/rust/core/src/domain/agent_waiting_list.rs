use lorebay_types::{CursorBinding, SortKey, sha256_hex};
use serde::Serialize;
use typed_builder::TypedBuilder;

use super::agent_waiting::{
    closing_lines, readable_waiting_spaces, waiting_words_input, worded_request,
};
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::person_request_list::{RequestProjectionMode, project_requests};
use super::space_access::check_active_person;
use super::stored::{valid_wire_time, wire_time};
use crate::entity::space_person_request;
use crate::repository::{
    SpaceReach, WaitingAccess, WaitingAfter, WaitingRequestRepository, WaitingSelection,
};
use crate::{
    CallTarget, Caller, CallerError, LibraryState, OperationHandle, PageOptions,
    PersonRequestError, PersonRequestListItem, RequestAudience, ServerWordPlace, WaitingRequest,
    WaitingRequestFilters, WaitingRequestView,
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
    options.validate()?;
    filters.validate()?;
    let scope =
        serde_json::to_string(&(&caller.tenant_id, &filters)).map_err(anyhow::Error::from)?;
    let binding = cursor_binding(
        format!("agent-waiting-requests:{}", sha256_hex(&scope)),
        1,
        caller,
    );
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
            agent_page(
                state,
                handle,
                caller,
                AgentWaitingRead {
                    options: &options,
                    filters: &filters,
                    binding: &binding,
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
    filters: &'a WaitingRequestFilters,
    binding: &'a CursorBinding,
    audience: RequestAudience,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct WaitingSummary {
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
    let after = position(read.options, read.binding)?;
    let repository = WaitingRequestRepository::builder()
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
    let selection = WaitingSelection {
        space: read.filters.space.as_deref(),
        agent: read.filters.agent.as_deref(),
        kind: read.filters.kind.as_deref(),
        reach: Some(SpaceReach::Inside(&allowed)),
    };
    let mut rows = repository
        .page(
            &selection,
            (read.filters.view, read.filters.order),
            after.as_ref(),
            read.options.page_size + 1,
        )
        .await?;
    let more = rows.len() as u64 > read.options.page_size;
    rows.truncate(read.options.page_size as usize);
    let summaries = project_requests(handle, caller, &rows, RequestProjectionMode::Summary).await?;
    let next_cursor = waiting_cursor(read.binding, &summaries, &rows, more)?;
    let (total, _) = repository.head(&selection).await?;
    let also = repository.also_count(&selection).await?;
    let (elsewhere, _) = repository
        .head(&WaitingSelection {
            reach: Some(SpaceReach::Outside(&allowed)),
            ..Default::default()
        })
        .await?;
    agent_answer(
        state,
        handle,
        caller,
        WaitingSummary {
            items: summaries,
            counts: WaitingCounts {
                total,
                also,
                elsewhere,
            },
            next_cursor,
        },
        read.audience,
    )
    .await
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
    let mut lines = vec![if summary.counts.total == 1 {
        "1 request waits on you:".to_owned()
    } else {
        format!("{} requests wait on you:", summary.counts.total)
    }];
    let items = summary
        .items
        .into_iter()
        .map(|item| {
            let (item, line) =
                worded_request(item, &words, audience == RequestAudience::SharedChannel);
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
        server_time: super::time::now_millis()?,
        text: lines.join("\n"),
        items,
        next_cursor: summary.next_cursor,
        elsewhere: summary.counts.elsewhere,
    })
}

fn audience_refusal(error: anyhow::Error) -> PersonRequestError {
    match error.downcast::<CallerError>() {
        Ok(error) => error.into(),
        Err(error) => error.into(),
    }
}

fn waiting_cursor(
    binding: &CursorBinding,
    items: &[PersonRequestListItem],
    rows: &[space_person_request::Model],
    more: bool,
) -> Result<Option<String>, PersonRequestError> {
    items
        .last()
        .zip(rows.last())
        .filter(|_| more)
        .map(|(item, row)| {
            let value = serde_json::to_string(&WaitingAfter {
                kind: Some(row.kind.clone()),
                space: item.space.slug.clone(),
                created_at: wire_time(row.created_at),
                id: row.id,
            })
            .map_err(anyhow::Error::from)?;
            Ok(encode_keyset(binding, SortKey::Text(value), row.id))
        })
        .transpose()
}

fn position(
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
    let id = position.id;
    let SortKey::Text(value) = position.sort_key else {
        return Err(PersonRequestError::InvalidCursor);
    };
    serde_json::from_str::<WaitingAfter>(&value)
        .ok()
        .filter(|position| {
            valid_wire_time(position.created_at)
                && !position.space.is_empty()
                && position
                    .kind
                    .as_deref()
                    .is_some_and(|kind| matches!(kind, "agent_join" | "knowledge"))
                && position.id == id
        })
        .map(Some)
        .ok_or(PersonRequestError::InvalidCursor)
}
