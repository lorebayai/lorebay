use anyhow::{Result, ensure};
use futures_util::future::LocalBoxFuture;
use lorebay_testkit::TwoTenants;
use lorebay_testkit::{
    AuthKind, CaseDriver, HostCases, OrgHandle, PersonHandle, RouteCase, RunningServer, TokenHandle,
};
use lorebay_testkit::{assert_isolation_problem as problem, read_isolation_json as read};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use super::caller_token;

pub fn host_cases() -> HostCases {
    HostCases::builder()
        .routes(vec![
            RouteCase::builder()
                .method("GET")
                .path("/v1/ref/namespaces/{namespace}/facts")
                .run(namespace_facts_case as CaseDriver)
                .build(),
            RouteCase::builder()
                .method("GET")
                .path("/v1/ref/namespaces/{namespace}/deletion-preview")
                .run(deletion_preview_case as CaseDriver)
                .build(),
            RouteCase::builder()
                .method("DELETE")
                .path("/v1/ref/namespaces/{namespace}")
                .run(delete_org_case as CaseDriver)
                .build(),
            RouteCase::builder()
                .method("POST")
                .path("/v1/ref/orgs")
                .run(create_org_case as CaseDriver)
                .build(),
            RouteCase::builder()
                .method("POST")
                .path("/v1/ref/orgs/{org}/people")
                .run(add_person_case as CaseDriver)
                .build(),
            RouteCase::builder()
                .method("POST")
                .path("/v1/ref/vendor-keys")
                .run(vendor_key_case as CaseDriver)
                .build(),
        ])
        .build()
}

fn deletion_preview_case<'a>(
    server: &'a RunningServer,
    fixture: &'a TwoTenants,
) -> LocalBoxFuture<'a, Result<()>> {
    Box::pin(org_refusals(server, fixture, Method::GET))
}

fn delete_org_case<'a>(
    server: &'a RunningServer,
    fixture: &'a TwoTenants,
) -> LocalBoxFuture<'a, Result<()>> {
    Box::pin(async move {
        let alice = &fixture.alice.browser;
        let before = read(server, "/v1/namespaces", alice).await?;
        org_refusals(server, fixture, Method::DELETE).await?;
        assert_eq!(read(server, "/v1/namespaces", alice).await?, before);
        Ok(())
    })
}

async fn org_refusals(server: &RunningServer, fixture: &TwoTenants, method: Method) -> Result<()> {
    let alice = &fixture.alice.browser;
    let forbidden = StatusCode::FORBIDDEN;
    let personal = &fixture.personal_a;
    let agent = caller_token(server, &fixture.alice, personal, AuthKind::AgentSignIn).await?;
    let deletes = method == Method::DELETE;
    let suffix = if deletes { "" } else { "/deletion-preview" };
    let request = |slug: &str, token: &TokenHandle| {
        let path = format!("/v1/ref/namespaces/{slug}{suffix}");
        let request = server.request(method.clone(), &path, Some(token));
        if deletes {
            request.json(&json!({"confirm_slug": slug}))
        } else {
            request
        }
    };
    let send = async |slug: &str, token: &TokenHandle| {
        let request = request(slug, token);
        if deletes {
            let key = Uuid::now_v7().to_string();
            return request.header("Idempotency-Key", key).send().await;
        }
        request.send().await
    };
    if deletes {
        let missing = request(&personal.slug, alice).send().await?;
        let invalid = StatusCode::UNPROCESSABLE_ENTITY;
        problem(missing, invalid, "validation.failed").await?;
    }
    let slug = &personal.slug;
    let refusal = send(slug, alice).await?;
    problem(refusal, StatusCode::CONFLICT, "tenant.personal_namespace").await?;
    problem(send(slug, &agent).await?, forbidden, "caller.person_only").await?;
    if let Some(org) = &fixture.org_a {
        let slug = &org.slug;
        let refusal = send(slug, &fixture.bob.browser).await?;
        problem(refusal, forbidden, "ref.admin_only").await?;
        let carol = &fixture.carol.browser;
        let (token, status, code) = if deletes {
            (alice, forbidden, "session.fresh_sign_in_required")
        } else {
            (carol, StatusCode::NOT_FOUND, "not_found.generic")
        };
        problem(send(slug, token).await?, status, code).await?;
    }
    Ok(())
}

fn namespace_facts_case<'a>(
    server: &'a RunningServer,
    fixture: &'a TwoTenants,
) -> LocalBoxFuture<'a, Result<()>> {
    Box::pin(async move {
        let path = format!("/v1/ref/namespaces/{}/facts", fixture.personal_a.slug);
        let facts = read(server, &path, &fixture.alice.browser).await?;
        assert_eq!(facts["kind"], "personal");
        let agent = caller_token(
            server,
            &fixture.alice,
            &fixture.personal_a,
            AuthKind::AgentSignIn,
        )
        .await?;
        for (token, status, code) in [
            (
                &fixture.bob.browser,
                StatusCode::NOT_FOUND,
                "not_found.generic",
            ),
            (&agent, StatusCode::FORBIDDEN, "caller.person_only"),
        ] {
            let request = server.request(Method::GET, &path, Some(token));
            problem(request.send().await?, status, code).await?;
        }
        Ok(())
    })
}

