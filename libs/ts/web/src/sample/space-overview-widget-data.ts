import { matchRoute, routePath } from "../routes";
import type { FileRecords } from "../views/spaces/files/file-view/file-record";
import { physicalFilePin } from "./story-pin-records";
import { pinKey, type SavedPin } from "./story-pins";
import type { Request } from "../views/spaces/requests/request";
import type { GoalListGoal } from "../views/spaces/goals/goals-list/goals-list-model";
import type { Task } from "../views/spaces/tasks/tasks-list/tasks-list-model";
import type {
  LatestResult,
  LatestResultsHistoricalArrival,
} from "@lorebay/ui/latest-results";
import type {
  LiveNowAgent,
  LiveNowItem,
  LiveNowPresence,
  LiveNowTask,
  LiveNowViewer,
} from "@lorebay/ui/live-now";
import type { PinnedRecord } from "@lorebay/ui/pinned";
import { person, world } from "@lorebay/ui/story-data";
import { formats } from "@lorebay/ui/format";
import { addressedGoalLive } from "./goal-live";
import { type Catalog, type StoredCopy } from "./space-file-catalog";
import {
  deletedCopyPreview,
  spaceFileThumbnail,
  taskOf,
  type LibraryFile,
} from "./space-files-data";
import { overviewDay } from "./space-overview-data";
import { shelfCheckpoint, type TaskResultHistory } from "./space-tasks";
import { spaceActor } from "./spaces-shared";
import { isTaskOutlineRequest, taskLiveSample } from "./task-live";

type Space = { id: string; name: string; href: string };
type OverviewRequest = { record: Request; assigned: string; canAct: boolean };

const minute = 60_000;
const day = 24 * 60 * minute;
const reviewStates = {
  "to review": "to-review",
  accepted: "accepted",
  returned: "returned",
  declined: "declined",
  delivered: "delivered",
} as const;

function reportMinutes(words?: string) {
  const parts = [...(words?.matchAll(/(\d+(?:\.\d+)?) (min|h|d)\w*/gu) ?? [])];
  if (!parts.length) return undefined;
  return parts.reduce(
    (sum, [, amount, unit]) =>
      sum + Number(amount) * (unit === "d" ? 1440 : unit === "h" ? 60 : 1),
    0,
  );
}

function livePresence(names: readonly string[], members: readonly string[]) {
  return names.flatMap<LiveNowPresence>((name) => {
    const actor = person(name);
    return actor && members.includes(name) ? [actor] : [];
  });
}

function readerRequests(
  waits: readonly OverviewRequest[],
  viewer: LiveNowViewer,
) {
  return [
    ...new Map(
      waits
        .filter(({ assigned }) => assigned === viewer.name)
        .map((entry) => [
          (entry.record.target.href ?? entry.record.target.spaceId) +
            "\0" +
            entry.record.id,
          entry,
        ]),
    ).values(),
  ];
}

