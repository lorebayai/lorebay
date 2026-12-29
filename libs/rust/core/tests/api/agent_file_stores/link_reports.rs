use lorebay_core::{
    AgentFileError, AgentFileLinkOutcome, Caller, CreatedTask, FileAt, FileDetailBody, LinkAddress,
    LinkText, NewAgentFileLink, PersonDetails, SpaceAccessError, SpaceHoldScope, SpaceRole,
    TaskAccessError, archive_space, change_person, delete_task, link_agent_file, list_arrivals,
    read_space_file, report_file_link, withdraw_file_report,
};

use super::{
    SPACE, TENANT_ID, change_space_member_role, hold_for_review, member, uploaded, with_blob_stores,
};
use crate::helpers::{Fixture, target};

const DOC_URL: &str = "https://example.com/restricted-doc";
const OTHER_URL: &str = "https://example.com/other-doc";

async fn record_link(
    fixture: &Fixture,
    task: &CreatedTask,
    address: &str,
    title: &str,
) -> AgentFileLinkOutcome {
    let input = NewAgentFileLink::builder()
        .address(LinkAddress::try_from(address.to_owned()).unwrap())
        .title(Some(LinkText::try_from(title.to_owned()).unwrap()))
        .build();
    fixture
        .state
        .run_write(async |write| link_agent_file(write, &fixture.agent, target(task), input).await)
        .await
        .unwrap()
}

fn file_at<'a>(file: &'a AgentFileLinkOutcome) -> FileAt<'a> {
    FileAt {
        space: SPACE,
        file: &file.file.key,
    }
}

async fn setup_link(fixture: &Fixture) -> (CreatedTask, AgentFileLinkOutcome) {
    fixture.space().await;
    let task = fixture.task("Check restricted link").await;
    let link = record_link(fixture, &task, DOC_URL, "Restricted doc").await;
    (task, link)
}

async fn space_member(fixture: &Fixture, name: &str, role: SpaceRole) -> Caller {
    let (caller, _) = member(fixture, name, &[SPACE]).await;
    change_space_member_role(&fixture.state, &fixture.person, SPACE, name, role)
        .await
        .unwrap();
    caller
}

#[tokio::test]
async fn report_file_link_records_for_viewer_and_repeat_is_noop() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        let (_, link) = setup_link(fixture).await;
        let viewer = space_member(fixture, "sam", SpaceRole::Viewer).await;
        let first = fixture
            .state
            .run_write(async |write| report_file_link(write, &viewer, file_at(&link)).await)
            .await
            .unwrap();
        let reports = &first.file.file.link.as_ref().unwrap().reports;
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].name, "sam");
        let second = fixture
            .state
            .run_write(async |write| report_file_link(write, &viewer, file_at(&link)).await)
            .await
            .unwrap();
        assert_eq!(
            second.file.file.link.as_ref().unwrap().reports[0].reported_at,
            reports[0].reported_at
        );
    })
    .await;
}

#[tokio::test]
async fn report_file_link_tracks_multiple_reporters_and_withdraw_leaves_others() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        let (_, link) = setup_link(fixture).await;
        let sam = space_member(fixture, "sam", SpaceRole::Viewer).await;
        let ana = space_member(fixture, "ana", SpaceRole::Contributor).await;
        fixture
            .state
            .run_write(async |write| report_file_link(write, &sam, file_at(&link)).await)
            .await
            .unwrap();
        let both = fixture
            .state
            .run_write(async |write| report_file_link(write, &ana, file_at(&link)).await)
            .await
            .unwrap();
        let names: Vec<_> = both
            .file
            .file
            .link
            .as_ref()
            .unwrap()
            .reports
            .iter()
            .map(|r| r.name.as_str())
            .collect();
        assert_eq!(names, ["sam", "ana"]);
        let after = fixture
            .state
            .run_write(async |write| withdraw_file_report(write, &sam, file_at(&link)).await)
            .await
            .unwrap();
        let remaining = &after.file.file.link.as_ref().unwrap().reports;
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].name, "ana");
    })
    .await;
}

#[tokio::test]
async fn link_file_update_clears_reports_only_for_that_address() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        let (task, first) = setup_link(fixture).await;
        let second = record_link(fixture, &task, OTHER_URL, "Other doc").await;
        let sam = space_member(fixture, "sam", SpaceRole::Viewer).await;
        for link in [&first, &second] {
            fixture
                .state
                .run_write(async |write| report_file_link(write, &sam, file_at(link)).await)
                .await
                .unwrap();
        }
        record_link(fixture, &task, DOC_URL, "Updated doc").await;
        let detail_a = read_space_file(&fixture.state, &store.streams, &sam, file_at(&first), None)
            .await
            .unwrap();
        let detail_b =
            read_space_file(&fixture.state, &store.streams, &sam, file_at(&second), None)
                .await
                .unwrap();
        let FileDetailBody::Live(live_a) = detail_a.detail else {
            panic!("expected live link");
        };
        let FileDetailBody::Live(live_b) = detail_b.detail else {
            panic!("expected live link");
        };
        assert!(live_a.file.file.link.unwrap().reports.is_empty());
        assert_eq!(live_b.file.file.link.unwrap().reports.len(), 1);
    })
    .await;
}

