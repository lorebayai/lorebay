use crate::helpers;
use lorebay_core::{
    AgentFileError, AgentFileLinkOutcome, AgentFileName, Caller, CreatedTask, FileAt,
    FileDetailBody, LinkAddress, LinkText, NewAgentFile, NewAgentFileLink, NewAgentFileStore,
    NewLinkCapture, PageOptions, PersonDetails, SpaceAccessError, SpaceFileFilters, SpaceHoldScope,
    SpaceRole, TaskAccessError, change_person, delete_task, link_agent_file, list_arrivals,
    list_space_files_ranked, parse_link_status_at, read_space_file, report_file_link,
    start_agent_file_store, withdraw_file_report,
};
use lorebay_http::PageSizes;

use super::support::{StoreFixture, put, report};
use super::{
    SPACE, TENANT_ID, change_space_member_role, finish_for_review, hold_for_review, member,
    set_file_completed_at, uploaded, uploaded_named, with_blob_stores,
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

async fn upload_test_capture(store: &StoreFixture, task: &CreatedTask, name: &str) -> String {
    let file = NewAgentFile::builder()
        .file_name(AgentFileName::try_from(name.to_owned()).unwrap())
        .summary(Some("Copy".to_owned().try_into().unwrap()))
        .capture(true)
        .build();
    let started = store
        .fixture
        .state
        .run_write(async |write| {
            start_agent_file_store(
                write,
                &store.streams,
                &store.fixture.agent,
                target(task),
                NewAgentFileStore { file, size: 4 },
            )
            .await
        })
        .await
        .unwrap();
    put(store, task, &started, 0, b"copy".to_vec())
        .await
        .unwrap();
    report(store, &store.fixture.state, task, &started, 4)
        .await
        .unwrap();
    started.file_id
}

async fn record_link_with_capture(
    fixture: &Fixture,
    task: &CreatedTask,
    address: &str,
    title: &str,
    copy_id: String,
) -> AgentFileLinkOutcome {
    let taken_at = parse_link_status_at("2026-11-18T10:30:00Z").unwrap();
    let input = NewAgentFileLink::builder()
        .address(LinkAddress::try_from(address.to_owned()).unwrap())
        .title(Some(LinkText::try_from(title.to_owned()).unwrap()))
        .capture(Some(
            NewLinkCapture::builder()
                .file_id(copy_id)
                .taken_at(taken_at)
                .build(),
        ))
        .build();
    fixture
        .state
        .run_write(async |write| link_agent_file(write, &fixture.agent, target(task), input).await)
        .await
        .unwrap()
}

async fn read_report_count(
    store: &StoreFixture,
    caller: &Caller,
    link: &AgentFileLinkOutcome,
) -> usize {
    let detail = read_space_file(
        &store.fixture.state,
        &store.streams,
        caller,
        file_at(link),
        None,
    )
    .await
    .unwrap();
    let live = match detail.detail {
        FileDetailBody::Live(live) => Some(live),
        _ => None,
    }
    .unwrap();
    live.file.file.link.unwrap().reports.len()
}

#[tokio::test]
async fn link_file_update_clears_reports_only_for_that_address() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Check restricted link").await;
        let copy_1 = upload_test_capture(store, &task, "c1.txt").await;
        let copy_2 = upload_test_capture(store, &task, "c2.txt").await;
        let first =
            record_link_with_capture(fixture, &task, DOC_URL, "Restricted doc", copy_1.clone())
                .await;
        let second = record_link(fixture, &task, OTHER_URL, "Other doc").await;
        let sam = space_member(fixture, "sam", SpaceRole::Viewer).await;
        let ana = space_member(fixture, "ana", SpaceRole::Contributor).await;
        for reporter in [&sam, &ana] {
            fixture
                .state
                .run_write(async |write| report_file_link(write, reporter, file_at(&first)).await)
                .await
                .unwrap();
        }
        fixture
            .state
            .run_write(async |write| report_file_link(write, &sam, file_at(&second)).await)
            .await
            .unwrap();

        let title_only = record_link(fixture, &task, DOC_URL, "Updated doc").await;
        let kept_link = title_only.file.link.unwrap();
        assert_eq!(kept_link.reports.len(), 2);
        assert_eq!(kept_link.capture.unwrap().file_id, copy_1);

        let replaced =
            record_link_with_capture(fixture, &task, DOC_URL, "Updated doc", copy_2.clone()).await;
        assert!(replaced.file.link.as_ref().unwrap().reports.is_empty());
        assert_eq!(
            replaced
                .file
                .link
                .as_ref()
                .unwrap()
                .capture
                .as_ref()
                .unwrap()
                .file_id,
            copy_2
        );
        assert_eq!(read_report_count(store, &sam, &first).await, 0);
        assert_eq!(read_report_count(store, &sam, &second).await, 1);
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
        helpers::archive_space_confirmed(&fixture.state, &fixture.person, SPACE)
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
        helpers::archive_space_confirmed(&fixture.state, &fixture.person, SPACE)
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

#[tokio::test]
async fn ranked_files_puts_reported_links_after_to_review_across_pages() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let review_task = fixture.task("Review task").await;
        let waiting = uploaded_named(store, &review_task, "waiting.txt", b"wait").await;
        finish_for_review(fixture, &review_task).await;
        let link_task = fixture.task("Link task").await;
        let reported = record_link(fixture, &link_task, DOC_URL, "Reported doc").await;
        fixture
            .state
            .run_write(async |write| {
                report_file_link(write, &fixture.person, file_at(&reported)).await
            })
            .await
            .unwrap();
        let other_task = fixture.task("Other task").await;
        let newer_1 = uploaded_named(store, &other_task, "newer-1.txt", b"one").await;
        let newer_2 = uploaded_named(store, &other_task, "newer-2.txt", b"two").await;
        set_file_completed_at(fixture, &waiting.file_id, "2026-01-01T00:00:00Z").await;
        set_file_completed_at(fixture, &reported.file.id, "2026-01-02T00:00:00Z").await;
        set_file_completed_at(fixture, &newer_1.file_id, "2026-01-03T00:00:00Z").await;
        set_file_completed_at(fixture, &newer_2.file_id, "2026-01-04T00:00:00Z").await;
        let page1 = list_space_files_ranked(
            &fixture.state,
            &fixture.person,
            SPACE,
            PageOptions::new(Some(2), None, PageSizes::default()).unwrap(),
            SpaceFileFilters::default(),
        )
        .await
        .unwrap();
        let ids1: Vec<_> = page1
            .items
            .iter()
            .map(|i| i.file.file.id.as_str())
            .collect();
        assert_eq!(ids1, [waiting.file_id.as_str(), reported.file.id.as_str()]);
        let page2 = list_space_files_ranked(
            &fixture.state,
            &fixture.person,
            SPACE,
            PageOptions::new(Some(2), page1.next_cursor, PageSizes::default()).unwrap(),
            SpaceFileFilters::default(),
        )
        .await
        .unwrap();
        let ids2: Vec<_> = page2
            .items
            .iter()
            .map(|i| i.file.file.id.as_str())
            .collect();
        assert_eq!(ids2, [newer_2.file_id.as_str(), newer_1.file_id.as_str()]);
        assert!(page2.next_cursor.is_none());
    })
    .await;
}

