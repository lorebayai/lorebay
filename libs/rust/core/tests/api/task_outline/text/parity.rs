use lorebay_core::{
    Caller, CreatedTask, DecisionInput, OpenNoteInput, TASK_CHANGED, TASK_CHECKPOINT_ADDED,
    TASK_FINISHED, TaskChanges, TaskEnding, TaskFinishInput, TaskOutlineText, TaskResultDraft,
    TaskResultInput, VerifiedAgentOutcome, VerifiedItemInput, change_task, finish_task,
};

use super::super::super::helpers::{
    Fixture, SPACE, TestCallerResolver, org_member, with_postgres, with_sqlite,
};
use super::{
    ask_as, create_claimed_task, key_target, propose_as, read_parts_as, rejoin_parts,
    save_checkpoint, wait_kind,
};

async fn save_draft(fixture: &Fixture, agent: &Caller, task: &CreatedTask, draft: TaskResultDraft) {
    let changes = TaskChanges::builder()
        .result(TaskResultInput::try_new(draft).unwrap())
        .build();
    fixture
        .state
        .run_write(async |w| change_task(w, agent, key_target(task), changes).await)
        .await
        .unwrap();
}

async fn finish(fixture: &Fixture, agent: &Caller, task: &CreatedTask, draft: TaskResultDraft) {
    let finish_in = TaskFinishInput::builder()
        .result(TaskResultInput::try_new(draft).unwrap())
        .ending(TaskEnding::Done)
        .build();
    fixture
        .state
        .run_write(async |w| finish_task(w, agent, key_target(task), finish_in).await)
        .await
        .unwrap();
}

fn passing(what: impl Into<String>) -> VerifiedItemInput {
    VerifiedItemInput::builder()
        .what(what.into())
        .outcome(VerifiedAgentOutcome::Pass)
        .build()
}

fn decision(choice: impl Into<String>) -> DecisionInput {
    DecisionInput::builder().choice(choice.into()).build()
}

fn shared_name(holder: &Caller) -> String {
    format!("alice's {}", holder.agent.as_ref().unwrap().name)
}

/// Every reader gets the same parts, each within the cap, that differ only in the holder's marks.
async fn assert_same_parts(
    fixture: &Fixture,
    (holder, other): (&Caller, &Caller),
    task: &CreatedTask,
    chapter: Option<i64>,
) -> Vec<TaskOutlineText> {
    let bare = &holder.agent.as_ref().unwrap().name;
    let name = shared_name(holder);
    let person = read_parts_as(fixture, &fixture.person, task, (chapter, None)).await;
    for part in &person {
        let named = part.text.matches(bare).count();
        assert_eq!(part.text.matches(&name).count(), named, "{}", part.text);
    }
    for reader in [holder, other] {
        let parts = read_parts_as(fixture, reader, task, (chapter, None)).await;
        assert_eq!(parts.len(), person.len(), "chapter {chapter:?}");
        for (theirs, part) in parts.iter().zip(&person) {
            assert!(theirs.text.chars().count() <= 8_000, "{}", theirs.text);
            assert!(part.text.chars().count() <= 8_000, "{}", part.text);
            let unmarked = theirs
                .text
                .replace("you say it passes", &format!("{name} says it passes"))
                .replace(" (you)", "");
            assert_eq!(unmarked, part.text, "part {} of {chapter:?}", part.part);
        }
    }
    person
}

#[tokio::test]
async fn read_task_outline_text_caps_each_part_when_draft_mixes_both_marks() {
    with_postgres(async |fixture| assert_mixed_draft_parts(fixture).await).await;
    with_sqlite(async |fixture, _| assert_mixed_draft_parts(fixture).await).await;
}

async fn assert_mixed_draft_parts(fixture: &Fixture) {
    fixture.space().await;
    let holder = fixture.agent_named(&fixture.person, &"a".repeat(80)).await;
    let mut tasks = Vec::new();
    // Decisions and notes read longer to the holder, passing checks to everyone else.
    for (title, decisions, checks, notes) in [("Holder", 70, 6, 0), ("Person", 0, 20, 300)] {
        let task = create_claimed_task(fixture, &holder, title).await;
        save_checkpoint(fixture, &holder, &task, "Draft step", None).await;
        let draft = TaskResultDraft::builder()
            .decisions((0..decisions).map(|_| decision("x")).collect::<Vec<_>>())
            .verified((0..checks).map(|_| passing("x")).collect::<Vec<_>>())
            .open(
                (0..notes)
                    .map(|_| OpenNoteInput::builder().text("x").build())
                    .collect::<Vec<_>>(),
            )
            .build();
        save_draft(fixture, &holder, &task, draft).await;
        tasks.push(task);
    }
    wait_kind(fixture, 2, TASK_CHANGED.name).await;
    for task in &tasks {
        let readers = (&holder, &fixture.agent);
        let parts = assert_same_parts(fixture, readers, task, Some(2)).await;
        assert!(parts.len() >= 2, "{}", parts.len());
    }
}

