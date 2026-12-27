use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use bytes::Bytes;
use futures_util::future::BoxFuture;
use lorebay_core::{
    AgentFileName, AgentFileStore, AgentFileSummary, CreatedTask, FileStreams, HistoryPageInput,
    LibraryState, NewAgentFile, NewAgentFileStore, NewCheckpoint, NotePassageInput, OpenNoteInput,
    ResultSection, StoreReport, TaskChanges, TaskEnding, TaskFinishInput, TaskInclude, TaskRead,
    TaskResultDraft, TaskResultInput, TextSettings, WriteOperation, add_checkpoint, change_task,
    claim_task, finish_task, read_checkpoint, read_task, read_task_history, read_task_results,
    renew_task_claim, report_agent_file, resolve_result_passages, start_agent_file_store,
};
use lorebay_storage::{
    BlobPage, BlobStore, BlobStoreCapabilities, ByteStream, JournalPage, Part, StorageError, Upload,
};

use super::declined_duplicates::RefuseReadTarget;
use super::helpers::{self, Fixture, Gates, SPACE, page, target, with_sqlite};

#[tokio::test]
async fn deleted_file_leaves_note_without_passage() {
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        let task = fixture.task("Deleting passage file").await;
        let file = upload_markdown(fixture, &task).await;
        let finish = TaskFinishInput::builder()
            .result(
                TaskResultInput::try_new(
                    TaskResultDraft::builder()
                        .headline(Some("Done".to_owned()))
                        .open(vec![
                            OpenNoteInput::builder()
                                .text("Check the second line")
                                .passage(Some(
                                    NotePassageInput::builder()
                                        .file(file.key.clone())
                                        .version(1)
                                        .start(2)
                                        .end(2)
                                        .quote("b")
                                        .build(),
                                ))
                                .build(),
                        ])
                        .build(),
                )
                .unwrap(),
            )
            .ending(TaskEnding::Done)
            .build();
        let finished = fixture
            .state
            .run_write(async |write| {
                finish_task(write, &fixture.agent, target(&task), finish).await
            })
            .await
            .unwrap();
        assert!(
            finished.read.task.result.as_ref().unwrap().open[0]
                .passage
                .is_some()
        );
        helpers::delete(&fixture.state, &fixture.person, target(&task), &file.key)
            .await
            .unwrap();
        let read = read_task(&fixture.state, &fixture.person, SPACE, &task.key, None)
            .await
            .unwrap();
        let note = &read.task.result.as_ref().unwrap().open[0];
        assert_eq!(note.text, "Check the second line");
        assert_eq!(note.passage, None);
    })
    .await;
}

#[tokio::test]
async fn resolve_result_passages_reads_file_once_for_three_quotes() {
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        let task = fixture.task("Single read for three quotes").await;
        let file = upload_markdown(fixture, &task).await;
        let reads = Arc::new(AtomicUsize::new(0));
        let counting = FileStreams::new(
            Arc::new(CountingBlobs {
                inner: fixture.streams.blobs.clone(),
                reads: reads.clone(),
            }),
            fixture.streams.keys.clone(),
            fixture.streams.root.clone(),
        );
        let mut result = TaskResultInput::try_new(
            TaskResultDraft::builder()
                .headline(Some("Done".to_owned()))
                .open(
                    ["a", "b", "c"]
                        .into_iter()
                        .map(|quote| {
                            OpenNoteInput::builder()
                                .text(format!("Check {quote}"))
                                .passage(Some(
                                    NotePassageInput::builder()
                                        .file(file.key.clone())
                                        .quote(quote)
                                        .build(),
                                ))
                                .build()
                        })
                        .collect::<Vec<_>>(),
                )
                .build(),
        )
        .unwrap();
        resolve_result_passages(
            (&fixture.state, &counting),
            &fixture.agent,
            WriteOperation::ChangeTask,
            target(&task),
            &mut result,
        )
        .await
        .unwrap();
        // `read_texts_stream` opens 3 ranged `content_bytes` streams (header, hidden runs, body),
        // and each ranged read issues 2 `BlobStore::read` calls (envelope header + frames).
        assert_eq!(reads.load(Ordering::SeqCst), 6);
    })
    .await;
}

