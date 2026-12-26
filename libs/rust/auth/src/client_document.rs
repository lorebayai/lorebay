use std::error::Error as StdError;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Arc;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use ipnet::{Ipv4Net, Ipv6Net};
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::redirect::Policy;
use reqwest::{Client, Response, StatusCode, header};
use thiserror::Error;
use tokio::net::lookup_host;
use url::{Host, Url};

use crate::AppDocumentSettings;

/// Reads the client metadata document an app publishes at its `https` address.
pub trait ClientDocumentSource: Send + Sync {
    /// Returns the body of the document at `url`, at most `sign_in.advanced.app_document.size`.
    fn fetch<'a>(
        &'a self,
        url: &'a Url,
    ) -> BoxFuture<'a, Result<Vec<u8>, ClientDocumentFetchError>>;
}

/// Why a client metadata document could not be read.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum ClientDocumentFetchError {
    /// The address answered with something other than a JSON document and status 200.
    #[error("the address did not answer with a JSON document")]
    Response,
    /// The document is over the size limit.
    #[error("the document is too large")]
    TooLarge,
    /// No answer, or a passing failure; a later try may work.
    #[error("the address could not be reached")]
    Unreachable,
}

/// The source that reads documents from public internet addresses only.
pub fn default_client_document_source(
    limits: &AppDocumentSettings,
) -> anyhow::Result<Arc<dyn ClientDocumentSource>> {
    let client = Client::builder()
        .https_only(true)
        // A redirect to an IP address would connect without passing the resolver.
        .redirect(Policy::none())
        .no_proxy()
        .referer(false)
        // Another crate's features could turn these on; the size limit counts the bytes sent.
        .no_brotli()
        .no_deflate()
        .no_gzip()
        .no_zstd()
        .timeout(limits.timeout)
        .user_agent("lorebay")
        .dns_resolver(PublicAddresses)
        .build()?;
    let size = limits.size;
    Ok(Arc::new(PublicWeb { client, size }))
}

struct PublicWeb {
    client: Client,
    /// The largest document in bytes.
    size: usize,
}

impl ClientDocumentSource for PublicWeb {
    fn fetch<'a>(
        &'a self,
        url: &'a Url,
    ) -> BoxFuture<'a, Result<Vec<u8>, ClientDocumentFetchError>> {
        async move {
            // An IP address in the URL never reaches the resolver that checks addresses.
            if !matches!(url.host(), Some(Host::Domain(_))) {
                return Err(ClientDocumentFetchError::Unreachable);
            }
            let response = self
                .client
                .get(url.clone())
                .header(header::ACCEPT, "application/json")
                .send()
                .await
                .map_err(|error| {
                    tracing::debug!(error = ?error.without_url(), "client metadata fetch failed");
                    ClientDocumentFetchError::Unreachable
                })?;
            read_document(response, self.size).await
        }
        .boxed()
    }
}

/// Resolves a host only when every address it has is public.
struct PublicAddresses;

impl Resolve for PublicAddresses {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(public_addresses(name))
    }
}

async fn public_addresses(name: Name) -> Result<Addrs, Box<dyn StdError + Send + Sync>> {
    let addresses: Vec<_> = lookup_host((name.as_str(), 0)).await?.collect();
    if addresses.is_empty() || !addresses.iter().all(|address| is_public(address.ip())) {
        return Err("the host has no public address".into());
    }
    Ok(Box::new(addresses.into_iter()))
}

// The IPv4 special-purpose blocks that aren't public, then multicast and reserved space.
const NON_PUBLIC_V4: [Ipv4Net; 15] = [
    Ipv4Net::new_assert(Ipv4Addr::new(0, 0, 0, 0), 8),
    Ipv4Net::new_assert(Ipv4Addr::new(10, 0, 0, 0), 8),
    Ipv4Net::new_assert(Ipv4Addr::new(100, 64, 0, 0), 10),
    Ipv4Net::new_assert(Ipv4Addr::new(127, 0, 0, 0), 8),
    Ipv4Net::new_assert(Ipv4Addr::new(169, 254, 0, 0), 16),
    Ipv4Net::new_assert(Ipv4Addr::new(172, 16, 0, 0), 12),
    Ipv4Net::new_assert(Ipv4Addr::new(192, 0, 0, 0), 24),
    Ipv4Net::new_assert(Ipv4Addr::new(192, 0, 2, 0), 24),
    Ipv4Net::new_assert(Ipv4Addr::new(192, 88, 99, 0), 24),
    Ipv4Net::new_assert(Ipv4Addr::new(192, 168, 0, 0), 16),
    Ipv4Net::new_assert(Ipv4Addr::new(198, 18, 0, 0), 15),
    Ipv4Net::new_assert(Ipv4Addr::new(198, 51, 100, 0), 24),
    Ipv4Net::new_assert(Ipv4Addr::new(203, 0, 113, 0), 24),
    Ipv4Net::new_assert(Ipv4Addr::new(224, 0, 0, 0), 4),
    Ipv4Net::new_assert(Ipv4Addr::new(240, 0, 0, 0), 4),
];

const GLOBAL_UNICAST_V6: Ipv6Net =
    Ipv6Net::new_assert(Ipv6Addr::new(0x2000, 0, 0, 0, 0, 0, 0, 0), 3);

// Protocol assignments, documentation, and 6to4, which carries an IPv4 address inside it.
const NON_PUBLIC_V6: [Ipv6Net; 4] = [
    Ipv6Net::new_assert(Ipv6Addr::new(0x2001, 0, 0, 0, 0, 0, 0, 0), 23),
    Ipv6Net::new_assert(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 0), 32),
    Ipv6Net::new_assert(Ipv6Addr::new(0x2002, 0, 0, 0, 0, 0, 0, 0), 16),
    Ipv6Net::new_assert(Ipv6Addr::new(0x3fff, 0, 0, 0, 0, 0, 0, 0), 20),
];

fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => !NON_PUBLIC_V4.iter().any(|block| block.contains(&address)),
        IpAddr::V6(address) => {
            GLOBAL_UNICAST_V6.contains(&address)
                && !NON_PUBLIC_V6.iter().any(|block| block.contains(&address))
        }
    }
}

async fn read_document(
    mut response: Response,
    size: usize,
) -> Result<Vec<u8>, ClientDocumentFetchError> {
    let status = response.status();
    if status.is_server_error()
        || matches!(
            status,
            StatusCode::REQUEST_TIMEOUT | StatusCode::TOO_MANY_REQUESTS
        )
    {
        return Err(ClientDocumentFetchError::Unreachable);
    }
    if status != StatusCode::OK || !is_json(&response) {
        return Err(ClientDocumentFetchError::Response);
    }
    // A declared size is refused before a slow body can hold one of the few reads in flight.
    if response
        .content_length()
        .is_some_and(|length| length > size as u64)
    {
        return Err(ClientDocumentFetchError::TooLarge);
    }
    let mut document = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| ClientDocumentFetchError::Unreachable)?
    {
        if chunk.len() > size - document.len() {
            return Err(ClientDocumentFetchError::TooLarge);
        }
        document.extend_from_slice(&chunk);
    }
    Ok(document)
}

fn is_json(response: &Response) -> bool {
    response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .map(|media_type| media_type.trim().to_ascii_lowercase())
        .and_then(|media_type| media_type.strip_prefix("application/").map(str::to_owned))
        .is_some_and(|subtype| subtype == "json" || subtype.ends_with("+json"))
}

#[cfg(test)]
mod tests {
    use std::io::{Error, ErrorKind};
    use std::pin::Pin;
    use std::task::{Context, Poll};

    use axum::body::{Bytes, HttpBody};
    use axum::http::Response as HttpResponse;
    use http_body::{Frame, SizeHint};
    use reqwest::{Body, Response, header};

    use super::{ClientDocumentFetchError, is_public, read_document};

    const LIMIT: usize = 5 * 1024;

    /// A body that may declare a length, then sends one chunk or drops the connection.
    struct Sent(Option<u64>, Option<Bytes>);

    impl HttpBody for Sent {
        type Data = Bytes;
        type Error = Error;

        fn poll_frame(
            mut self: Pin<&mut Self>,
            _: &mut Context<'_>,
        ) -> Poll<Option<Result<Frame<Bytes>, Error>>> {
            let chunk = self.1.take().ok_or(ErrorKind::ConnectionReset.into());
            Poll::Ready(Some(chunk.map(Frame::data)))
        }

        fn size_hint(&self) -> SizeHint {
            self.0.map_or_else(SizeHint::default, SizeHint::with_exact)
        }
    }

    fn answer(status: u16, content_type: &str, bytes: usize) -> Response {
        Response::from(
            HttpResponse::builder()
                .status(status)
                .header(header::CONTENT_TYPE, content_type)
                .body(vec![b'x'; bytes])
                .unwrap(),
        )
    }

    #[test]
    fn is_public_accepts_only_public_internet_addresses() {
        for address in ["93.184.216.34", "172.32.0.1", "2606:4700:4700::1111"] {
            assert!(is_public(address.parse().unwrap()), "{address}");
        }
        for address in [
            "0.0.0.0",
            "10.1.2.3",
            "100.64.0.1",
            "127.0.0.1",
            "169.254.169.254",
            "172.31.255.255",
            "192.168.1.1",
            "224.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::ffff:127.0.0.1",
            "64:ff9b::a00:1",
            "2001:db8::1",
            "2002:7f00:1::",
            "fc00::1",
            "fe80::1",
            "ff02::1",
        ] {
            assert!(!is_public(address.parse().unwrap()), "{address}");
        }
    }

    #[tokio::test]
    async fn read_document_returns_a_json_body_up_to_the_limit() {
        let response = answer(200, "application/cimd+json; charset=utf-8", 5120);
        let document = read_document(response, LIMIT);

        assert_eq!(document.await.unwrap().len(), 5120);
    }

    #[tokio::test]
    async fn read_document_refuses_a_body_over_the_limit_declared_or_not() {
        let cases = [
            Sent(Some(10_000_000), None),
            Sent(None, Some(Bytes::from(vec![b'x'; 5121]))),
        ];

        for body in cases {
            let declared = body.0;
            let response = Response::from(
                HttpResponse::builder()
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::wrap(body))
                    .unwrap(),
            );

            let result = read_document(response, LIMIT).await;

            assert_eq!(
                result,
                Err(ClientDocumentFetchError::TooLarge),
                "{declared:?}"
            );
        }
    }

    #[tokio::test]
    async fn read_document_refuses_other_answers() {
        let cases = [
            (
                200,
                "application/json",
                5121,
                ClientDocumentFetchError::TooLarge,
            ),
            (200, "text/html", 2, ClientDocumentFetchError::Response),
            (
                302,
                "application/json",
                2,
                ClientDocumentFetchError::Response,
            ),
            (
                404,
                "application/json",
                2,
                ClientDocumentFetchError::Response,
            ),
            (
                429,
                "application/json",
                2,
                ClientDocumentFetchError::Unreachable,
            ),
            (503, "text/html", 2, ClientDocumentFetchError::Unreachable),
        ];

        for (status, content_type, bytes, expected) in cases {
            let result = read_document(answer(status, content_type, bytes), LIMIT).await;

            assert_eq!(result, Err(expected), "{status} {content_type} {bytes}");
        }
    }
}
