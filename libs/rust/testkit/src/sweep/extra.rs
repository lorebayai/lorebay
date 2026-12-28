use anyhow::{Context, Result, ensure};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use url::Url;

use crate::TwoTenants;
use crate::{OrgHandle, RunningServer, TokenHandle};

use super::mcp::tool;
use super::routes::{Target, discovery, problem, read};
use super::{Ledger, record, text};

pub async fn consent(
    server: &RunningServer,
    fixture: &TwoTenants,
    ledger: &mut Ledger,
) -> Result<()> {
    let client = register(server).await?;
    let foreign_client = register(server).await?;
    let input = json!({"client_id":client, "redirect_uri":REDIRECT, "response_type":"code",
        "code_challenge":CHALLENGE, "code_challenge_method":"S256",
        "resource":format!("{}/{}/{}", server.mcp, fixture.personal_a.slug, fixture.personal_a.id)});
    let url = consent_url(server, &input)?;
    let own = server
        .client
        .get(url.clone())
        .header("Lorebay-Client-Address", "127.0.0.1")
        .bearer_auth(&fixture.alice.browser.bearer)
        .send()
        .await?;
    ensure!(own.status() == StatusCode::OK, "own consent read");
    let foreign = server
        .client
        .get(url)
        .header("Lorebay-Client-Address", "127.0.0.1")
        .bearer_auth(&fixture.bob.browser.bearer)
        .send()
        .await?;
    problem(foreign, StatusCode::FORBIDDEN, "sign_in.wrong_account").await?;
    record(ledger, "GET", "/v1/me/sign-in-requests/authorize");
    let path = format!("/v1/namespaces/{}/sign-ins", fixture.personal_a.slug);
    let response: Value = server
        .request(Method::POST, &path, Some(&fixture.alice.browser))
        .json(&json!({"request":input, "decision":"connect", "posts":false}))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let redirect = Url::parse(text(&response, "redirect")?)?;
    let code = redirect
        .query_pairs()
        .find(|(key, _)| key == "code")
        .context("authorization code")?
        .1
        .into_owned();
    let wrong = exchange(server, &foreign_client, &code).await?;
    let status = wrong.status();
    let body: Value = wrong.json().await?;
    ensure!(
        status == StatusCode::BAD_REQUEST && body["error"] == "invalid_grant",
        "foreign client code exchange: {status} {body}"
    );
    ensure!(
        exchange(server, &client, &code).await?.status() == StatusCode::OK,
        "foreign client consumed own code"
    );
    record(ledger, "POST", "/oauth/register");
    record(ledger, "POST", "/oauth/token");
    Ok(())
}

pub async fn hand_off(
    server: &RunningServer,
    fixture: &TwoTenants,
    target: &Target,
    ledger: &mut Ledger,
) -> Result<()> {
    let waiting = tool(
        server,
        &target.namespace,
        &target.agent,
        "join_space",
        json!({"name":"pending-sweep-agent", "code":target.join_code, "new_agent":true}),
    )
    .await?;
    ensure!(
        waiting["join"] == "waiting",
        "additional agent must await consent: {waiting}"
    );
    let link = Url::parse(text(&waiting, "short_link")?)?;
    let token = link
        .path_segments()
        .and_then(Iterator::last)
        .context("hand-off token")?;
    let path = format!("/v1/namespaces/{}/links/{token}", target.namespace.slug);
    let resolved = read(server, &path, &fixture.alice.browser).await?;
    let request = format!("/v1/me/sign-in-requests/{}", text(&resolved, "request")?);
    let before = read(server, &request, &fixture.alice.browser).await?;
    for (path, template, status, code) in [
        (
            &path,
            "/v1/namespaces/{namespace}/links/{token}",
            StatusCode::NOT_FOUND,
            "not_found.generic",
        ),
        (
            &request,
            "/v1/me/sign-in-requests/{request}",
            StatusCode::FORBIDDEN,
            "sign_in.wrong_account",
        ),
    ] {
        let response = server
            .request(Method::GET, path, Some(&fixture.bob.browser))
            .send()
            .await?;
        let body = problem(response, status, code).await?;
        ensure!(
            !body.to_string().contains("pending-sweep-agent"),
            "foreign hand-off leaked its agent"
        );
        record(ledger, "GET", template);
    }
    ensure!(
        read(server, &request, &fixture.alice.browser).await? == before,
        "foreign hand-off reads changed the request"
    );
    Ok(())
}

pub async fn metadata(
    server: &RunningServer,
    namespace: &OrgHandle,
    ledger: &mut Ledger,
) -> Result<()> {
    for path in [
        "/v1/discovery",
        "/v1/skill",
        "/v1/openapi.json",
        "/openapi.json",
        "/healthz",
        "/readyz",
    ] {
        let response = server.request(Method::GET, path, None).send().await?;
        ensure!(response.status() == StatusCode::OK, "metadata {path}");
        ensure!(
            !response.text().await?.contains("tenant-private-marker"),
            "private metadata"
        );
        record(ledger, "GET", path);
    }
    let advertised = discovery(server).await?;
    let api = Url::parse(text(&advertised["bases"], "api")?)?;
    let mcp = Url::parse(text(&advertised["bases"], "mcp")?)?;
    let api_origin = api.origin().ascii_serialization();
    let mcp_origin = mcp.origin().ascii_serialization();
    let api_path = api.path().trim_end_matches('/');
    let mcp_path = mcp.path().trim_end_matches('/');
    for (key, url) in [
        ("/oauth/jwks".to_owned(), format!("{}/jwks", server.oauth)),
        (
            format!("/.well-known/oauth-authorization-server{api_path}"),
            format!("{api_origin}/.well-known/oauth-authorization-server{api_path}"),
        ),
        (
            format!("/.well-known/oauth-protected-resource{mcp_path}/{{namespace}}/{{id}}"),
            format!(
                "{mcp_origin}/.well-known/oauth-protected-resource{mcp_path}/{}/{}",
                namespace.slug, namespace.id
            ),
        ),
    ] {
        let response = server.client.get(url).send().await?;
        ensure!(response.status() == StatusCode::OK, "metadata {key}");
        ensure!(
            !response.text().await?.contains("tenant-private-marker"),
            "private metadata"
        );
        record(ledger, "GET", &key);
    }
    Ok(())
}