#[tokio::test]
async fn read_task_outline_text_breaks_long_lines_at_same_place_for_all_readers() {
    with_postgres(async |fixture| assert_long_line_parts(fixture).await).await;
    with_sqlite(async |fixture, _| assert_long_line_parts(fixture).await).await;
}

async fn assert_long_line_parts(fixture: &Fixture) {
    fixture.space().await;
    let holder = fixture.agent_named(&fixture.person, &"a".repeat(80)).await;
    let task = create_claimed_task(fixture, &holder, "Long lines").await;
    save_checkpoint(fixture, &holder, &task, "Long step", None).await;
    let long = "é—🚀".repeat(2_550);
    let draft = TaskResultDraft::builder()
        .headline(Some("Long records".to_owned()))
        .verified(vec![passing(long.clone())])
        .open(vec![OpenNoteInput::builder().text(long.clone()).build()])
        .build();
    finish(fixture, &holder, &task, draft).await;
    wait_kind(fixture, 1, TASK_FINISHED.name).await;
    let readers = (&holder, &fixture.agent);
    let parts = assert_same_parts(fixture, readers, &task, Some(2)).await;
    assert!(parts.len() >= 3, "{}", parts.len());
}

#[tokio::test]
async fn read_task_outline_text_shortens_long_decisions_same_for_all_readers() {
    with_postgres(async |fixture| assert_long_decisions(fixture).await).await;
    with_sqlite(async |fixture, _| assert_long_decisions(fixture).await).await;
}

async fn assert_long_decisions(fixture: &Fixture) {
    fixture.space().await;
    let holder = &fixture.agent;
    let other = fixture.agent_named(&fixture.person, "Second helper").await;
    let name = shared_name(holder);
    let prefix = format!("- the 1st decision of v1 by {name}: ")
        .chars()
        .count();
    // 1,997 characters fit a reader without the mark and not the holder with it.
    for (idx, length) in [1_997 - prefix, 2_500].into_iter().enumerate() {
        let task = fixture.task("Long decision").await;
        save_checkpoint(fixture, holder, &task, "Decide", None).await;
        let draft = TaskResultDraft::builder()
            .headline(Some("Decided".to_owned()))
            .decisions(vec![decision("d".repeat(length))])
            .build();
        finish(fixture, holder, &task, draft).await;
        wait_kind(fixture, idx + 1, TASK_FINISHED.name).await;
        assert_same_parts(fixture, (holder, &other), &task, None).await;
    }
}

/// A repeatable xorshift, so a failing shape of records comes back on every run.
struct Seeded(u64);

impl Seeded {
    fn between(&mut self, low: usize, high: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        low + usize::try_from(self.0 % (high - low + 1) as u64).unwrap()
    }

    /// Text of `length` characters of one to four bytes, with a line break about every `line`.
    fn text(&mut self, length: usize, line: Option<usize>) -> String {
        const ALPHABET: [char; 8] = ['a', 'b', 'c', 'd', ' ', 'é', '—', '🚀'];
        let mut text = String::from("x");
        for at in 2..length {
            if line.is_some_and(|line| at % line == 0 && at + 2 < length) {
                text.push_str("x\nx");
                continue;
            }
            text.push(ALPHABET[self.between(0, ALPHABET.len() - 1)]);
        }
        text.push('x');
        text
    }

    fn one_line(&mut self, low: usize, high: usize) -> String {
        let length = self.between(low, high);
        self.text(length, None)
    }

    fn lines(&mut self, low: usize, high: usize) -> String {
        let (length, line) = (self.between(low, high), self.between(40, 900));
        self.text(length, Some(line))
    }

    /// Short records, one of them replaced by `long`.
    fn records(&mut self, count: usize, long: String) -> Vec<String> {
        let mut records: Vec<_> = (0..count).map(|_| self.one_line(3, 250)).collect();
        let at = self.between(0, count - 1);
        records[at] = long;
        records
    }

    fn decisions(&mut self, count: usize) -> Vec<DecisionInput> {
        (0..count)
            .map(|_| decision(self.lines(1_900, 2_100)))
            .collect()
    }

