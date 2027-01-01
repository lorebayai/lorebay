use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;

use axum::extract::State;
use axum::{Json, Router, routing::get};
use lorebay_core::{
    FeedError, FeedFilters, FeedPage, FeedPosition, SeenMutes, SeenRead, SpaceAccessError,
    list_feed,
};
use lorebay_http::{CALLER_BROWSER_ONLY, malformed};
use lorebay_messages::{Value as MessageValue, message};
use lorebay_problem::{ErrorCode, ProblemDocument};
use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer};

use crate::extract::{ApiPath, ApiQuery};
use crate::problems::ApiProblem;
use crate::{ApiCaller, WebApiState, messages};

pub(crate) struct CatchUpQuery {
    fields: BTreeMap<String, Vec<String>>,
    strict: bool,
}

impl<'de> Deserialize<'de> for CatchUpQuery {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Fields;
        impl<'de> Visitor<'de> for Fields {
            type Value = CatchUpQuery;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("seen-state query parameters")
            }

            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<CatchUpQuery, M::Error> {
                let mut fields = BTreeMap::<_, Vec<_>>::new();
                while let Some((key, value)) = map.next_entry()? {
                    fields.entry(key).or_default().push(value);
                }
                Ok(CatchUpQuery {
                    fields,
                    strict: false,
                })
            }
        }
        deserializer.deserialize_map(Fields)
    }
}

impl CatchUpQuery {
    fn feed(mut self, filter_ids: usize) -> Result<(FeedFilters, FeedPosition), ApiProblem> {
        if self
            .fields
            .iter()
            .any(|(key, values)| !matches!(key.as_str(), "cards" | "kind") && values.len() > 1)
        {
            return Err(malformed().into());
        }
        let mut filters = self.filters()?;
        filters.since = self.one("since")?;
        filters.include_muted = self.one("include_muted")?.unwrap_or_default();
        let position = FeedPosition {
            limit: self.one("limit")?,
            cursor: self.one("cursor")?,
            before: self.one("before")?,
            before_card: self.one("before_card")?,
        };
        if self.fields.contains_key("cards") {
            let cards = self.fields.remove("cards").unwrap_or_default();
            let mut ids = BTreeSet::new();
            for (index, card) in cards.iter().flat_map(|cards| cards.split(',')).enumerate() {
                if index == filter_ids {
                    return Err(ApiProblem::invalid(
                        "cards",
                        "invalid",
                        message!(
                            messages,
                            "web-api-validation-failed-feed-cards",
                            max =
                                MessageValue::Count(i64::try_from(filter_ids).unwrap_or(i64::MAX))
                        ),
                    ));
                }
                ids.insert(card.parse().map_err(|_| malformed())?);
            }
            filters.cards = Some(ids);
        }
        Ok((filters, position))
    }

    fn filters(&mut self) -> Result<FeedFilters, ApiProblem> {
        Ok(FeedFilters {
            space: self.one("space")?,
            goal: self.one("goal")?,
            agent: self.one("agent")?,
            person: self.one("person")?,
            kinds: self.kinds(),
            ..Default::default()
        })
    }

    fn kinds(&mut self) -> BTreeSet<String> {
        self.fields
            .remove("kind")
            .unwrap_or_default()
            .into_iter()
            .collect()
    }

    pub(crate) fn seen(mut self) -> Result<SeenRead, ApiProblem> {
        self.strict = true;
        let read = match self.one::<String>("read")?.as_deref() {
            Some("unseen_cards") => SeenRead::UnseenCards {
                filters: self.filters()?,
                mutes: self.mutes()?,
                limit: self.one("limit")?,
                cursor: self.one("cursor")?,
            },
            Some("card_states") => SeenRead::CardStates {
                cards: self.list("cards")?,
                mutes: self.mutes()?,
            },
            Some("counts") => SeenRead::Counts {
                space: self.one("space")?,
                spaces: self.list("spaces")?,
                kinds: self.kinds(),
                bars: self.one("bars")?,
            },
            Some("changed_spaces") => SeenRead::ChangedSpaces {
                spaces: self.list("spaces")?,
                limit: self.one("limit")?,
                cursor: self.one("cursor")?,
            },
            Some("halos") => SeenRead::Halos {
                ids: self.list("ids")?,
            },
            Some("live_view") => SeenRead::LiveView {
                space: self.one("space")?.ok_or_else(|| invalid("space"))?,
                goal: self.one("goal")?,
                task: self.one("task")?,
            },
            _ => return Err(invalid("read")),
        };
        if let Some((field, _)) = self.fields.first_key_value() {
            return Err(invalid(field));
        }
        Ok(read)
    }