fn vendor_key_case<'a>(
    server: &'a RunningServer,
    fixture: &'a TwoTenants,
) -> LocalBoxFuture<'a, Result<()>> {
    Box::pin(async move {
        let write = server
            .request(
                Method::POST,
                "/v1/ref/vendor-keys",
                Some(&fixture.alice.browser),
            )
            .json(&json!({"label":"Reports"}));
        problem(
            write.try_clone().expect("JSON request").send().await?,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await?;
        problem(
            write
                .header("Idempotency-Key", Uuid::now_v7().to_string())
                .send()
                .await?,
            StatusCode::FORBIDDEN,
            "session.fresh_sign_in_required",
        )
        .await?;
        Ok(())
    })
}

fn create_org_case<'a>(
    server: &'a RunningServer,
    fixture: &'a TwoTenants,
) -> LocalBoxFuture<'a, Result<()>> {
    Box::pin(async move {
        let before = read(server, "/v1/namespaces", &fixture.alice.browser).await?;
        let path = format!("{}/v1/ref/orgs", server.public_api);
        for kind in [AuthKind::BrowserSession, AuthKind::AgentSignIn] {
            let token = caller_token(server, &fixture.alice, &fixture.personal_a, kind).await?;
            let response = server
                .client
                .post(&path)
                .bearer_auth(&token.bearer)
                .json(&json!({"name":"Refused","slug":"refused-org"}))
                .send()
                .await?;
            let (status, code) = if kind == AuthKind::BrowserSession {
                (StatusCode::UNAUTHORIZED, "auth.unauthorized")
            } else {
                (StatusCode::FORBIDDEN, "caller.person_only")
            };
            problem(response, status, code).await?;
        }
        ensure!(
            read(server, "/v1/namespaces", &fixture.alice.browser).await? == before,
            "host refusal changed namespaces"
        );
        Ok(())
    })
}

fn add_person_case<'a>(
    server: &'a RunningServer,
    fixture: &'a TwoTenants,
) -> LocalBoxFuture<'a, Result<()>> {
    Box::pin(async move {
        foreign_person(
            server,
            &fixture.alice,
            &fixture.personal_a,
            &fixture.bob,
            &fixture.personal_b,
        )
        .await?;
        let cli = server
            .host
            .mint_token(&fixture.alice, &fixture.personal_a, AuthKind::CliDevice)
            .await?;
        let response = server
            .client
            .post(format!(
                "{}/v1/ref/orgs/{}/people",
                server.public_api, fixture.personal_a.slug
            ))
            .bearer_auth(&cli.bearer)
            .json(&json!({"username":"refused","name":"Refused"}))
            .send()
            .await?;
        problem(response, StatusCode::CONFLICT, "tenant.personal_namespace").await?;
        if let Some(org) = &fixture.org_a {
            foreign_person(
                server,
                &fixture.alice,
                org,
                &fixture.carol,
                &fixture.personal_c,
            )
            .await?;
            own_people_refusals(server, fixture, org).await?;
        }
        Ok(())
    })
}

async fn own_people_refusals(
    server: &RunningServer,
    fixture: &TwoTenants,
    org: &OrgHandle,
) -> Result<()> {
    let mut callers = Vec::new();
    for (person, kind, status, code) in [
        (
            &fixture.alice,
            AuthKind::BrowserSession,
            StatusCode::UNAUTHORIZED,
            "auth.unauthorized",
        ),
        (
            &fixture.alice,
            AuthKind::AgentSignIn,
            StatusCode::FORBIDDEN,
            "caller.person_only",
        ),
        (
            &fixture.bob,
            AuthKind::CliDevice,
            StatusCode::FORBIDDEN,
            "access.role_not_allowed",
        ),
    ] {
        let token = caller_token(server, person, org, kind).await?;
        callers.push((token, status, code));
    }
    let before = people(server, &fixture.alice, org).await?;
    for (token, status, code) in callers {
        let response = server
            .client
            .post(format!(
                "{}/v1/ref/orgs/{}/people",
                server.public_api, org.slug
            ))
            .bearer_auth(&token.bearer)
            .json(&json!({"username":"refused","name":"Refused"}))
            .send()
            .await?;
        problem(response, status, code).await?;
    }
    ensure!(
        people(server, &fixture.alice, org).await? == before,
        "host refusal changed people"
    );
    Ok(())
}

pub async fn foreign_person(
    server: &RunningServer,
    owner: &PersonHandle,
    target: &OrgHandle,
    outsider: &PersonHandle,
    outsider_org: &OrgHandle,
) -> Result<()> {
    let before = people(server, owner, target).await?;
    for kind in [AuthKind::CliDevice, AuthKind::AgentSignIn] {
        let token = caller_token(server, outsider, outsider_org, kind).await?;
        let own = read(
            server,
            &format!("/v1/namespaces/{}", outsider_org.slug),
            &token,
        )
        .await?;
        ensure!(
            own["id"] == outsider_org.id,
            "host credential must work in its own org"
        );
        let response = server
            .client
            .post(format!(
                "{}/v1/ref/orgs/{}/people",
                server.public_api, target.slug
            ))
            .bearer_auth(&token.bearer)
            .json(
                &json!({"username":format!("foreign-{}",Uuid::now_v7().simple()),"name":"Foreign"}),
            )
            .send()
            .await?;
        problem(response, StatusCode::NOT_FOUND, "not_found.generic").await?;
    }
    ensure!(
        people(server, owner, target).await? == before,
        "foreign host calls changed target people"
    );
    Ok(())
}

async fn people(
    server: &RunningServer,
    owner: &PersonHandle,
    namespace: &OrgHandle,
) -> Result<Value> {
    read(
        server,
        &format!("/v1/namespaces/{}/people", namespace.slug),
        &owner.browser,
    )
    .await
}
