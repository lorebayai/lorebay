use lorebay_core::{
    AskApproval, AskQuestion, AskedRequest, Caller, NewSpace, PageOptions, PersonRequestContent,
    PersonRequestFilters, PersonRequestSource, PersonRequestStatus, RequestDecline, ReviewerRef,
    SpaceRole, SpaceVisibility, TaskEnding, TaskFinishInput, TaskResultDraft, TaskResultInput,
    ask_approval, ask_question, create_space_as_owner, decline_request, finish_task,
    list_person_requests, submit_person_request,
};
use lorebay_http::PageSizes;
use serde_json::json;

use super::knowledge_proposals::assert_requests_found;
use super::questions::question;
use super::writes::{member, new_entry, person};
use crate::helpers::{Fixture, SPACE, new_task, target, with_postgres, with_sqlite};
use crate::isolation::other_tenant;

#[tokio::test]
async fn list_person_requests_finds_question_approval_and_result_words() {
    with_postgres(async |f| assert_request_words(f).await.unwrap()).await;
    with_sqlite(async |f, _| assert_request_words(f).await.unwrap()).await;
}

async fn assert_request_words(f: &Fixture) -> anyhow::Result<()> {
    f.space().await;
    ask_keyword_requests(f).await?;
    for (keyword, expected) in [
        ("JOSE", "R-1"),
        ("KRAKOW", "R-1"),
        ("ZURICH", "R-1"),
        ("ANGSTROM", "R-1"),
        ("DVORAK", "R-1"),
        ("OLAND", "R-2"),
        ("MALAGA", "R-2"),
        ("BOGOTA", "R-2"),
        ("CAFE", "R-2"),
        ("ZUBR", "R-3"),
    ] {
        assert_requests_found(f, keyword, &[expected]).await?;
    }
    Ok(())
}

async fn keyword_approval(f: &Fixture) -> anyhow::Result<AskedRequest> {
    let input: AskApproval = serde_json::from_value(json!({
        "action":"Öland", "values":[{"name":"Málaga", "value":"Bogotá"}],
        "meanwhile":"Café",
    }))?;
    Ok(f.state
        .run_write(async |w| ask_approval(w, &f.agent, SPACE, input).await)
        .await?)
}

async fn ask_keyword_requests(f: &Fixture) -> anyhow::Result<()> {
    question(
        f,
        &f.agent,
        &f.person,
        json!({
            "question":"José", "options":[{"label":"Kraków"},{"label":"Elsewhere"}],
            "why":"Zürich", "meanwhile":"Ångström",
            "if_no_answer":{"text":"Dvořák", "by":"2030-01-01T00:00:00.000Z"},
        }),
    )
    .await?;
    keyword_approval(f).await?;
    let task = new_task(&f.state, &f.agent, "Review the report").await;
    let result = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Żubr".into()))
            .build(),
    )?;
    let input = TaskFinishInput::builder()
        .result(Some(result))
        .review(Some(true))
        .reviewer(Some(ReviewerRef::Id(f.person.person_id.clone())))
        .ending(TaskEnding::Done)
        .build();
    f.state
        .run_write(async |w| finish_task(w, &f.agent, target(&task), input).await)
        .await?;
    Ok(())
}

#[tokio::test]
async fn list_person_requests_finds_declined_approval_with_and_without_status() {
    with_postgres(async |f| assert_declined_approval(f).await.unwrap()).await;
    with_sqlite(async |f, _| assert_declined_approval(f).await.unwrap()).await;
}

async fn assert_declined_approval(f: &Fixture) -> anyhow::Result<()> {
    f.space().await;
    let asked = keyword_approval(f).await?;
    f.state
        .run_write(async |w| {
            decline_request(
                w,
                &f.person,
                SPACE,
                &asked.request.details.id,
                RequestDecline::default(),
            )
            .await
        })
        .await?;
    for status in [None, Some(PersonRequestStatus::Resolved)] {
        let page = list_person_requests(
            &f.state,
            &f.person,
            SPACE,
            PageOptions::new(None, None, PageSizes::default())?,
            PersonRequestFilters::new(status, Some("OLAND".into()))?,
        )
        .await?;
        let keys: Vec<_> = page
            .items
            .iter()
            .filter_map(|row| row.key.as_deref())
            .collect();
        assert_eq!(keys, ["R-1"]);
    }
    Ok(())
}

#[tokio::test]
async fn list_person_requests_ignores_words_in_other_spaces_and_tenants() {
    with_postgres(async |f| assert_word_isolation(f).await.unwrap()).await;
    with_sqlite(async |f, _| assert_word_isolation(f).await.unwrap()).await;
}

async fn assert_word_isolation(f: &Fixture) -> anyhow::Result<()> {
    f.space().await;
    question_in_space(f, &f.person, SPACE, "Choose a route").await?;
    let reader = person(f, "bob").await?;
    member(f, "bob", SpaceRole::Contributor).await?;
    let private = NewSpace::new("Other".into(), None)?.with_visibility(SpaceVisibility::Private);
    let other = create_space_as_owner(&f.state, &f.person, private).await?;
    question_in_space(f, &f.person, &other.slug, "Hiddenword").await?;
    f.state
        .run_write(async |w| {
            submit_person_request(
                w,
                &f.person,
                PersonRequestSource::Space(&other.slug),
                PersonRequestContent::Create {
                    entry: new_entry("Hiddenword")?,
                    rationale: None,
                },
            )
            .await
        })
        .await?;
    let stranger = other_tenant(f).await;
    question_in_space(f, &stranger, SPACE, "Hiddenword").await?;
    let page = list_person_requests(
        &f.state,
        &reader,
        SPACE,
        PageOptions::new(None, None, PageSizes::default())?,
        PersonRequestFilters::new(None, Some("hiddenword".into()))?,
    )
    .await?;
    assert!(page.items.is_empty());
    Ok(())
}

async fn question_in_space(
    f: &Fixture,
    caller: &Caller,
    space: &str,
    question: &str,
) -> anyhow::Result<()> {
    let input: AskQuestion = serde_json::from_value(json!({
        "to":caller.person_id, "question":question,
        "options":[{"label":"East"},{"label":"West"}],
    }))?;
    f.state
        .run_write(async |w| ask_question(w, caller, space, input).await)
        .await?;
    Ok(())
}