export function overviewLive(
  space: Space,
  tasks: readonly Task[],
  goals: readonly GoalListGoal[],
  agents: readonly LiveNowAgent[],
  members: readonly string[],
  requests: readonly OverviewRequest[],
  viewer: LiveNowViewer,
  now: number,
) {
  const active = tasks.flatMap((task) => {
    const agent = agents.find(({ name }) => name === task.agent);
    if (!agent || (task.status !== "working" && task.status !== "waiting"))
      return [];
    const scene =
      task.key === "T-43" && space.id === "crew"
        ? taskLiveSample("working")
        : undefined;
    const checkpoint = task.checkpoint ?? shelfCheckpoint(task);
    const reportedAt =
      now -
      (reportMinutes(scene?.updated) ??
        checkpoint?.updatedMinutes ??
        task.minutes ??
        reportMinutes(task.age) ??
        0) *
        minute;
    const startedAt =
      now -
      (reportMinutes(scene?.elapsed ?? checkpoint?.elapsed) ??
        (now - reportedAt) / minute) *
        minute;
    const waits = requests.filter(
      ({ record }) =>
        record.target.spaceId === space.id &&
        record.target.section === "tasks" &&
        record.target.objectKey === task.key,
    );
    const pending =
      waits.find(({ assigned }) => assigned === viewer.name) ?? waits[0];
    const request = pending?.record;
    const headline = checkpoint?.headline ?? request?.meanwhile ?? task.reason;
    const folded = {
      key: task.key,
      title: task.title,
      reportedAt,
      ...(pending
        ? {
            waitingOn: person(pending.assigned) ?? {
              id: pending.assigned,
              name: pending.assigned,
            },
          }
        : { headline }),
    } satisfies LiveNowTask;
    return [
      {
        task,
        agent,
        waits,
        headline,
        reportedAt,
        startedAt,
        folded,
        viewers: livePresence(
          (scene?.presence ?? []).map(({ name }) => name),
          members,
        ),
        chapters:
          scene?.chapters.map((chapter, index) => ({
            number: index + 1,
            label: chapter.title,
          })) ?? [],
      },
    ];
  });
  const goalKeys = new Set(
    goals.filter(({ finished }) => !finished).map(({ key }) => key),
  );
  const requestLinks = new Map<string, { id: string; href: string }>();
  const runs: LiveNowItem[] = [];

  function readerRequest(
    key: string,
    entry: OverviewRequest | undefined,
    canOpen: boolean,
  ) {
    if (!entry) return;
    const { record } = entry;
    if (canOpen && record.target.objectKey)
      requestLinks.set(key, {
        id: record.id,
        href:
          routePath(
            record.target.section === "goals" ? "goal_live" : "task_live",
            {
              namespace: world.org.slug,
              space: record.target.spaceId,
              key: record.target.objectKey,
            },
          ) +
          "?request=" +
          encodeURIComponent(record.id),
      });
    return {
      id: record.id,
      question: record.question,
      recipient: viewer,
      canOpen,
    };
  }

  for (const goal of goals) {
    if (goal.finished) continue;
    const liveTasks = active
      .filter(({ task }) => task.goal === goal.key)
      .sort((a, b) => b.reportedAt - a.reportedAt);
    const latest = liveTasks[0];
    if (!latest) continue;
    const goalAgent = agents.find(({ name }) => name === goal.agent?.name);
    const scene = addressedGoalLive(goal, "");
    const goalWaits = requests.filter(
      ({ record }) =>
        record.target.spaceId === space.id &&
        record.target.section === "goals" &&
        record.target.objectKey === goal.key,
    );
    const waits = readerRequests(
      [...goalWaits, ...liveTasks.flatMap(({ waits }) => waits)],
      viewer,
    );
    const canOpen = ({ record, canAct }: OverviewRequest) =>
      canAct &&
      (record.target.section === "goals"
        ? scene?.asks.some(({ request }) => request.id === record.id) === true
        : isTaskOutlineRequest(
            record,
            space.id,
            record.target.objectKey ?? "",
          ));
    const primary = waits.find(canOpen) ?? waits[0];
    const related = tasks.filter((task) => task.goal === goal.key);
    const roundAge = reportMinutes(scene?.round?.age);
    const roundAt = roundAge === undefined ? 0 : now - roundAge * minute;
    runs.push({
      kind: "goal",
      key: goal.key,
      title: goal.title,
      spaceId: space.id,
      agent: goalAgent ?? latest.agent,
      startedAt: Math.min(...liveTasks.map(({ startedAt }) => startedAt)),
      reportedAt: Math.max(latest.reportedAt, roundAt),
      headline:
        roundAt > latest.reportedAt && scene?.round?.headline
          ? scene.round.headline
          : latest.headline,
      viewers: livePresence(
        [
          ...(scene?.readerPresence ? [scene.reader] : []),
          ...new Set(
            liveTasks.flatMap(({ viewers }) => viewers.map(({ name }) => name)),
          ),
        ].filter((name, index, names) => names.indexOf(name) === index),
        members,
      ),
      request: primary && readerRequest(goal.key, primary, canOpen(primary)),
      readerRequestCount: waits.length,
      tally: {
        chapters:
          scene?.chapters.flatMap((chapter, index, chapters) => {
            const live = index === chapters.length - 1 && chapter.live;
            if (!live && chapter.tasksDone === 0) return [];
            const ended =
              chapter.tasksDone === 1
                ? "1 task ended"
                : `${String(chapter.tasksDone)} tasks ended`;
            return [{ number: index + 1, label: live ? "Now" : ended }];
          }) ?? [],
        checks: goal.checks.map((check) => ({
          key: check.id,
          text: check.title,
          state: check.state === "claimed" ? "says" : check.state,
        })),
        counts: {
          working: liveTasks.length,
          done: related.filter(({ group }) => group === "done").length,
          failed: related.filter(({ status }) => status === "failed").length,
        },
      },
      tasks: liveTasks.map(({ folded }) => folded),
    });
  }
  for (const activeTask of active) {
    const {
      task,
      agent,
      headline,
      reportedAt,
      startedAt,
      waits,
      viewers,
      chapters,
    } = activeTask;
    if (task.goal && goalKeys.has(task.goal)) continue;
    const ownWaits = readerRequests(waits, viewer);
    const canOpen = ({ record, canAct }: OverviewRequest) =>
      canAct && isTaskOutlineRequest(record, space.id, task.key);
    const primary = ownWaits.find(canOpen) ?? ownWaits[0];
    runs.push({
      kind: "task",
      key: task.key,
      title: task.title,
      spaceId: space.id,
      agent,
      headline,
      reportedAt,
      startedAt,
      request: primary && readerRequest(task.key, primary, canOpen(primary)),
      readerRequestCount: ownWaits.length,
      viewers,
      tally: {
        chapters,
        checks: [],
        counts: { done: 0, failed: 0, working: 1 },
      },
    });
  }
  return { runs, requestLinks };
}

