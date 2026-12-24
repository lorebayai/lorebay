import type { AtWorkNowRecord } from "@lorebay/ui/at-work-now";
import type { LatestResult } from "@lorebay/ui/latest-results";
import type { Translate } from "@lorebay/ui/messages";
import type { PinnedRecord } from "@lorebay/ui/pinned";
import type { SinceYouLookedCounts } from "@lorebay/ui/since-you-looked";
import "server-only";

import { getSpaceUnseenCounts } from "../../api/catch-up";
import { listNamespaceResults } from "../../api/files";
import { listSpacePins } from "../../api/pins";
import { listSpaceRequestRows } from "../../api/requests";
import { listTasks, type TaskSummary } from "../../api/tasks";
import { routePath, type RouteId } from "../../routes";
import { call } from "../../server/caller";
import { walkMembers } from "../../server/people-data";
import { ageText } from "../../views/spaces/requests/request";
import {
  fileKindName,
  fileNameKind,
  sizeText,
} from "../../views/spaces/tasks/task-page/files-model";
import type { OverviewSource } from "../../widgets";
import { readFeed } from "./feed-data";
import {
  calendarDayInZone,
  fileVersionHref,
  resultState,
  spaceActor,
  spaceFileDownloadHref,
  spaceFileKindLabel,
} from "./files-data";
import { agePast, requestPage } from "./home-data";
import { requestView } from "./inbox-projection";

export type OverviewContext = {
  namespace: string;
  namespaceId: string;
  userId: string;
  personId: string;
  space: { id: string; slug: string; name: string };
  timeZone: string;
  locale: string;
  webBase: string;
  nowMs: number;
  t: Translate;
};

function page(
  { namespace, space, webBase }: OverviewContext,
  route: RouteId,
  params?: { key: string } | { path: string },
) {
  const path = routePath(route, { namespace, space: space.slug, ...params });
  return new URL(path.slice(1), webBase.replace(/\/?$/u, "/")).href;
}

function age({ t, nowMs }: OverviewContext, iso: string) {
  const minutes = agePast(iso, nowMs);
  return { minutes, label: ageText(t, minutes) };
}

function agentMark(id: string, name: string) {
  const { letter, tone } = spaceActor(name);
  return { id, name, letter, tone };
}

async function walkRequests({ namespace, space }: OverviewContext) {
  const rows = [];
  let cursor: string | undefined;
  do {
    const answer = await call(listSpaceRequestRows, {
      namespace,
      space: space.id,
      status: "pending",
      limit: 100,
      cursor,
    });
    rows.push(...answer.items);
    cursor = answer.next_cursor ?? undefined;
  } while (cursor);
  return rows;
}

async function readWaiting(context: OverviewContext) {
  const { t, timeZone } = context;
  const scope = {
    namespace: context.namespace,
    namespaceId: context.namespaceId,
    viewer: context.userId,
  };
  const clock = new Intl.DateTimeFormat("en-GB", {
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
    timeZone,
  });
  const rows = await walkRequests(context);
  return rows.map((row) => {
    const view = requestView(t, row, scope, context.nowMs);
    // A row names its target beside these words, so they must not repeat it.
    const question =
      view.question && view.question !== view.target.title
        ? view.question
        : view.kind;
    const target = { ...view.target, href: requestPage(row, context) };
    return {
      request: { ...view, question, target },
      waitsOnId: row.waits_on?.id,
      href: page(context, "request", { key: row.key ?? row.id }),
      due: row.due
        ? {
            day: calendarDayInZone(row.due, timeZone),
            time: clock.format(new Date(row.due)),
          }
        : undefined,
    };
  });
}

function atWork(
  task: TaskSummary,
  context: OverviewContext,
): AtWorkNowRecord | undefined {
  const id = task.agent_id ?? task.planner_agent_id;
  const name = task.agent_name ?? task.planner_agent_name;
  if (!id || !name) return undefined;
  const record = {
    id: task.key,
    space: context.space,
    agent: {
      ...agentMark(id, name),
      sponsor: { id: task.person_id, name: task.person },
    },
    age: age(context, task.last_activity_at),
    headline: task.latest_checkpoint?.headline ?? task.title,
  };
  const waitingOn = task.waiting_request?.waits_on ?? undefined;
  switch (task.group) {
    case "waiting_on_people":
      return { ...record, state: "waiting", waitingOn };
    case "to_review":
      return {
        ...record,
        state: "review",
        waitingOn: task.review_request?.waits_on ?? undefined,
      };
    case "failed_or_quiet":
      return { ...record, state: task.state === "failed" ? "failed" : "quiet" };
    case "working":
      return { ...record, state: "working", waitingOn };
    default:
      return undefined;
  }
}

const atWorkCounts = {
  waiting_on_people: "waiting",
  to_review: "review",
  failed_or_quiet: "failed-or-quiet",
  working: "working",
} as const;

async function readTasks(context: OverviewContext) {
  const { items, groups = [] } = await call(listTasks, {
    namespace: context.namespace,
    space: context.space.id,
    limit: 20,
  });
  const live = groups.flatMap(({ group, count, next_cursor }) =>
    group in atWorkCounts
      ? [{ group: group as keyof typeof atWorkCounts, count, next_cursor }]
      : [],
  );
  return {
    records: items.flatMap((task) => atWork(task, context) ?? []),
    counts: Object.fromEntries(
      live.map(({ group, count }) => [atWorkCounts[group], count]),
    ),
    // With more live tasks than these, an agent without one here may have one.
    complete: live.every(({ next_cursor }) => !next_cursor),
  };
}