#[tokio::test]
async fn resolve_result_passages_matches_ten_thousand_one_letter_quotes_on_large_file() {
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        let task = fixture.task("Ten thousand quotes").await;
        let mut content = "x".repeat(3_000_000);
        content.push('\n');
        let quotes: Vec<String> = (0..10_000_u32)
            .map(|offset| {
                let ch = char::from_u32(0x4E00 + offset).unwrap();
                content.push(ch);
                ch.to_string()
            })
            .collect();
        let file = upload_content(fixture, &task, content.as_bytes()).await;
        let mut result = quote_result(&file.key, &quotes, None);
        resolve_result_passages(
            (&fixture.state, &fixture.streams),
            &fixture.agent,
            WriteOperation::ChangeTask,
            target(&task),
            &mut result,
        )
        .await
        .unwrap();
    })
    .await;
}

#[tokio::test]
async fn resolve_result_passages_matches_nested_quotes_on_long_line() {
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        let task = fixture.task("Nested quotes").await;
        let mut content = "a".repeat(3_000_000);
        content.push_str("\nb");
        let quotes: Vec<String> = (1..=150).map(|len| "a".repeat(len)).collect();
        let file = upload_content(fixture, &task, content.as_bytes()).await;
        let mut result = quote_result(&file.key, &quotes, None);
        let expected = quote_result(&file.key, &quotes, Some(1));
        resolve_result_passages(
            (&fixture.state, &fixture.streams),
            &fixture.agent,
            WriteOperation::ChangeTask,
            target(&task),
            &mut result,
        )
        .await
        .unwrap();
        assert_eq!(result, expected);
    })
    .await;
}

#[tokio::test]
async fn resolve_result_passages_keeps_unchanged_quote_after_limit_drops() {
    with_sqlite(async |f, _| unchanged_quote_after_limit_drops(f).await).await;
    helpers::with_postgres(unchanged_quote_after_limit_drops).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario checks unchanged passage lookup under lowered limit"
)]
async fn unchanged_quote_after_limit_drops(f: &Fixture) {
    f.space().await;
    let task = f.task("Lowered passage limit").await;
    let quote = "q".repeat(120);
    let file = upload_content(f, &task, format!("{quote}\n").as_bytes()).await;
    let mut initial = quote_result(&file.key, std::slice::from_ref(&quote), None);
    resolve_result_passages(
        (&f.state, &f.streams),
        &f.agent,
        WriteOperation::ChangeTask,
        target(&task),
        &mut initial,
    )
    .await
    .unwrap();
    let save = TaskChanges::builder().result(Some(initial)).build();
    f.state
        .run_write(async |w| change_task(w, &f.agent, target(&task), save).await)
        .await
        .unwrap();

    let lowered = f.state_with(Gates {
        texts: Some(TextSettings {
            passage: 50,
            ..Default::default()
        }),
        ..Default::default()
    });
    let mut resend = quote_result_with(&file.key, Some("After"), ".", &quote);
    resolve_result_passages(
        (&lowered, &f.streams),
        &f.agent,
        WriteOperation::ChangeTask,
        target(&task),
        &mut resend,
    )
    .await
    .unwrap();
    let edit = TaskChanges::builder().result(Some(resend)).build();
    let changed = lowered
        .run_write(async |w| change_task(w, &f.agent, target(&task), edit).await)
        .await
        .unwrap();
    let saved = changed.read.task.result.as_ref().unwrap();
    assert_eq!(saved.headline.as_deref(), Some("After"));
    assert_eq!(saved.open[0].passage.as_ref().unwrap().quote, quote);

    let mut modified = quote_result_with(&file.key, None, "Changed", &quote);
    let err = resolve_result_passages(
        (&lowered, &f.streams),
        &f.agent,
        WriteOperation::ChangeTask,
        target(&task),
        &mut modified,
    )
    .await
    .unwrap_err();
    assert_eq!(err.code(), "validation.failed");
    assert!(err.to_string().contains("120") && err.to_string().contains("50"));
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario helper builds quote-only passage result"
)]
fn quote_result_with(
    file_key: &str,
    headline: Option<&str>,
    note_text: &str,
    quote: &str,
) -> TaskResultInput {
    TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(headline.map(str::to_owned))
            .open(vec![
                OpenNoteInput::builder()
                    .text(note_text)
                    .passage(Some(
                        NotePassageInput::builder()
                            .file(file_key.to_owned())
                            .quote(quote.to_owned())
                            .build(),
                    ))
                    .build(),
            ])
            .build(),
    )
    .unwrap()
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario helper builds quote passages for lookup tests"
)]
fn quote_result(file_key: &str, quotes: &[String], line: Option<i64>) -> TaskResultInput {
    TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Done".to_owned()))
            .open(
                quotes
                    .iter()
                    .map(|quote| {
                        let passage = match line {
                            Some(line) => NotePassageInput::builder()
                                .file(file_key.to_owned())
                                .version(1)
                                .start(line)
                                .end(line)
                                .quote(quote.clone())
                                .build(),
                            None => NotePassageInput::builder()
                                .file(file_key.to_owned())
                                .quote(quote.clone())
                                .build(),
                        };
                        OpenNoteInput::builder()
                            .text(".")
                            .passage(Some(passage))
                            .build()
                    })
                    .collect::<Vec<_>>(),
            )
            .build(),
    )
    .unwrap()
}

