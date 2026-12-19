use lorebay_core::{
    AgentFileName, AgentFileStore, AgentFileSummary, CreatedTask, NewAgentFile, NewAgentFileStore,
    NotePassageInput, OpenNoteInput, TaskEnding, TaskFinishInput, TaskResultDraft, TaskResultInput,
    finish_task, read_task, start_agent_file_store,
};

use super::helpers::{self, Fixture, SPACE, target, with_sqlite};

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

#[expect(
    clippy::unwrap_used,
    reason = "scenario helper stores a markdown file with fixture content"
)]
async fn upload_markdown(fixture: &Fixture, task: &CreatedTask) -> AgentFileStore {
    let content = b"a\nb\nc\n";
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
    helpers::complete(
        &fixture.state,
        &fixture.streams,
        &fixture.agent,
        target(task),
        &file.id,
    )
    .await
    .unwrap();
    file
}