pub async fn previews(
    server: &RunningServer,
    target: &Target,
    [cli, browser]: [&TokenHandle; 2],
    ledger: &mut Ledger,
) -> Result<()> {
    for (method, template) in [
        (Method::POST, "/v1/namespaces/{namespace}/preview-grants"),
        (
            Method::POST,
            "/v1/namespaces/{namespace}/preview-grants/renewals",
        ),
        (
            Method::GET,
            "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}/preview",
        ),
        (
            Method::GET,
            "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}/preview/text",
        ),
        (
            Method::GET,
            "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}/preview/listing",
        ),
    ] {
        let path = target.path(template)?;
        let read = method == Method::GET;
        let mut bearers = vec![None, Some("invalid"), Some(cli.bearer.as_str())];
        // Only the reads take another account's browser session as far as the namespace check.
        if read {
            bearers.push(Some(browser.bearer.as_str()));
        }
        for base in [&server.internal, &server.public_api] {
            for &bearer in &bearers {
                let mut request = server
                    .client
                    .request(method.clone(), format!("{base}{path}"))
                    .header("Lorebay-Client-Address", "127.0.0.1");
                if let Some(bearer) = bearer {
                    request = request.bearer_auth(bearer);
                }
                // A body without a JSON type is refused before the caller is checked.
                if !read {
                    request = request.json(&json!({}));
                }
                let (status, code) = match bearer {
                    _ if base == &server.public_api => (StatusCode::NOT_FOUND, "not_found.generic"),
                    Some(bearer) if bearer == browser.bearer => {
                        (StatusCode::NOT_FOUND, "not_found.generic")
                    }
                    Some(bearer) if bearer == cli.bearer => {
                        (StatusCode::FORBIDDEN, "caller.browser_only")
                    }
                    _ => (StatusCode::UNAUTHORIZED, "auth.unauthorized"),
                };
                let body = problem(request.send().await?, status, code).await?;
                ensure!(
                    !body.to_string().contains("tenant-private-marker"),
                    "preview leaked content"
                );
            }
        }
        record(ledger, method.as_str(), template);
    }
    public_previews(server, cli, ledger).await
}

const REDIRECT: &str = "http://127.0.0.1:46137/callback";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";

async fn register(server: &RunningServer) -> Result<String> {
    let response = server.client.post(format!("{}/register", server.oauth))
        .json(&json!({"client_name":"sweep consent", "redirect_uris":[REDIRECT],
            "token_endpoint_auth_method":"none", "grant_types":["authorization_code", "refresh_token"]})).send().await?;
    let body: Value = response.error_for_status()?.json().await?;
    Ok(text(&body, "client_id")?.to_owned())
}

async fn exchange(server: &RunningServer, client: &str, code: &str) -> Result<reqwest::Response> {
    Ok(server
        .client
        .post(format!("{}/token", server.oauth))
        .form(&[
            ("grant_type", "authorization_code"),
            ("client_id", client),
            ("code", code),
            ("redirect_uri", REDIRECT),
            ("code_verifier", VERIFIER),
        ])
        .send()
        .await?)
}

async fn public_previews(
    server: &RunningServer,
    outsider: &TokenHandle,
    ledger: &mut Ledger,
) -> Result<()> {
    let origin = Url::parse(&server.mcp)?.origin().ascii_serialization();
    for suffix in [
        "still/100",
        "display",
        "pages/1",
        "pages/1/strip",
        "sprite",
        "media",
        "live",
        "tab",
        "tab/renewals",
    ] {
        let path = format!("/previews/unknown/{suffix}");
        let method = if suffix.ends_with("renewals") {
            Method::POST
        } else {
            Method::GET
        };
        for bearer in [None, Some("invalid"), Some(outsider.bearer.as_str())] {
            let mut request = server
                .client
                .request(method.clone(), format!("{origin}{path}"));
            if let Some(bearer) = bearer {
                request = request.bearer_auth(bearer);
            }
            let (status, code) = if suffix == "live" {
                (StatusCode::NOT_FOUND, "not_found.generic")
            } else {
                (StatusCode::FORBIDDEN, "previews.grant_refused")
            };
            let body = problem(request.send().await?, status, code).await?;
            ensure!(body.get("exit_code").is_none(), "public preview exit_code");
        }
        record(ledger, method.as_str(), &path);
    }
    Ok(())
}

fn consent_url(server: &RunningServer, input: &Value) -> Result<Url> {
    let mut url = Url::parse(&format!(
        "{}/v1/me/sign-in-requests/authorize",
        server.internal
    ))?;
    for (key, value) in input.as_object().context("consent input")? {
        url.query_pairs_mut()
            .append_pair(key, value.as_str().context("consent value")?);
    }
    Ok(url)
}