struct CountingBlobs {
    inner: Arc<dyn BlobStore>,
    reads: Arc<AtomicUsize>,
}

impl BlobStore for CountingBlobs {
    fn capabilities(&self) -> BlobStoreCapabilities {
        self.inner.capabilities()
    }
    fn abort<'a>(&'a self, upload: &'a Upload) -> BoxFuture<'a, Result<(), StorageError>> {
        self.inner.abort(upload)
    }
    fn append_journal<'a>(
        &'a self,
        name: &'a str,
        entry: Bytes,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        self.inner.append_journal(name, entry)
    }
    fn complete<'a>(
        &'a self,
        upload: &'a Upload,
        parts: Vec<Part>,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        self.inner.complete(upload, parts)
    }
    fn create<'a>(
        &'a self,
        location: &'a str,
        bytes: Bytes,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        self.inner.create(location, bytes)
    }
    fn create_multipart<'a>(
        &'a self,
        location: &'a str,
    ) -> BoxFuture<'a, Result<Upload, StorageError>> {
        self.inner.create_multipart(location)
    }
    fn delete<'a>(&'a self, location: &'a str) -> BoxFuture<'a, Result<(), StorageError>> {
        self.inner.delete(location)
    }
    fn list<'a>(
        &'a self,
        prefix: &'a str,
        cursor: Option<&'a str>,
    ) -> BoxFuture<'a, Result<BlobPage, StorageError>> {
        self.inner.list(prefix, cursor)
    }
    fn list_journal<'a>(
        &'a self,
        after: &'a str,
        cursor: Option<&'a str>,
    ) -> BoxFuture<'a, Result<JournalPage, StorageError>> {
        self.inner.list_journal(after, cursor)
    }
    fn put_part<'a>(
        &'a self,
        upload: &'a Upload,
        number: u32,
        bytes: Bytes,
    ) -> BoxFuture<'a, Result<Part, StorageError>> {
        self.inner.put_part(upload, number, bytes)
    }
    fn read<'a>(
        &'a self,
        location: &'a str,
        range: Option<Range<u64>>,
        max_bytes: u64,
    ) -> BoxFuture<'a, Result<ByteStream<'static>, StorageError>> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.inner.read(location, range, max_bytes)
    }
}

