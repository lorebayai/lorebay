use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{assert_problem, list, login};
use crate::space_members::helpers::{add, assert_target_role, change, members_path, setup};

use super::helpers::{Gate, postgres, responses, send, wait};

#[tokio::test]
async fn add_space_member_returns_conflict_when_admins_add_same_person() {
    if !postgres() {
        return;
    }
    let (server, owner) = setup().await;
    add(&server, &owner, "carol", "contributor").await;
    change(&server, &owner, "carol", "admin").await;
    let admin = login(&server, "carol").await;
    let gate = Gate::inserts(&server, "member").await;
    let requests = [&owner, &admin]
        .into_iter()
        .map(|person| {
            send(
                &server,
                person,
                Method::POST,
                &format!("{}/bob", members_path()),
                json!({"role":"contributor"}),
            )
        })
        .collect();
    wait(&server, 2).await;
    gate.release().await;
    let mut responses = responses(requests).await;
    responses.sort_by_key(|response| response.status().as_u16());
    assert_eq!(responses[0].status(), StatusCode::CREATED);
    assert_problem(
        responses.pop().unwrap(),
        StatusCode::CONFLICT,
        "space_member.already_exists",
    )
    .await;
    assert_target_role(&server, &owner, "bob", "contributor").await;
    server.stop().await;
}

#[tokio::test]
async fn change_space_member_returns_not_found_when_removal_commits_first() {
    if !postgres() {
        return;
    }
    let (server, owner) = setup().await;
    add(&server, &owner, "bob", "contributor").await;
    let gate = Gate::members(&server, &["bob"]).await;
    let removal = send(
        &server,
        &owner,
        Method::DELETE,
        &format!("{}/bob", members_path()),
        Value::Null,
    );
    wait(&server, 1).await;
    let change = send(
        &server,
        &owner,
        Method::PATCH,
        &format!("{}/bob", members_path()),
        json!({"role":"viewer"}),
    );
    wait(&server, 2).await;
    gate.release().await;
    let mut responses = responses(vec![removal, change]).await;
    assert_eq!(responses.remove(0).status(), StatusCode::OK);
    assert_problem(
        responses.pop().unwrap(),
        StatusCode::NOT_FOUND,
        "space_member.not_found",
    )
    .await;
    assert!(
        !list(&server, &owner, &members_path())
            .await
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["username"] == "bob")
    );
    server.stop().await;
}

#[tokio::test]
async fn remove_space_member_returns_not_found_when_removal_is_repeated_concurrently() {
    if !postgres() {
        return;
    }
    let (server, owner) = setup().await;
    add(&server, &owner, "bob", "contributor").await;
    let gate = Gate::members(&server, &["bob"]).await;
    let requests = (0..2)
        .map(|_| {
            send(
                &server,
                &owner,
                Method::DELETE,
                &format!("{}/bob", members_path()),
                Value::Null,
            )
        })
        .collect();
    wait(&server, 2).await;
    gate.release().await;
    let mut responses = responses(requests).await;
    responses.sort_by_key(|response| response.status().as_u16());
    assert_eq!(responses[0].status(), StatusCode::OK);
    assert_problem(
        responses.pop().unwrap(),
        StatusCode::NOT_FOUND,
        "space_member.not_found",
    )
    .await;
    assert!(
        !list(&server, &owner, &members_path())
            .await
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["username"] == "bob")
    );
    server.stop().await;
}

#[tokio::test]
async fn change_space_member_refuses_admin_write_when_owner_promotes_target() {
    if !postgres() {
        return;
    }
    let (server, owner) = setup().await;
    add(&server, &owner, "bob", "contributor").await;
    add(&server, &owner, "carol", "contributor").await;
    change(&server, &owner, "carol", "admin").await;
    let admin = login(&server, "carol").await;
    let gate = Gate::members(&server, &["bob"]).await;
    let promotion = send(
        &server,
        &owner,
        Method::PATCH,
        &format!("{}/bob", members_path()),
        json!({"role":"admin"}),
    );
    wait(&server, 1).await;
    let demotion = send(
        &server,
        &admin,
        Method::PATCH,
        &format!("{}/bob", members_path()),
        json!({"role":"viewer"}),
    );
    wait(&server, 2).await;
    gate.release().await;
    let mut responses = responses(vec![promotion, demotion]).await;
    assert_eq!(responses.remove(0).status(), StatusCode::OK);
    assert_problem(
        responses.pop().unwrap(),
        StatusCode::FORBIDDEN,
        "space.permission_required",
    )
    .await;
    assert_target_role(&server, &owner, "bob", "admin").await;
    server.stop().await;
}

#[tokio::test]
async fn change_space_member_refuses_write_when_owner_demotes_caller() {
    if !postgres() {
        return;
    }
    let (server, owner) = setup().await;
    add(&server, &owner, "bob", "contributor").await;
    add(&server, &owner, "carol", "contributor").await;
    change(&server, &owner, "carol", "admin").await;
    let admin = login(&server, "carol").await;
    let gate = Gate::members(&server, &["bob", "carol"]).await;
    let demotion = send(
        &server,
        &owner,
        Method::PATCH,
        &format!("{}/carol", members_path()),
        json!({"role":"contributor"}),
    );
    wait(&server, 1).await;
    let change = send(
        &server,
        &admin,
        Method::PATCH,
        &format!("{}/bob", members_path()),
        json!({"role":"viewer"}),
    );
    wait(&server, 2).await;
    gate.release().await;
    let mut responses = responses(vec![demotion, change]).await;
    assert_eq!(responses.remove(0).status(), StatusCode::OK);
    assert_problem(
        responses.pop().unwrap(),
        StatusCode::FORBIDDEN,
        "space.permission_required",
    )
    .await;
    assert_target_role(&server, &owner, "bob", "contributor").await;
    assert_target_role(&server, &owner, "carol", "contributor").await;
    server.stop().await;
}
