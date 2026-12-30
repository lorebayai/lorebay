use chrono::{TimeDelta, Utc};

use super::*;
use crate::auth_boundary::{
    SESSION_DEVICE, credential_body, credential_request, credential_request_with_device,
};
use crate::helpers::sign_in_with;

#[tokio::test]
async fn running_export_advises_polling_until_it_fails() {
    let mut fixture = Fixture::new().await;
    let (router, auth, token) = export_router(&mut fixture).await;
    let base = "/api/v1/namespaces/team/exports";
    let created = fresh_export(&router, &auth, &token, base).await;
    let export = &created;
    assert_eq!(export["state"], "running", "{created}");
    assert_eq!(export["interval"], 2);
    let id = Uuid::parse_str(export["id"].as_str().unwrap()).unwrap();
    let path = format!("{base}/{id}");
    for read in [&path, &format!("{base}?space=export")] {
        let answer = expect_json(
            &router,
            (Method::GET, read),
            None,
            (Some(token.as_str()), None),
            StatusCode::OK,
        )
        .await;
        assert_eq!(answer["state"], "running");
        assert_eq!(answer["interval"], 2);
    }
    let tx = auth.database.begin_write().await.unwrap();
    tx.execute(
        &Query::update()
            .table(Alias::new("export"))
            .value(Alias::new("retain_until"), Utc::now() - TimeDelta::days(1))
            .and_where(Expr::col(Alias::new("id")).eq(id))
            .to_owned(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let failed = expect_json(
        &router,
        (Method::GET, &path),
        None,
        (Some(token.as_str()), None),
        StatusCode::OK,
    )
    .await;
    assert_eq!(failed["state"], "failed");
    assert!(failed.get("interval").is_none());
    drop(router);
    auth.database.connection().clone().close().await.unwrap();
    fixture.close().await;
}

async fn export_router(fixture: &mut Fixture) -> (Router, AuthState, String) {
    let (send, receive) = oneshot::channel();
    let router = signed_in_builder(fixture)
        .initialize(move |state| {
            let _ = send.send(AuthState::from_ref(state));
            Ok(())
        })
        .build()
        .await
        .unwrap();
    let auth = receive.await.unwrap();
    let token = sign_in_with(&auth, "alice").await.unwrap();
    expect_json(
        &router,
        (Method::POST, "/api/v1/namespaces/team/spaces"),
        Some(json!({"name":"Export"})),
        (Some(token.as_str()), None),
        StatusCode::CREATED,
    )
    .await;
    (router, auth, token)
}

async fn fresh_export(router: &Router, auth: &AuthState, token: &str, base: &str) -> Value {
    let key = Uuid::now_v7().to_string();
    let body = json!({"space":"export"});
    let auth_key = (Some(token), Some(key.as_str()));
    let problem = expect_json(
        router,
        (Method::POST, base),
        Some(body.clone()),
        auth_key,
        StatusCode::FORBIDDEN,
    )
    .await;
    assert_eq!(problem["code"], "session.fresh_sign_in_required");
    let step = expect_json(
        router,
        (Method::POST, "/api/v1/me/cli-steps"),
        Some(json!({"challenge":problem["challenge"]})),
        (Some(token), None),
        StatusCode::OK,
    )
    .await;
    confirm_export_step(auth, &problem["challenge"], &step).await;
    expect_json(
        router,
        (
            Method::GET,
            &format!("/api/v1/me/cli-steps/{}", step["id"].as_str().unwrap()),
        ),
        None,
        (Some(token), None),
        StatusCode::OK,
    )
    .await;
    expect_json(
        router,
        (Method::POST, base),
        Some(body),
        auth_key,
        StatusCode::CREATED,
    )
    .await
}

async fn confirm_export_step(auth: &AuthState, challenge: &Value, step: &Value) {
    let response = credential_request_with_device(auth, (Method::POST, "/me/sessions",
        json!({"method":"password","login":"alice","password":"test-password","fresh_challenge":challenge}), None), Some(SESSION_DEVICE)).await.unwrap();
    let session = credential_body(response, StatusCode::CREATED)
        .await
        .unwrap();
    let path = format!(
        "/me/device-requests/{}",
        step["user_code"].as_str().unwrap()
    );
    let response = credential_request(
        auth,
        (
            Method::POST,
            &path,
            json!({"decision":"confirm"}),
            session["access_token"].as_str(),
        ),
    )
    .await
    .unwrap();
    credential_body(response, StatusCode::OK).await.unwrap();
}