async fn upload_markdown(fixture: &Fixture, task: &CreatedTask) -> AgentFileStore {
    upload_content(fixture, task, b"a\nb\nc\n").await
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario helper stores a markdown file with fixture content"
)]
async fn upload_content(fixture: &Fixture, task: &CreatedTask, content: &[u8]) -> AgentFileStore {
    let file = fixture
        .state
        .run_write(async |write| {
            start_agent_file_store(
                write,
                &fixture.streams,
                &fixture.agent,
                target(task),
                NewAgentFileStore {
                    file: NewAgentFile::builder()
                        .file_name(AgentFileName::try_from("notes.md".to_owned()).unwrap())
                        .summary(AgentFileSummary::try_from("Notes".to_owned()).unwrap())
                        .build(),
                    size: content.len() as u64,
                },
            )
            .await
        })
        .await
        .unwrap();
    helpers::put(fixture, &file, content).await;
    report_agent_file(
        &fixture.state,
        &fixture.streams,
        &fixture.agent,
        StoreReport {
            at: None,
            store: &file.id,
            sent: content.len() as u64,
        },
    )
    .await
    .unwrap();
    file
}

#[tokio::test]
async fn task_writes_apply_read_filter() {
    with_sqlite(async |f, _| {
        f.space().await;
        for space_filter in [false, true] {
            let task = f.task("Filtered responses").await;
            let file = upload_markdown(f, &task).await;
            let denied = filtered_state(f, &file, space_filter).await;
            let result = quote_result(&file.key, &["b".into()], Some(2));
            let changes = TaskChanges::builder().result(Some(result.clone())).build();
            let changed = denied
                .run_write(async |w| change_task(w, &f.agent, target(&task), changes).await)
                .await
                .unwrap();
            assert_filtered_read(&changed.read);
            let claimed = denied
                .run_write(async |w| claim_task(w, &f.agent, target(&task)).await)
                .await
                .unwrap();
            assert_filtered_read(&claimed);
            let renewed = denied
                .run_write(async |w| renew_task_claim(w, &f.agent, target(&task)).await)
                .await
                .unwrap();
            assert_filtered_read(&renewed.task);
            let finish = TaskFinishInput::builder()
                .result(result)
                .ending(TaskEnding::Done)
                .build();
            let finished = denied
                .run_write(async |w| finish_task(w, &f.agent, target(&task), finish).await)
                .await
                .unwrap();
            assert_filtered_read(&finished.read);
        }
    })
    .await;
}

#[tokio::test]
async fn checkpoints_apply_read_filter() {
    with_sqlite(async |f, _| {
        f.space().await;
        let task = f.task("Filtered checkpoints").await;
        let file = upload_markdown(f, &task).await;
        let denied = filtered_state(f, &file, false).await;
        let result = quote_result(&file.key, &["b".into()], Some(2));
        let mut ids = Vec::new();
        for result in [None, Some(result)] {
            let checkpoint = NewCheckpoint {
                spend: None,
                headline: "Evidence".to_owned().try_into().unwrap(),
                body: None,
                steps: None,
                result,
            };
            let added = denied
                .run_write(async |w| add_checkpoint(w, &f.agent, target(&task), checkpoint).await)
                .await
                .unwrap();
            assert!(
                added
                    .lacks
                    .iter()
                    .any(|lack| lack.section == ResultSection::Deliverables)
            );
            if let Some(snapshot) = &added.checkpoint.result {
                assert!(snapshot.result.deliverables.is_empty());
                assert!(snapshot.result.open[0].passage.is_none());
            }
            ids.push(added.checkpoint.id);
        }
        for id in ids {
            let replay = read_checkpoint(&denied, &f.agent, task.task_id.expose(), &id)
                .await
                .unwrap();
            assert!(
                replay
                    .lacks
                    .iter()
                    .any(|lack| lack.section == ResultSection::Deliverables)
            );
            if let Some(snapshot) = replay.checkpoint.result {
                assert!(snapshot.result.deliverables.is_empty());
                assert!(snapshot.result.open[0].passage.is_none());
            }
        }
    })
    .await;
}

