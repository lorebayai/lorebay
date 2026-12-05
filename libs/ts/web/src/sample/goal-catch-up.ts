import type {
  Chapter,
  Scene,
} from "../views/spaces/outlines/goal-live-view/records";
import type { GoalLiveViewProps } from "../views/spaces/outlines/goal-live-view/view-model";

function tally(label: string, count: number) {
  return `${String(count)} ${label}${count === 1 ? "" : "s"}`;
}

function chapterChanges(
  chapter: Chapter,
  seen: Chapter | undefined,
  reader: string,
) {
  const events = (chapter.events ?? []).filter(
    (event) =>
      event.who !== reader &&
      !seen?.events?.some(
        ({ kind, key, revision }) =>
          kind === event.kind &&
          key === event.key &&
          revision === event.revision,
      ),
  );
  const things = chapter.things.filter(
    (thing) =>
      thing.who !== reader &&
      !seen?.things.some(
        ({ id, kind, revision }) =>
          id === thing.id && kind === thing.kind && revision === thing.revision,
      ),
  );
  const ofOutcome = (outcome: string) =>
    things.filter(
      (thing) => "catchUpOutcome" in thing && thing.catchUpOutcome === outcome,
    ).length;
  const failed = Math.max(
    0,
    (chapter.tasksFailed ?? 0) - (seen?.tasksFailed ?? 0),
  );
  const returned = ofOutcome("result-returned");
  return {
    updates: events.filter(({ kind }) => kind === "update"),
    plan: events.filter(({ kind }) => kind === "plan").length,
    checks: events.filter(({ kind }) => kind === "check").length,
    ended: Math.max(0, chapter.tasksDone - (seen?.tasksDone ?? 0)) + failed,
    failed,
    results: things.filter(({ kind }) => kind === "made").length,
    returned: returned + ofOutcome("result-delivered-after-return"),
    reviewed: returned + ofOutcome("result-reviewed"),
    answered: ofOutcome("question-answered"),
    decisions: things.filter(
      (thing) => thing.kind === "decided" && !("catchUpOutcome" in thing),
    ).length,
    spent: chapter.spend !== seen?.spend,
  };
}

export function goalCatchUp(
  scene: Scene,
  start: Scene,
  state: string,
  seenScene: Scene | undefined,
  markAllSeen: (() => void) | undefined,
): GoalLiveViewProps["catchUp"] {
  if (!state.startsWith("catch-up")) return;
  const noUpdateSinceLook = state === "catch-up-no-update";
  const marked = seenScene !== undefined || state === "catch-up-all-seen";
  const recent = noUpdateSinceLook || marked;
  const seen = seenScene ?? start;
  const lookedChapter = start.chapters.findIndex(
    ({ id }) => id === start.lastSeenChapterId,
  );
  const seenChapters = recent
    ? seen.chapters
    : seen.chapters.slice(0, lookedChapter + 1);
  const byId = new Map(seenChapters.map((chapter) => [chapter.id, chapter]));
  const current = scene.chapters.find(({ live }) => live);
  const newRequests = scene.asks.filter(
    ({ id, waitsOn, who }) =>
      waitsOn === scene.reader &&
      who !== scene.reader &&
      !(recent && seen.asks.some((ask) => ask.id === id)),
  );
  const requestTargets = new Set(newRequests.flatMap(({ about }) => about));
  const changed = scene.chapters.flatMap((chapter) => {
    const changes = chapterChanges(chapter, byId.get(chapter.id), scene.reader);
    return changes.updates.length ||
      changes.plan ||
      changes.checks ||
      changes.ended ||
      changes.results ||
      changes.reviewed ||
      changes.answered ||
      changes.decisions ||
      changes.spent ||
      chapter.things.some(({ id }) => requestTargets.has(id))
      ? [{ chapter, ...changes }]
      : [];
  });
  const total = changed.reduce(
    (counts, change) => ({
      updates: counts.updates + change.updates.length,
      plan: counts.plan + change.plan,
      checks: counts.checks + change.checks,
      results: counts.results + change.results + change.reviewed,
      failed: counts.failed + change.failed,
      answered: counts.answered + change.answered,
      decisions: counts.decisions + change.decisions,
    }),
    {
      updates: 0,
      plan: 0,
      checks: 0,
      results: 0,
      failed: 0,
      answered: 0,
      decisions: 0,
    },
  );
  const newUpdate = changed.findLast(({ updates }) => updates.length > 0);
  const previouslySeenUpdate =
    !noUpdateSinceLook && marked && !newUpdate
      ? scene.chapters
          .slice(lookedChapter + 1)
          .findLast(({ events }) =>
            events?.some(({ kind }) => kind === "update"),
          )
      : undefined;
  const latestChapterId = newUpdate?.chapter.id ?? previouslySeenUpdate?.id;
  const latest =
    newUpdate?.updates.at(-1) ??
    previouslySeenUpdate?.events?.findLast(({ kind }) => kind === "update");
  const counts = [
    tally("update", total.updates),
    tally("plan revision", total.plan),
    ...(!recent || total.checks ? [tally("check change", total.checks)] : []),
    tally("result", total.results),
    recent ? tally("failure", total.failed) : `${String(total.failed)} failed`,
    ...(total.answered ? [tally("answer", total.answered)] : []),
    ...(total.decisions ? [tally("decision", total.decisions)] : []),
    ...(recent && newRequests.length
      ? [tally("new request", newRequests.length)]
      : []),
  ];

  return {
    lastSeenAt: {
      label: noUpdateSinceLook ? "Nov 25" : "Nov 20",
      dateTime: noUpdateSinceLook ? "2026-11-25" : "2026-11-20",
      age: noUpdateSinceLook ? "2 min ago" : "5 d ago",
      counts: counts.join(" · "),
      allSeen: marked && !changed.length && !newRequests.length,
    },
    latestUpdate:
      latest && latestChapterId
        ? {
            chapterId: latestChapterId,
            headline: latest.name,
            author: latest.who,
            statedHealth: latest.line.split(" · ")[0] ?? latest.line,
            healthHref: scene.goalHref,
          }
        : undefined,
    chapterDigests: changed.map(
      ({
        chapter,
        checks,
        plan,
        ended,
        failed,
        results,
        returned,
        answered,
      }) => ({
        id: chapter.id,
        facts: [
          { name: "Checks", value: tally("check flip", checks) },
          { name: "Plan", value: tally("revision", plan) },
          {
            name: "Tasks",
            value: `${String(ended)} ended · ${String(failed)} failed`,
          },
          {
            name: "Results",
            value: `${String(results)} delivered · ${String(returned)} returned`,
          },
          { name: "Questions", value: `${String(answered)} answered` },
          {
            name: "Spend",
            value: `${chapter.spend ?? "No spend recorded"} · 0 budget crossings`,
          },
        ],
      }),
    ),
    exceptions: !latest
      ? []
      : [
          ...scene.checks.flatMap(({ id, name, state }) =>
            state === "failed"
              ? [{ id: `check:${id}`, text: `${name} · Failed check` }]
              : [],
          ),
          ...(current?.things ?? []).flatMap(({ id, title, kind, outside }) => {
            const label = outside
              ? "Outside the plan"
              : kind === "stopped"
                ? "Failed"
                : kind === "waiting"
                  ? "Waiting"
                  : undefined;
            return label
              ? [{ id: `task:${id}`, text: `${title} · ${label}` }]
              : [];
          }),
        ],
    onMarkAllSeen: markAllSeen,
  };
}