    /// Both kinds of marks, a line too long for a part and a long note with line breaks.
    fn draft(&mut self) -> TaskResultDraft {
        let count = self.between(1, 6);
        let decisions = self.decisions(count);
        let (count, long) = (self.between(4, 15), self.one_line(7_700, 9_000));
        let checks = self
            .records(count, long)
            .into_iter()
            .map(|what| {
                let failed = self.between(0, 3) == 0;
                VerifiedItemInput::builder()
                    .what(what)
                    .outcome(if failed {
                        VerifiedAgentOutcome::Fail
                    } else {
                        VerifiedAgentOutcome::Pass
                    })
                    .build()
            })
            .collect::<Vec<_>>();
        let (count, long) = (self.between(4, 12), self.lines(2_000, 8_500));
        let notes = self
            .records(count, long)
            .into_iter()
            .map(|note| OpenNoteInput::builder().text(note).build())
            .collect::<Vec<_>>();
        TaskResultDraft::builder()
            .headline(Some(self.one_line(5, 180)))
            .decisions(decisions)
            .verified(checks)
            .open(notes)
            .build()
    }
}

#[derive(Clone, Copy)]
enum Shape {
    /// A finished result of long decisions alone, which the whole outline shows shortened.
    Decided,
    /// A finished result too large for the whole outline.
    Ended,
    /// A draft, with questions and a proposal waiting.
    Waiting,
}

struct Generated {
    holder: Caller,
    task: CreatedTask,
    questions: Vec<String>,
}

async fn generate(fixture: &Fixture, random: &mut Seeded, shape: Shape) -> Generated {
    let name = random.one_line(5, 100);
    let holder = fixture.agent_named(&fixture.person, &name).await;
    let title = random.one_line(10, 200);
    let task = create_claimed_task(fixture, &holder, &title).await;
    let (headline, body) = (random.one_line(5, 200), random.lines(100, 3_000));
    save_checkpoint(fixture, &holder, &task, &headline, Some(&body)).await;
    let mut questions = Vec::new();
    match shape {
        Shape::Decided => {
            let draft = TaskResultDraft::builder()
                .headline(Some("Decided".to_owned()))
                .decisions(random.decisions(3))
                .build();
            finish(fixture, &holder, &task, draft).await;
        }
        Shape::Ended => finish(fixture, &holder, &task, random.draft()).await,
        Shape::Waiting => {
            save_draft(fixture, &holder, &task, random.draft()).await;
            for length in [random.between(7_700, 9_000), random.between(100, 4_000)] {
                let question = random.lines(length, length);
                ask_as(fixture, &holder, &task, &question, false).await;
                questions.push(question);
            }
            let content = random.lines(100, 2_000);
            propose_as(fixture, &holder, &task, ("Generated entry", &content)).await;
        }
    }
    Generated {
        holder,
        task,
        questions,
    }
}

async fn assert_generated_parity(fixture: &Fixture, other: &Caller, generated: &Generated) {
    let Generated {
        holder,
        task,
        questions,
    } = generated;
    let readers = (holder, other);
    let whole = assert_same_parts(fixture, readers, task, None).await;
    let joined = rejoin_parts(&whole);
    for question in questions {
        assert!(joined.contains(question), "a waiting question was cut");
    }
    let last = whole[0].chapters.last().unwrap().number;
    assert_same_parts(fixture, readers, task, Some(last)).await;
}

#[tokio::test]
async fn read_task_outline_text_gives_every_reader_same_parts_for_generated_records() {
    with_postgres(async |fixture| assert_generated_records(fixture).await).await;
    with_sqlite(async |fixture, _| assert_generated_records(fixture).await).await;
}

async fn assert_generated_records(fixture: &Fixture) {
    fixture.space().await;
    let resolver = TestCallerResolver::default();
    let (bob, _) = org_member(&fixture.state, &resolver, &fixture.person, "bob", &[SPACE]).await;
    let other = fixture.agent_named(&bob, "Other helper").await;
    let mut random = Seeded(0x1282);
    let mut generated = Vec::new();
    for shape in [Shape::Waiting, Shape::Ended, Shape::Decided] {
        generated.push(generate(fixture, &mut random, shape).await);
    }
    let last = fixture.task("Written last").await;
    save_checkpoint(fixture, &fixture.agent, &last, "Last", None).await;
    // Postgres shows the last write only after every earlier one.
    wait_kind(fixture, generated.len() + 1, TASK_CHECKPOINT_ADDED.name).await;
    for one in &generated {
        assert_generated_parity(fixture, &other, one).await;
    }
}