#[tokio::test]
async fn ranked_files_drops_link_back_after_last_report_withdrawn() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Links").await;
        let reported = record_link(fixture, &task, DOC_URL, "Reported doc").await;
        let newer = uploaded_named(store, &task, "newer.txt", b"new").await;
        set_file_completed_at(fixture, &reported.file.id, "2026-01-01T00:00:00Z").await;
        set_file_completed_at(fixture, &newer.file_id, "2026-01-02T00:00:00Z").await;
        fixture
            .state
            .run_write(async |write| {
                report_file_link(write, &fixture.person, file_at(&reported)).await
            })
            .await
            .unwrap();
        let before = list_space_files_ranked(
            &fixture.state,
            &fixture.person,
            SPACE,
            PageOptions::new(Some(2), None, PageSizes::default()).unwrap(),
            SpaceFileFilters::default(),
        )
        .await
        .unwrap();
        assert_eq!(before.items[0].file.file.id, reported.file.id);
        fixture
            .state
            .run_write(async |write| {
                withdraw_file_report(write, &fixture.person, file_at(&reported)).await
            })
            .await
            .unwrap();
        let after = list_space_files_ranked(
            &fixture.state,
            &fixture.person,
            SPACE,
            PageOptions::new(Some(2), None, PageSizes::default()).unwrap(),
            SpaceFileFilters::default(),
        )
        .await
        .unwrap();
        assert_eq!(after.items[0].file.file.id, newer.file_id);
    })
    .await;
}

#[tokio::test]
async fn ranked_files_keeps_outsider_from_seeing_reported_link() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        let (_, link) = setup_link(fixture).await;
        let (outsider, _) = member(fixture, "outsider", &[]).await;
        fixture
            .state
            .run_write(async |write| report_file_link(write, &fixture.person, file_at(&link)).await)
            .await
            .unwrap();
        let err = list_space_files_ranked(
            &fixture.state,
            &outsider,
            SPACE,
            PageOptions::new(Some(10), None, PageSizes::default()).unwrap(),
            SpaceFileFilters::default(),
        )
        .await;
        assert!(
            matches!(
                err,
                Err(AgentFileError::Access(TaskAccessError::Space(
                    SpaceAccessError::NotFound
                )))
            ),
            "{err:?}"
        );
    })
    .await;
}
