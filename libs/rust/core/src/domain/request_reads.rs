use sea_orm::DatabaseTransaction;
use serde::Serialize;
use utoipa::ToSchema;

use super::agent_waiting::{generic_request_notice, generic_waiting_sentence, waiting_words_input};
use super::agent_waiting_list::audience_refusal;
use crate::{
    Caller, LibraryState, Page, PageOptions, PersonRequest, PersonRequestError,
    PersonRequestFilters, PersonRequestListItem, PersonRequestStatus, RequestAudience,
    ServerWordsInput, list_person_requests,
};

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub enum RequestRead<T> {
    Full(T),
    Waiting { say: String, address: String },
}

impl<T> RequestRead<T> {
    pub fn map<U>(self, convert: impl FnOnce(T) -> U) -> RequestRead<U> {
        match self {
            Self::Full(value) => RequestRead::Full(convert(value)),
            Self::Waiting { say, address } => RequestRead::Waiting { say, address },
        }
    }

    pub(super) fn full(&self) -> Option<&T> {
        match self {
            Self::Full(value) => Some(value),
            Self::Waiting { .. } => None,
        }
    }

    pub fn try_map<U, E>(
        self,
        convert: impl FnOnce(T) -> Result<U, E>,
    ) -> Result<RequestRead<U>, E> {
        Ok(match self {
            Self::Full(value) => RequestRead::Full(convert(value)?),
            Self::Waiting { say, address } => RequestRead::Waiting { say, address },
        })
    }
}

/// Presents only a notice and link for a shared-channel sign-in.
pub async fn present_person_request(
    state: &LibraryState,
    caller: &Caller,
    request: PersonRequest,
) -> Result<RequestRead<PersonRequest>, PersonRequestError> {
    Ok(match shared_request_words(state, caller).await? {
        Some(words) => waiting_read(&request.details, &words),
        None => RequestRead::Full(request),
    })
}

/// Lists only notices and links for a shared-channel sign-in.
pub async fn list_request_reads(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    options: PageOptions,
    filters: PersonRequestFilters,
) -> Result<Page<RequestRead<PersonRequestListItem>>, PersonRequestError> {
    let page = list_person_requests(state, caller, space, options, filters).await?;
    let words = shared_request_words(state, caller).await?;
    Ok(Page {
        items: page
            .items
            .into_iter()
            .map(|item| match &words {
                Some(words) => waiting_read(&item, words),
                None => RequestRead::Full(item),
            })
            .collect(),
        next_cursor: page.next_cursor,
    })
}

pub(super) async fn shared_request_words(
    state: &LibraryState,
    caller: &Caller,
) -> Result<Option<ServerWordsInput>, PersonRequestError> {
    if !caller.is_agent() {
        return Ok(None);
    }
    state
        .run_server_read(async |handle| {
            let tx = handle.transaction();
            if !conceals_request_details(state, tx, caller)
                .await
                .map_err(audience_refusal)?
            {
                return Ok(None);
            }
            Ok(Some(
                waiting_words_input(state.settings(), tx, caller, "").await?,
            ))
        })
        .await
}

fn waiting_read<T>(request: &PersonRequestListItem, words: &ServerWordsInput) -> RequestRead<T> {
    waiting_notice(
        (
            &request.id,
            request.space.as_ref().map(|space| space.slug.as_str()),
        ),
        words,
        request.status,
    )
}

pub(super) fn waiting_notice<T>(
    (id, space): (&str, Option<&str>),
    words: &ServerWordsInput,
    status: PersonRequestStatus,
) -> RequestRead<T> {
    let (address, _) = generic_waiting_sentence(
        &words.host,
        (&words.namespace, &words.namespace_id),
        space,
        id,
        Some(id),
    );
    let say = generic_request_notice(&address, status);
    RequestRead::Waiting { say, address }
}

pub(super) async fn conceals_request_details(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
) -> anyhow::Result<bool> {
    Ok(
        state.request_audience(tx, caller).await? == RequestAudience::SharedChannel
            && state
                .relay_sign_in(tx, caller)
                .await?
                .is_none_or(|sign_in| !sign_in.unattended),
    )
}
