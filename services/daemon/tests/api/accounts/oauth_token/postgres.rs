use reqwest::{Method, Response, StatusCode};
use sea_orm::sea_query::{Alias, LockType, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, TransactionTrait};
use serde_json::{Value, json};

use crate::helpers::{Server, namespace_path, oauth, wait_for_postgres_locks};

use super::{assert_oauth_error, assert_tokens, claims, exchange_form};

#[tokio::test]
async fn exchange_code_refuses_reuse_when_postgres_requests_contend() {
    let server = Server::start().await;
    let database = server.open_database().await;
    if database.get_database_backend() != DbBackend::Postgres {
        database.close().await.unwrap();
        server.stop().await;
        return;
    }
    let agent_client = server.register_client("Contention").await;
    let code = server.approve_code(&agent_client).await;
    let transaction = database.begin().await.unwrap();
    transaction
        .query_one(
            Query::select()
                .column(Alias::new("id"))
                .from(Alias::new("oauth_code"))
                .lock(LockType::Update),
        )
        .await
        .unwrap();
    let requests = (0..2)
        .map(|_| {
            let client = server.client.clone();
            let origin = format!("http://{}", server.address);
            let agent_client = agent_client.clone();
            let code = code.clone();
            tokio::spawn(async move {
                client
                    .post(format!("{origin}{}", oauth("/token")))
                    .form(&exchange_form(&agent_client, &code))
                    .send()
                    .await
                    .unwrap()
            })
        })
        .collect::<Vec<_>>();
    let observer = server.open_database().await;
    wait_for_postgres_locks(&observer, 2).await;
    transaction.commit().await.unwrap();
    let mut responses = Vec::new();
    for request in requests {
        responses.push(request.await.unwrap());
    }
    responses.sort_by_key(|response| response.status().as_u16());
    assert_eq!(responses[0].status(), StatusCode::OK);
    let refused = responses.pop().unwrap();
    assert_oauth_error(refused, "invalid_grant").await;
    let tokens = assert_tokens(responses.pop().unwrap()).await;
    assert_eq!(
        server
            .log_out(tokens["access_token"].as_str())
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    observer.close().await.unwrap();
    database.close().await.unwrap();
    server.stop().await;
}

#[tokio::test]
async fn exchange_codes_enforce_live_cap_atomically_when_postgres_requests_contend() {
    let server = Server::configured(|config| {
        config["agents"]["sign_ins_per_person"] = json!(2);
        config["agents"]["advanced"]["sign_in_starts_per_hour"] = json!(50);
    })
    .await;
    let database = server.open_database().await;
    if database.get_database_backend() != DbBackend::Postgres {
        database.close().await.unwrap();
        server.stop().await;
        return;
    }
    let c_seed = server.register_client("PgCapSeed").await;
    let code_seed = server.approve_code(&c_seed).await;
    let seed_tok = assert_tokens(server.exchange_code(&c_seed, &code_seed).await).await;
    let sid_seed = claims(&seed_tok)["sid"].as_str().unwrap().to_owned();
    let ca = server.register_client("PgCapA").await;
    let cb = server.register_client("PgCapB").await;
    let code_a = server.approve_code(&ca).await;
    let code_b = server.approve_code(&cb).await;
    let responses =
        run_contending_exchanges(&server, &database, [(&ca, &code_a), (&cb, &code_b)]).await;
    verify_pg_cap_race_responses(&server, &sid_seed, (&ca, &code_a, &cb, &code_b), responses).await;
    database.close().await.unwrap();
    server.stop().await;
}

async fn run_contending_exchanges(
    server: &Server,
    database: &DatabaseConnection,
    pairs: [(&str, &str); 2],
) -> Vec<Response> {
    let transaction = database.begin().await.unwrap();
    transaction
        .query_one(
            Query::select()
                .column(Alias::new("person_id"))
                .from(Alias::new("account_person"))
                .lock(LockType::Update),
        )
        .await
        .unwrap();
    let requests: Vec<_> = pairs
        .into_iter()
        .map(|(cid, code)| {
            let client = server.client.clone();
            let url = format!("http://{}{}", server.address, oauth("/token"));
            let form: Vec<(String, String)> = exchange_form(cid, code)
                .into_iter()
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .collect();
            tokio::spawn(async move { client.post(url).form(&form).send().await.unwrap() })
        })
        .collect();
    let observer = server.open_database().await;
    wait_for_postgres_locks(&observer, 2).await;
    transaction.commit().await.unwrap();
    observer.close().await.unwrap();
    let mut responses = Vec::new();
    for handle in requests {
        responses.push(handle.await.unwrap());
    }
    responses
}

async fn verify_pg_cap_race_responses(
    server: &Server,
    sid_seed: &str,
    (ca, code_a, cb, code_b): (&str, &str, &str, &str),
    mut responses: Vec<Response>,
) {
    let r_b = responses.pop().unwrap();
    let r_a = responses.pop().unwrap();
    let (win, lose, loser_pair) = if r_a.status() == StatusCode::OK {
        (r_a, r_b, (cb, code_b))
    } else {
        (r_b, r_a, (ca, code_a))
    };
    let win_tok = assert_tokens(win).await;
    assert_eq!(lose.status(), StatusCode::BAD_REQUEST);
    let lose_body = lose.json::<Value>().await.unwrap();
    assert_eq!(lose_body["error"], "invalid_grant");
    assert_eq!(
        lose_body["error_description"],
        "You can have up to 2 connected tools in Team · set by this server. Disconnect a connected tool or agent to connect another."
    );
    let cli = server.tokens().await;
    let dc = server
        .json(
            Method::POST,
            &namespace_path(&format!("/sign-ins/{sid_seed}/disconnect")),
            json!({"confirm": true}),
            cli["access_token"].as_str(),
        )
        .await;
    assert_eq!(dc.status(), StatusCode::OK);
    let retry = server.exchange_code(loser_pair.0, loser_pair.1).await;
    assert_eq!(retry.status(), StatusCode::BAD_REQUEST);
    let retry_body = retry.json::<Value>().await.unwrap();
    assert_eq!(retry_body["error"], "invalid_grant");
    assert_ne!(
        retry_body["error_description"],
        lose_body["error_description"]
    );
    assert_eq!(
        retry_body["error_description"],
        "The authorization grant is invalid, expired or belongs to another client."
    );
    let win_check = server
        .json(
            Method::GET,
            &namespace_path("/session-start"),
            Value::Null,
            win_tok["access_token"].as_str(),
        )
        .await;
    assert_eq!(win_check.status(), StatusCode::OK);
}