function fileVersionHref(
  spaceHref: string,
  file: LibraryFile,
  number?: number,
) {
  const scope = matchRoute(spaceHref)?.params;
  const href = routePath("file", {
    namespace: scope?.namespace ?? world.org.slug,
    space: scope?.space ?? "crew",
    path: `${file.task}/${file.filename}`,
  });
  return number === undefined ? href : href + "?v=" + String(number);
}

function fileVersionPreview(file: LibraryFile, copy: StoredCopy) {
  return (
    deletedCopyPreview(file.filename, copy) ??
    copy.preview ??
    spaceFileThumbnail(
      copy.number === file.version
        ? file
        : { ...file, coverExcerpt: undefined, coverImage: undefined },
    )
  );
}

export function overviewCatalogPins(
  space: Space,
  pins: readonly SavedPin[],
  catalog?: Catalog,
  files?: FileRecords,
) {
  return pins.flatMap<PinnedRecord>((pin) => {
    const { id } = pin;
    const projectedId = pinKey(pin);
    if (pin.kind !== "file" && pin.kind !== "link")
      return pin.tile ? [{ ...pin.tile, id: projectedId }] : [];
    const saved = catalog?.versions[id];
    const href = pin.tile?.href.split(/[?#]/u)[0];
    const standalone = href && files?.[href];
    if (
      standalone &&
      pin.kind === "file" &&
      (!saved ||
        standalone.filename !== saved.record.filename ||
        standalone.task?.key !== saved.record.task)
    ) {
      const copy = standalone.versions.find(
        ({ number, deleted }) => number === pin.version && !deleted,
      );
      const tile =
        copy && !standalone.removed
          ? physicalFilePin(standalone, copy, space.id).tile
          : undefined;
      return tile ? [{ ...tile, id: projectedId }] : [];
    }
    if (!saved) return pin.tile ? [{ ...pin.tile, id: projectedId }] : [];
    if (saved.details?.removed) return [];
    const copy = saved.versions.find(
      ({ deleted, number }) =>
        !deleted && (pin.kind === "link" || number === pin.version),
    );
    if (!copy) return [];
    const latest = Math.max(
      ...saved.versions
        .filter(({ deleted }) => !deleted)
        .map(({ number }) => number),
    );
    const file = saved.record;
    const common = {
      id: projectedId,
      title: saved.details?.title ?? file.title,
      href:
        pin.kind === "link"
          ? fileVersionHref(space.href, file)
          : fileVersionHref(space.href, file, copy.number),
      access: "open" as const,
      space: { id: space.id, name: space.name },
    };
    const record: PinnedRecord =
      file.kind === "link"
        ? { ...common, kind: "link", source: file.host ?? "Link" }
        : {
            ...common,
            kind: "file",
            preview: fileVersionPreview(file, copy),
            version: {
              label: "v" + String(copy.number),
              newer:
                latest > copy.number
                  ? {
                      label: "v" + String(latest),
                      href: fileVersionHref(space.href, file, latest),
                    }
                  : undefined,
            },
          };
    return [record];
  });
}

export function overviewResults(
  space: Space,
  tasks: readonly Task[],
  goals: readonly GoalListGoal[],
  requests: readonly { record: Request; assigned: string }[],
  history?: TaskResultHistory,
  catalog?: Catalog,
) {
  const groups = new Map<
    string,
    {
      result: number;
      originals: { file: LibraryFile; copy: StoredCopy }[];
    }
  >();
  for (const { record: file, versions } of Object.values(
    catalog?.versions ?? {},
  )) {
    if (!file.task || file.parent || file.role === "supporting" || file.draft)
      continue;
    for (const copy of versions) {
      if (copy.result === undefined || copy.restoredFrom !== undefined)
        continue;
      const id = file.task + ":" + String(copy.result);
      const group = groups.get(id) ?? { result: copy.result, originals: [] };
      group.originals.push({ file, copy });
      groups.set(id, group);
    }
  }
  const reference = Date.parse(overviewDay + "T00:00:00Z");
  const results: LatestResult[] = [];
  const historicalArrivals: LatestResultsHistoricalArrival[] = [];
  for (const [id, { originals, result }] of groups) {
    const first = originals[0];
    if (!first) continue;
    const taskKey = first.file.task;
    const task = tasks.find(({ key }) => key === taskKey);
    const lead =
      originals.find(({ file }) => file.filename === task?.result) ?? first;
    const delivered = Math.max(
      ...originals.map(({ file, copy }) => {
        const date = Date.parse(`${copy.date}, 2026 UTC`);
        return Number.isFinite(date) ? date : reference - file.days * day;
      }),
    );
    const days = Math.max(0, Math.round((reference - delivered) / day));
    const deliveredOn = new Date(reference - days * day)
      .toISOString()
      .slice(0, 10);
    const cover = lead.copy.deleted
      ? originals.find(({ copy }) => !copy.deleted)
      : lead;
    if (!cover) {
      if (days < 30)
        historicalArrivals.push({
          spaceId: space.id,
          date: deliveredOn,
          count: 1,
        });
      continue;
    }
    const { file, copy } = cover;
    const source = taskOf(lead.file);
    const canonicalHref =
      task?.href ??
      routePath("task", {
        namespace: world.org.slug,
        space: space.id,
        key: file.task,
      });
    const decision = history?.[canonicalHref]?.[result]?.decision;
    const waiting = requests.find(
      ({ record }) =>
        record.kind === "Review" &&
        record.target.objectKey === file.task &&
        (record.submittedVersion ?? task?.version) === result,
    );
    const review = decision
      ? decision.verdict === "changes"
        ? "returned"
        : decision.verdict
      : waiting
        ? "to-review"
        : lead.copy.verdict === "to review"
          ? "delivered"
          : reviewStates[lead.copy.verdict ?? "delivered"];
    const { name: agent, harness } = lead.copy.author;
    const actor = spaceActor(agent);
    const goal = goals.find(({ key }) => key === (task?.goal ?? source.goal));
    results.push({
      id,
      taskKey: file.task,
      title: task?.title ?? source.title,
      href:
        space.href + "/tasks/" + file.task + "?view=review&v=" + String(result),
      space: { id: space.id, name: space.name },
      goal: goal?.title ?? "Unfiled",
      agent:
        actor.kind === "agent"
          ? actor.agent
          : { name: agent, harness: harness ?? source.vendor },
      file: {
        name: file.title,
        kind: file.technicalKind ?? file.kind,
        facts: copy.facts ?? copy.size,
        preview:
          file.filename === "crew-faq.md"
            ? {
                kind: "md",
                head: "Crew FAQ",
                lines: [
                  "Does Crew include phone support?",
                  "Plans with 25 users stay on Crew; 26 or more move to Fleet.",
                  "Replies go out from support@rowanfield.example.",
                ],
              }
            : file.task === "T-75"
              ? {
                  kind: "md",
                  head: "Crew launch links",
                  lines: [
                    "Press page — rowanfield.example/crew",
                    "Launch workbook — launch plan and schedule",
                    "Status check: all links verified.",
                  ],
                }
              : fileVersionPreview(file, copy),
      },
      review,
      waitsOnId: waiting?.assigned,
      age: formats("en").age(days * 1440),
      ageMinutes: days * 1440,
      deliveredOn,
    });
  }
  return { results, historicalArrivals };
}