#[tokio::test]
async fn report_file_link_tells_recording_agent_once_even_in_new_session() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        let (_, link) = setup_link(fixture).await;
        let sam = space_member(fixture, "sam", SpaceRole::Viewer).await;
        fixture
            .state
            .run_write(async |write| report_file_link(write, &sam, file_at(&link)).await)
            .await
            .unwrap();
        let mut new_session = fixture.agent.clone();
        new_session.agent_session_key = Some("brand-new-session".to_owned());
        let first = list_arrivals(&fixture.state, &new_session, None)
            .await
            .unwrap();
        let reported: Vec<_> = first
            .items
            .iter()
            .filter(|item| item.kind == "link_reported")
            .collect();
        assert_eq!(reported.len(), 1);
        assert!(reported[0].words.as_deref().unwrap().contains("sam"));
        let second = list_arrivals(&fixture.state, &new_session, Some(&reported[0].id))
            .await
            .unwrap();
        assert!(second.items.iter().all(|item| item.kind != "link_reported"));
    })
    .await;
}

#[tokio::test]
async fn report_file_link_refuses_outsider_and_agent() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        let (_, link) = setup_link(fixture).await;
        let (outsider, _) = member(fixture, "visitor", &[]).await;
        let denied = fixture
            .state
            .run_write(async |write| report_file_link(write, &outsider, file_at(&link)).await)
            .await;
        assert!(matches!(denied, Err(AgentFileError::NotFound)));
        let agent_err = fixture
            .state
            .run_write(async |write| report_file_link(write, &fixture.agent, file_at(&link)).await)
            .await;
        assert!(matches!(agent_err, Err(AgentFileError::Caller(_))));
    })
    .await;
}

#[tokio::test]
async fn report_file_link_refuses_non_link_file() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Stored file task").await;
        let file = uploaded(store, &task, b"content").await;
        let at = FileAt {
            space: SPACE,
            file: &file.key,
        };
        let err = fixture
            .state
            .run_write(async |write| report_file_link(write, &fixture.person, at).await)
            .await;
        assert!(matches!(err, Err(AgentFileError::NotLinkFile)));
    })
    .await;
}

#[tokio::test]
async fn report_file_link_refuses_archived_space() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        let (_, link) = setup_link(fixture).await;
        archive_space(&fixture.state, &fixture.person, SPACE, true)
            .await
            .unwrap();
        let err = fixture
            .state
            .run_write(async |write| report_file_link(write, &fixture.person, file_at(&link)).await)
            .await;
        assert!(matches!(
            err,
            Err(AgentFileError::Access(TaskAccessError::Space(
                SpaceAccessError::Archived { .. }
            )))
        ));
    })
    .await;
}

#[tokio::test]
async fn withdraw_file_report_refuses_archived_space() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        let (_, link) = setup_link(fixture).await;
        fixture
            .state
            .run_write(async |write| report_file_link(write, &fixture.person, file_at(&link)).await)
            .await
            .unwrap();
        archive_space(&fixture.state, &fixture.person, SPACE, true)
            .await
            .unwrap();
        let err = fixture
            .state
            .run_write(async |write| {
                withdraw_file_report(write, &fixture.person, file_at(&link)).await
            })
            .await;
        assert!(matches!(
            err,
            Err(AgentFileError::Access(TaskAccessError::Space(
                SpaceAccessError::Archived { .. }
            )))
        ));
    })
    .await;
}

#[tokio::test]
async fn report_file_link_refuses_held_space() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        let (task, link) = setup_link(fixture).await;
        hold_for_review(
            &fixture.state,
            TENANT_ID,
            SpaceHoldScope::Space(task.space_id),
        )
        .await
        .unwrap();
        let err = fixture
            .state
            .run_write(async |write| report_file_link(write, &fixture.person, file_at(&link)).await)
            .await;
        assert!(matches!(
            err,
            Err(AgentFileError::Access(TaskAccessError::Space(
                SpaceAccessError::Held { .. }
            )))
        ));
    })
    .await;
}

#[tokio::test]
async fn withdraw_file_report_refuses_held_space() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        let (task, link) = setup_link(fixture).await;
        fixture
            .state
            .run_write(async |write| report_file_link(write, &fixture.person, file_at(&link)).await)
            .await
            .unwrap();
        hold_for_review(
            &fixture.state,
            TENANT_ID,
            SpaceHoldScope::Space(task.space_id),
        )
        .await
        .unwrap();
        let err = fixture
            .state
            .run_write(async |write| {
                withdraw_file_report(write, &fixture.person, file_at(&link)).await
            })
            .await;
        assert!(matches!(
            err,
            Err(AgentFileError::Access(TaskAccessError::Space(
                SpaceAccessError::Held { .. }
            )))
        ));
    })
    .await;
}

#[tokio::test]
async fn report_file_link_tracks_person_rename_and_delete_task_cleans_reports() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        let (task, link) = setup_link(fixture).await;
        let sam = space_member(fixture, "sam", SpaceRole::Viewer).await;
        fixture
            .state
            .run_write(async |write| report_file_link(write, &sam, file_at(&link)).await)
            .await
            .unwrap();
        let details = PersonDetails::new("sam".to_owned(), "Sam Renamed".to_owned()).unwrap();
        fixture
            .state
            .run_write(async |write| {
                change_person(write, &fixture.person.tenant_id, sam.person_id(), details).await
            })
            .await
            .unwrap();
        let read = read_space_file(
            &fixture.state,
            &store.streams,
            &fixture.person,
            file_at(&link),
            None,
        )
        .await
        .unwrap();
        let FileDetailBody::Live(live) = read.detail else {
            panic!("expected live link");
        };
        assert_eq!(live.file.file.link.unwrap().reports[0].name, "Sam Renamed");
        let deleted = fixture
            .state
            .run_write(async |write| delete_task(write, &fixture.person, target(&task)).await)
            .await;
        assert!(deleted.is_ok(), "{deleted:?}");
    })
    .await;
}