    fn one<T: FromStr>(&mut self, field: &str) -> Result<Option<T>, ApiProblem> {
        match self.fields.remove(field).as_deref() {
            None => Ok(None),
            Some([value]) if !self.strict || !value.is_empty() => {
                value.parse().map(Some).map_err(|_| self.invalid(field))
            }
            _ => Err(self.invalid(field)),
        }
    }

    fn list<T: FromStr>(&mut self, field: &str) -> Result<Vec<T>, ApiProblem> {
        let values = self.fields.remove(field).unwrap_or_default();
        let mut list = Vec::new();
        for value in values.iter().flat_map(|value| value.split(',')) {
            if value.is_empty() {
                return Err(self.invalid(field));
            }
            list.push(value.parse().map_err(|_| self.invalid(field))?);
        }
        Ok(list)
    }

    fn invalid(&self, field: &str) -> ApiProblem {
        if self.strict {
            invalid(field)
        } else {
            malformed().into()
        }
    }

    fn mutes(&mut self) -> Result<SeenMutes, ApiProblem> {
        match self.one::<String>("mutes")?.as_deref() {
            None | Some("apply") => Ok(SeenMutes::Apply),
            Some("show") => Ok(SeenMutes::Show),
            _ => Err(invalid("mutes")),
        }
    }
}

fn invalid(field: &str) -> ApiProblem {
    ApiProblem::invalid(
        field,
        "invalid",
        message!(messages, "web-api-validation-failed-seen-read"),
    )
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/feed",
    operation_id = "list_feed",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = Option<String>, Query, description = "Read one space's Activity"),
        ("goal" = Option<String>, Query, description = "Goal key or ID within the required space; includes changes of its tasks"),
        ("agent" = Option<String>, Query),
        ("person" = Option<String>, Query),
        ("kind" = Option<Vec<String>>, Query, style = Form, explode),
        ("since" = Option<String>, Query, description = "Only cards with a matching change at or after this RFC 3339 time"),
        ("before" = Option<String>, Query, description = "Resume before this RFC 3339 time"),
        ("before_card" = Option<String>, Query, description = "Card ID to break a tie at before"),
        ("cards" = Option<Vec<String>>, Query, style = Form, explode),
        ("include_muted" = Option<bool>, Query),
        ("limit" = Option<usize>, Query, description = "Cards per part: 25 unless the server sets another, and at most 100 unless it sets more."),
        ("cursor" = Option<String>, Query),
    ),
    responses(
        (status = 200, body = FeedPage),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "agent.no_space; agent.disconnected; agent.declined; agent.join_waiting; space.sponsor_removed; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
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
    ApiQuery(query): ApiQuery<CatchUpQuery>,
) -> Result<Json<FeedPage>, ApiProblem> {
    let (filters, position) = query.feed(state.library().settings().core.filter_ids)?;
    list_feed(state.library(), &caller, &namespace, filters, position)
        .await
        .map(Json)
        .map_err(feed_problem)
}

const CALLER_PERSON_ONLY: ErrorCode = ErrorCode {
    code: "caller.person_only",
    status: 403,
    title: "People only",
    exit_code: 1,
};

const MUTES_TOO_MANY: ErrorCode = ErrorCode {
    code: "mutes.too_many",
    status: 409,
    title: "Too many mutes",
    exit_code: 1,
};

pub(crate) fn feed_problem(error: FeedError) -> ApiProblem {
    match error {
        FeedError::BrowserOnly(_) => ApiProblem::new(CALLER_BROWSER_ONLY, error.message()),
        FeedError::Timeout => lorebay_http::server_timeout().into(),
        FeedError::MutesUnsupported => lorebay_http::feature_unsupported("mutes").into(),
        FeedError::PersonOnly(_) => ApiProblem::new(CALLER_PERSON_ONLY, error.message()),
        FeedError::SeenStateUnsupported => lorebay_http::feature_unsupported("seen_state").into(),
        FeedError::TooManyMutes { .. } => ApiProblem::new(MUTES_TOO_MANY, error.message()),
        FeedError::NotFound | FeedError::Space(SpaceAccessError::NotFound) => {
            ApiProblem::not_found()
        }
        FeedError::Caller(error) => error.into(),
        FeedError::Space(error) => error.into(),
        FeedError::Tenant(error) => error.into(),
        FeedError::Invalid(field, _) => ApiProblem::invalid(field, "invalid", error.message()),
        other => ApiProblem::internal(&other),
    }
}

/// Mounts namespace Feed and space Activity under the host's API prefix.
pub fn feed_routes<S: WebApiState>() -> Router<S> {
    Router::new().route("/namespaces/{namespace}/feed", get(list::<S>))
}