async function readMembers(context: OverviewContext) {
  const people = await walkMembers(context.namespace, context.space.id, false);
  return people.flatMap(({ person, agents }) =>
    agents.flatMap(({ agent, state, joined_at }) =>
      state === "pending"
        ? []
        : {
            agent: {
              ...agentMark(agent.id, agent.name),
              harness: agent.vendor?.name,
              sponsor: { id: person.id, name: person.name },
            },
            joined: joined_at ? age(context, joined_at) : undefined,
          },
    ),
  );
}

async function readResults(context: OverviewContext) {
  const { namespace, space, webBase } = context;
  const { items } = await call(listNamespaceResults, {
    namespace,
    view: "results",
    space_id: space.id,
    // For me first orders only what this read returns.
    limit: 100,
  });
  return items.flatMap((result): LatestResult | never[] => {
    const [file] = result.files;
    if (!file) return [];
    const delivered = age(context, result.delivered_at);
    return {
      id: result.task.task_id,
      taskKey: result.task.key,
      title: result.task.title,
      href: page(context, "task", { key: result.task.key }),
      space,
      agent: agentMark(result.agent.id, result.agent.name),
      file: {
        name: file.title,
        kind: spaceFileKindLabel(file.kind),
        facts:
          file.size === undefined ? "" : sizeText(context.locale, file.size),
        preview:
          file.kind === "image"
            ? {
                kind: "image",
                src: spaceFileDownloadHref(
                  webBase,
                  { namespace, spaceSlug: space.slug },
                  file.id,
                  file.version,
                ),
              }
            : {
                kind: "cover",
                file: {
                  kind: file.kind === "link" ? "link" : fileNameKind(file.name),
                },
              },
      },
      review: resultState(result),
      waitsOnId: result.waits_on_you ? context.personId : undefined,
      age: delivered.label,
      ageMinutes: delivered.minutes,
      deliveredOn: calendarDayInZone(result.delivered_at, context.timeZone),
    };
  });
}

const changeIds = {
  goal_updates: "goal",
  results: "result",
  answers: "answer",
  knowledge: "knowledge",
  people_and_live_views: "people-and-live-views",
} as const;

async function readSeen({
  namespace,
  space,
}: OverviewContext): Promise<SinceYouLookedCounts> {
  const { by_kind } = await call(getSpaceUnseenCounts, {
    namespace,
    space: space.id,
  });
  return Object.fromEntries(
    Object.entries(changeIds).map(([kind, id]) => [id, by_kind[kind] ?? 0]),
  );
}

async function readActivity(context: OverviewContext) {
  const { items } = await readFeed(
    { namespace: context.namespace, space: context.space.id, kind: [] },
    false,
    false,
  );
  return items.map(({ id, record, lines }) => {
    const actor = lines[0]?.actor;
    const name = actor?.name ?? "";
    return {
      id,
      title: record.title || record.kind,
      note: lines[0]?.text,
      credit: !name
        ? undefined
        : actor?.kind === "agent"
          ? {
              kind: "agent" as const,
              agent: { ...spaceActor(name), harness: actor.vendor?.name },
            }
          : {
              kind: "person" as const,
              person: { name, initial: Array.from(name)[0] ?? "" },
            },
      href:
        record.key && (record.kind === "goal" || record.kind === "task")
          ? page(context, record.kind, { key: record.key })
          : page(context, "space_feed"),
    };
  });
}

async function readPins(context: OverviewContext) {
  const { items } = await call(listSpacePins, {
    namespace: context.namespace,
    space: context.space.id,
    limit: 100,
  });
  return items.flatMap(({ target, version, newer }): PinnedRecord | never[] => {
    const record = {
      id: target.id,
      title: target.name,
      access: "open" as const,
    };
    if (target.kind === "entry")
      return target.path
        ? {
            ...record,
            kind: "entry",
            href: page(context, "knowledge", { path: target.path }),
          }
        : [];
    if (target.kind !== "file" && target.kind !== "link") return [];
    const href = page(context, "file", { path: target.key });
    if (target.kind === "link")
      return {
        ...record,
        kind: "link",
        href,
        source: fileKindName(context.t, "link"),
      };
    return {
      ...record,
      kind: "file",
      href: fileVersionHref(href, version?.number),
      preview: { kind: "cover", file: { kind: fileNameKind(target.name) } },
      version: version
        ? {
            label: `v${String(version.number)}`,
            newer: newer
              ? {
                  label: `v${String(newer)}`,
                  href: fileVersionHref(href, newer),
                }
              : undefined,
          }
        : undefined,
    };
  });
}

const sources = {
  feed: readActivity,
  members: readMembers,
  pins: readPins,
  results: readResults,
  seen: readSeen,
  tasks: readTasks,
  waiting: readWaiting,
} satisfies Record<
  OverviewSource,
  (context: OverviewContext) => Promise<unknown>
>;

export type OverviewAnswers = {
  [Source in OverviewSource]: Awaited<ReturnType<(typeof sources)[Source]>>;
};

export function readOverviewSource(
  source: OverviewSource,
  context: OverviewContext,
) {
  return sources[source](context);
}
