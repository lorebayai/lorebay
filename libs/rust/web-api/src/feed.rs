use std::collections::{BTreeSet, HashSet};
use std::fmt;

use axum::extract::State;
use axum::{Json, Router, routing::get};
use lorebay_core::{FeedError, FeedFilters, FeedPage, FeedPosition, SpaceAccessError, list_feed};
use lorebay_problem::ProblemDocument;
use serde::de::{Error, IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use uuid::Uuid;

use crate::extract::{ApiPath, ApiQuery};
use crate::problems::ApiProblem;
use crate::{ApiCaller, WebApiState};

#[derive(Default)]
pub(crate) struct FeedQuery {
    filters: FeedFilters,
    position: FeedPosition,
    too_many_cards: bool,
}

impl<'de> Deserialize<'de> for FeedQuery {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(QueryFields)
    }
}

struct QueryFields;

impl<'de> Visitor<'de> for QueryFields {
    type Value = FeedQuery;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Feed query parameters")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<FeedQuery, M::Error> {
        let mut query = FeedQuery::default();
        let mut seen = HashSet::new();
        let mut card_count = 0;
        while let Some(key) = map.next_key::<String>()? {
            if !matches!(key.as_str(), "kind" | "cards") && !seen.insert(key.clone()) {
                return Err(M::Error::custom("Repeated Feed query parameter"));
            }
            match key.as_str() {
                "space" => query.filters.space = Some(map.next_value()?),
                "goal" => query.filters.goal = Some(map.next_value()?),
                "agent" => query.filters.agent = Some(map.next_value()?),
                "person" => query.filters.person = Some(map.next_value()?),
                "kind" => {
                    query.filters.kinds.insert(map.next_value()?);
                }
                "since" => query.filters.since = Some(map.next_value()?),
                "cards" => {
                    let cards = query.filters.cards.get_or_insert_with(BTreeSet::new);
                    read_cards::<M::Error>(&map.next_value::<String>()?, cards, &mut card_count)?;
                }
                "include_muted" => query.filters.include_muted = map.next_value()?,
                "limit" => query.position.limit = Some(map.next_value()?),
                "cursor" => query.position.cursor = Some(map.next_value()?),
                "before" => query.position.before = Some(map.next_value()?),
                "before_card" => query.position.before_card = Some(map.next_value()?),
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        query.too_many_cards = card_count > 100;
        Ok(query)
    }
}

fn read_cards<E: Error>(
    value: &str,
    cards: &mut BTreeSet<Uuid>,
    count: &mut usize,
) -> Result<(), E> {
    for id in value.split(',') {
        *count += 1;
        // Bound parsing so the handler can report the card limit as a validation error.
        if *count <= 100 {
            cards.insert(id.parse::<Uuid>().map_err(E::custom)?);
        }
    }
    Ok(())
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/feed",
    operation_id = "list_feed",
    params(
        ("namespace" = String, Path, description = "The namespace slug"),
        ("space" = Option<String>, Query, description = "Read one space's Activity"),
        ("goal" = Option<String>, Query, description = "Goal key within the space"),
        ("agent" = Option<String>, Query),
        ("person" = Option<String>, Query),
        ("kind" = Option<Vec<String>>, Query, style = Form, explode),
        ("since" = Option<String>, Query, description = "Earliest change time, in RFC 3339"),
        ("before" = Option<String>, Query, description = "Resume before this RFC 3339 time"),
        ("before_card" = Option<String>, Query, description = "Card ID to break a tie at before"),
        ("cards" = Option<Vec<String>>, Query, style = Form, explode),
        ("include_muted" = Option<bool>, Query),
        ("limit" = Option<usize>, Query, description = "Cards per part, 1 to 100. Defaults to 25."),
        ("cursor" = Option<String>, Query),
    ),
    responses(
        (status = 200, body = FeedPage),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn list<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    ApiPath(namespace): ApiPath<String>,
    ApiQuery(query): ApiQuery<FeedQuery>,
) -> Result<Json<FeedPage>, ApiProblem> {
    if query.too_many_cards {
        return Err(ApiProblem::invalid(
            "cards",
            "invalid",
            "Give at most 100 card IDs.",
        ));
    }
    list_feed(
        state.library(),
        &caller,
        &namespace,
        query.filters,
        query.position,
    )
    .await
    .map(Json)
    .map_err(feed_problem)
}

fn feed_problem(error: FeedError) -> ApiProblem {
    match error {
        FeedError::PersonOnly => ApiProblem::new(
            lorebay_problem::ErrorCode {
                code: "caller.person_only",
                status: 403,
                title: "People only",
                exit_code: 1,
            },
            error.to_string(),
        ),
        FeedError::NotFound | FeedError::Space(SpaceAccessError::NotFound) => {
            ApiProblem::not_found()
        }
        FeedError::Caller(error) => error.into(),
        FeedError::Space(error) => error.into(),
        FeedError::Tenant(error) => error.into(),
        FeedError::Invalid(field, detail) => ApiProblem::invalid(field, "invalid", detail),
        other => ApiProblem::internal(&other),
    }
}

/// Mounts namespace Feed and space Activity under the host's API prefix.
pub fn feed_routes<S: WebApiState>() -> Router<S> {
    Router::new().route("/namespaces/{namespace}/feed", get(list::<S>))
}
