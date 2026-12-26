import type {
  ScopedChapter,
  Scene,
} from "../views/spaces/outlines/goal-live-view/records";
import type { GoalLiveViewProps } from "../views/spaces/outlines/goal-live-view/view-model";

function chapterChanges(
  chapter: ScopedChapter,
  seen: ScopedChapter | undefined,
  readerId: string,
) {
  const events = (chapter.events ?? []).filter(
    (event) =>
      event.authorId !== readerId &&
      !seen?.events?.some(
        ({ kind, key, revision }) =>
          kind === event.kind &&
          key === event.key &&
          revision === event.revision,
      ),
  );
  const things = chapter.things.filter(
    (thing) =>
      thing.authorId !== readerId &&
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
    ({ id, waitsOnId, request }) =>
      waitsOnId === scene.readerId &&
      request.askerId !== scene.readerId &&
      !(recent && seen.asks.some((ask) => ask.id === id)),
  );
  const requestTargets = new Set(newRequests.flatMap(({ about }) => about));
  const changed = scene.chapters.flatMap((chapter) => {
    const changes = chapterChanges(
      chapter,
      byId.get(chapter.id),
      scene.readerId,
    );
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

  return {
    lastSeenAt: {
      dateTime: noUpdateSinceLook ? "2026-11-25" : "2026-11-20",
      ageMinutes: noUpdateSinceLook ? 2 : 5 * 24 * 60,
      counts: {
        updates: total.updates,
        plan: total.plan,
        results: total.results,
        checks: !recent || total.checks ? total.checks : undefined,
        failed: recent ? undefined : total.failed,
        failures: recent ? total.failed : undefined,
        answered: total.answered,
        decisions: total.decisions,
        requests: recent ? newRequests.length : undefined,
      },
      allSeen: marked && !changed.length && !newRequests.length,
    },
    latestUpdate:
      latest && latestChapterId
        ? {
            chapterId: latestChapterId,
            headline: latest.name,
            author: latest.who,
            statedHealth: latest.health ?? "onTrack",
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
        facts: {
          kind: "changed",
          checks,
          plan,
          ended,
          failed,
          results,
          returned,
          answered,
          spend: chapter.spend,
          budgetCrossings: 0,
        },
      }),
    ),
    exceptions: !latest
      ? []
      : [
          ...scene.checks.flatMap(({ id, name, state }) =>
            state === "failed"
              ? [
                  {
                    id: `check:${id}`,
                    text: name,
                    kind: "failedCheck" as const,
                  },
                ]
              : [],
          ),
          ...(current?.things ?? []).flatMap(({ id, title, kind, outside }) => {
            const outcome: "outside" | "failed" | "waiting" | undefined =
              outside
                ? "outside"
                : kind === "stopped"
                  ? "failed"
                  : kind === "waiting"
                    ? "waiting"
                    : undefined;
            return outcome
              ? [{ id: `task:${id}`, text: title, kind: outcome }]
              : [];
          }),
        ],
    onMarkAllSeen: markAllSeen,
  };
}
