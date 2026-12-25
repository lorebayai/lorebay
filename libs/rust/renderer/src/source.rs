use futures_util::{StreamExt, TryStreamExt};
use lorebay_types::Secret;
use reqwest::redirect::Policy;
use reqwest::{Client, Error as HttpError};
use url::Url;

use crate::config::LimitSettings;
use crate::runtime::{BoxError, SourceBody};

/// Reads versions from the render source route.
#[derive(Clone, Debug)]
pub(crate) struct HttpSources {
    http: Client,
}

impl HttpSources {
    pub(crate) fn new(limits: &LimitSettings) -> Result<Self, HttpError> {
        let http = Client::builder()
            .redirect(Policy::none())
            .connect_timeout(limits.source_connect)
            .read_timeout(limits.source_read)
            .build()?;
        Ok(Self { http })
    }

    pub(crate) async fn open(
        &self,
        source: Url,
        grant: Secret<String>,
    ) -> Result<SourceBody, BoxError> {
        let response = self
            .http
            .get(source)
            .bearer_auth(grant.expose())
            .send()
            .await
            .map_err(HttpError::without_url)?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("the render source answered {status}").into());
        }
        Ok(SourceBody {
            length: response.content_length(),
            chunks: response
                .bytes_stream()
                .map_err(|error| BoxError::from(error.without_url()))
                .boxed(),
        })
    }
}