async fn filtered_state(f: &Fixture, file: &AgentFileStore, space_filter: bool) -> LibraryState {
    let target = if space_filter {
        helpers::space_uuid(&f.state, &f.person, SPACE)
            .await
            .to_string()
    } else {
        file.file_id.clone()
    };
    f.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseReadTarget {
            operation: "get_file",
            target,
            agent_only: false,
        })),
        ..Gates::default()
    })
}

#[expect(clippy::unwrap_used, reason = "write replies carry their saved result")]
fn assert_filtered_read(read: &TaskRead) {
    assert!(read.files.is_empty());
    let result = read.task.result.as_ref().unwrap();
    assert!(result.deliverables.is_empty());
    assert!(result.empty_sections.contains(&ResultSection::Deliverables));
    assert!(result.open[0].passage.is_none());
}

#[tokio::test]
async fn task_reads_omit_files_and_passages_refused_by_host() {
    with_sqlite(async |f, _| {
        f.space().await;
        let task = f.task("File visibility").await;
        let file = upload_markdown(f, &task).await;
        let result = quote_result(&file.key, &["b".into()], Some(2));
        let checkpoint = NewCheckpoint {
            spend: None,
            headline: "Evidence".to_owned().try_into().unwrap(),
            body: None,
            steps: None,
            result: Some(result.clone()),
        };
        f.state
            .run_write(async |w| add_checkpoint(w, &f.agent, target(&task), checkpoint).await)
            .await
            .unwrap();
        let finish = TaskFinishInput::builder()
            .result(result)
            .ending(TaskEnding::Done)
            .build();
        f.state
            .run_write(async |write| finish_task(write, &f.agent, target(&task), finish).await)
            .await
            .unwrap();
        let mut denied = f.state.clone();
        let space = helpers::space_uuid(&f.state, &f.person, SPACE).await;
        let space = space.to_string();
        assert_task_files(f, &f.state, &task, true).await;
        for target in [file.file_id.clone(), space] {
            denied = f.state_with(Gates {
                caller_policy: Some(Arc::new(RefuseReadTarget {
                    operation: "get_file",
                    target,
                    agent_only: false,
                })),
                ..Gates::default()
            });
            assert_task_files(f, &denied, &task, false).await;
        }
        helpers::delete(&f.state, &f.person, target(&task), &file.key)
            .await
            .unwrap();
        let deleted = read_task(&denied, &f.person, SPACE, &task.key, None)
            .await
            .unwrap();
        assert_eq!(
            serde_json::to_value(&deleted.task.result.unwrap().deliverables).unwrap()[0]["name"],
            "notes.md"
        );
    })
    .await;
}

#[expect(clippy::unwrap_used, reason = "task reads must succeed")]
async fn assert_task_files(f: &Fixture, state: &LibraryState, task: &CreatedTask, visible: bool) {
    let (caller, key) = (&f.person, &task.key);
    let include = Some(TaskInclude::Results(page()));
    let read = read_task(state, caller, SPACE, key, include).await.unwrap();
    assert_eq!(!read.files.is_empty(), visible);
    let versions = read_task_results(state, caller, SPACE, key, page()).await;
    let versions = versions.unwrap();
    let history_page = HistoryPageInput::builder().build();
    let history = read_task_history(state, caller, target(task), history_page).await;
    let history = history.unwrap();
    let included = &read.results.as_ref().unwrap().items;
    let snapshots = history.items.iter().filter_map(|cp| cp.result.as_ref());
    assert!(snapshots.clone().next().is_some());
    let draft = read.task.result.iter();
    for result in draft
        .chain(included.iter().map(|v| &v.result))
        .chain(versions.items.iter().map(|v| &v.result))
        .chain(snapshots.map(|snapshot| &snapshot.result))
    {
        assert_eq!(!result.deliverables.is_empty(), visible);
        let empty = result.empty_sections.contains(&ResultSection::Deliverables);
        assert_eq!(empty, !visible);
        assert_eq!(result.open[0].passage.is_some(), visible);
    }
}
