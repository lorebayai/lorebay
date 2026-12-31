import { personInitials } from "@lorebay/ui/person-initials";
import { agentName, feedAgentName } from "../../agent-name";
import type { AgentSpendDay, AgentSpendRecord } from "@lorebay/ui/agent-spend";
import type { AtWorkNowRecord } from "@lorebay/ui/at-work-now";
import type { LatestResult } from "@lorebay/ui/latest-results";
import type {
  KnowledgeHealthCoreCounts,
  KnowledgeHealthDriftCounts,
  KnowledgeHealthEntry,
} from "@lorebay/ui/knowledge-health";
import type { Translate } from "@lorebay/ui/messages";
import type { PinnedRecord } from "@lorebay/ui/pinned";
import type { ReturnedAndFailedRecord } from "@lorebay/ui/returned-and-failed";
import type { SinceYouLookedCounts } from "@lorebay/ui/since-you-looked";
import type { HomeGoal } from "@lorebay/ui/widget-content";
import { formats } from "@lorebay/ui/format";
import { formatLinkReports } from "@lorebay/ui/link-report-format";
import "server-only";

import {
  feedSentenceNamesActor,
  getSpaceUnseenCounts,
  listFeed,
} from "../../api/catch-up";
import { listNamespaceResults } from "../../api/files";
import type { TilePreviewEntry } from "../../api/previews";
import { getAgentSpend, getReturnedFailed } from "../../api/figures";
import {
  getKnowledgeHealth,
  type KnowledgeHealthItem,
} from "../../api/knowledge";
import { listSpaceGoals } from "../../api/objects";
import { listSpacePins } from "../../api/pins";
import { listSpaceRequestRows } from "../../api/requests";
import {
  listTasks,
  readTask,
  type TaskDetail,
  type TaskSummary,
} from "../../api/tasks";
import type { RouteId } from "../../routes";
import { call, WebApiError } from "../../server/caller";
import { readConsistentPages } from "../../server/consistent-pages";
import { countFiveGroupEntries } from "../../server/knowledge-health";
import { walkMembers } from "../../server/people-data";
import { loadTilePreviewMap } from "../../server/preview-grants";
import { basedRouteHref } from "../../shell/route-navigation";
import {
  fileKindName,
  fileNameKind,
  previewsAsImage,
} from "../../views/spaces/tasks/task-page/files-model";
import { changeIds, type OverviewSource } from "../../widgets";
import {
  fileKindLabel,
  fileVersionHref,
  resultState,
  spaceActor,
  spaceFileDownloadHref,
} from "./files-data";
import { kindLabel } from "../../views/catch-up/notifications/inbox/inbox-model";
import { deriveFolderName } from "../../views/spaces/knowledge/library/model";
import { agePast, requestPage } from "./home-data";
import { requestView } from "./inbox-projection";
import { taskAgent } from "./task-projection";
import { isQuietTask } from "./tasks-data";

export type OverviewContext = {
  namespace: string;
  namespaceId: string;
  userId: string;
  personId: string;
  readerPersonId?: string;
  space: { id: string; slug: string; name: string };
  locale: string;
  timeZone: string;
  webBase: string;
  nowMs: number;
  t: Translate;
};

function page(
  {
    namespace,
    space,
    webBase,
  }: Pick<OverviewContext, "namespace" | "space" | "webBase">,
  route: RouteId,
  params?: { key: string } | { path: string },
) {
  const scope = { namespace, space: space.slug, ...params };
  return basedRouteHref(webBase, route, scope) ?? "";
}

function age({ locale, nowMs }: OverviewContext, iso: string) {
  const minutes = agePast(iso, nowMs);
  return { minutes, label: formats(locale).age(minutes) };
}

function agentMark(id: string, name: string) {
  const { letter, tone } = spaceActor(name);
  return { id, name, bareName: name, letter, tone };
}

/** Every page of a list, so no count or list stops at the first. */
async function walk<Item>(
  read: (
    cursor?: string,
  ) => Promise<{ items: Item[]; next_cursor: string | null }>,
) {
  const items: Item[] = [];
  let cursor: string | undefined;
  do {
    const answer = await read(cursor);
    items.push(...answer.items);
    cursor = answer.next_cursor ?? undefined;
  } while (cursor);
  return items;
}

const goalHealthStates = {
  off_track: "off",
  blocked_goal: "blocked",
  at_risk: "risk",
  update_missing: "missing",
  on_track: "on",
  proposed: "proposed",
} as const;

async function readGoals(context: OverviewContext): Promise<HomeGoal[]> {
  const { namespaceId, space } = context;
  // A summary has no due date, so the server's order is the only deadline order.
  const rows = await walk((cursor) =>
    call(listSpaceGoals, {
      namespace: namespaceId,
      space: space.id,
      view: "active",
      order: "deadline",
      limit: 100,
      cursor,
    }),
  );
  return rows.map((item) => ({
    id: item.id,
    key: item.key,
    name: item.title,
    space: space.id,
    owner: item.owner.name,
    ownerId: item.owner.id,
    state:
      item.state === "proposed"
        ? "proposed"
        : item.health.health
          ? goalHealthStates[item.health.health]
          : "unrated",
    reason: item.health.reason,
    passed: item.checks_passed.passed,
    total: item.checks_passed.total,
  }));
}

async function readWaiting(context: OverviewContext) {
  const { t, namespaceId, space, nowMs, timeZone } = context;
  const scope = {
    namespace: context.namespace,
    namespaceId,
    viewer: context.userId,
  };
  const format = formats(context.locale, timeZone);
  const rows = await walk((cursor) =>
    call(listSpaceRequestRows, {
      namespace: namespaceId,
      space: space.id,
      status: "pending",
      limit: 100,
      cursor,
    }),
  );
  return rows.map((row) => {
    const view = requestView(
      t,
      context.locale,
      row,
      scope,
      context.nowMs,
      undefined,
      context.readerPersonId,
      timeZone,
    );
    // A row names its target beside these words, so they must not repeat it.
    const repeatedTarget =
      Boolean(view.target.title) &&
      (!view.question || view.question === view.target.title);
    const fullTitle = view.question || view.target.title;
    const question = repeatedTarget ? kindLabel(t, view.kind) : view.question;
    const target = { ...view.target, href: requestPage(row, context) };
    return {
      request: { ...view, question, fullTitle, target },
      waitsOnId: row.waits_on?.id,
      // The server lists a decision here only for a reader who may take it.
      canDecide: row.decisions.length > 0,
      targetInRow: row.kind === "proposal" && repeatedTarget,
      href: page(context, "request", { key: row.key ?? row.id }),
      // A deadline that has passed is no longer coming.
      due:
        row.due && Date.parse(row.due) > nowMs
          ? {
              day: format.isoDay(row.due),
              time: format.isoTime(row.due),
            }
          : undefined,
    };
  });
}

function atWork(
  task: TaskSummary,
  context: OverviewContext,
): AtWorkNowRecord | undefined {
  const { id, name, harness, sponsor } = taskAgent(task);
  if (!id || !name) return undefined;
  const record = {
    id: task.key,
    space: context.space,
    agent: {
      ...agentMark(id, name),
      harness,
      name: agentName(context.t, name, sponsor, context.readerPersonId),
      sponsor,
    },
    age: age(context, task.last_activity_at),
    headline: task.latest_checkpoint?.headline ?? task.title,
  };
  const waitingOn = task.waiting_request?.waits_on ?? undefined;
  if (task.state === "waiting") {
    return { ...record, state: "waiting", waitingOn };
  }
  if (
    task.state === "done" &&
    task.review === "unreviewed" &&
    task.review_request
  ) {
    return {
      ...record,
      state: "review",
      waitingOn: task.review_request.waits_on ?? undefined,
    };
  }
  if (task.state === "failed") {
    return { ...record, state: "failed" };
  }
  if (isQuietTask(task)) {
    return { ...record, state: "quiet" };
  }
  if (task.state === "working") {
    return { ...record, state: "working", waitingOn };
  }
  return undefined;
}

const atWorkLiveGroups = new Set(["waiting_on_you", "needs_a_look", "working"]);

async function readTasks(context: OverviewContext) {
  const [general, failed] = await Promise.all([
    call(listTasks, {
      namespace: context.namespaceId,
      space: context.space.id,
      limit: 20,
      without_prompt: true,
    }),
    call(listTasks, {
      namespace: context.namespaceId,
      space: context.space.id,
      state: "failed",
      limit: 3,
      without_prompt: true,
    }),
  ]);
  const { items, groups = [] } = general;
  const failedCount =
    failed.groups?.find(({ group }) => group === "needs_a_look")?.count ??
    failed.items.length;
  const failedRecords = failed.items.flatMap(
    (task) => atWork(task, context) ?? [],
  );
  const failedIds = new Set(failedRecords.map(({ id }) => id));
  const records = [
    ...failedRecords,
    ...items.flatMap((task) => {
      const mapped = atWork(task, context);
      return mapped && !failedIds.has(mapped.id) ? [mapped] : [];
    }),
  ];
  const live = groups.filter(({ group }) => atWorkLiveGroups.has(group));
  return {
    records,
    failedCount,
    // With more live tasks than these, an agent without one here may have one.
    complete: live.every(({ next_cursor }) => !next_cursor),
    // Agents in any task, known only when no group has more.
    tasked: groups.every(({ next_cursor }) => !next_cursor)
      ? items.flatMap((task) => [task.agent_id, task.planner_agent_id])
      : undefined,
  };
}

async function readMembers(context: OverviewContext) {
  const people = await walkMembers(
    context.namespaceId,
    context.space.id,
    false,
  );
  return people.flatMap(({ person, agents }) =>
    agents.flatMap(({ agent, state, joined_at }) =>
      state === "pending"
        ? []
        : {
            agent: {
              ...agentMark(agent.id, agent.name),
              name: agentName(
                context.t,
                agent.name,
                person,
                context.readerPersonId,
              ),
              harness: agent.vendor?.name,
              sponsor: { id: person.id, name: person.name },
            },
            joined: joined_at ? age(context, joined_at) : undefined,
          },
    ),
  );
}

type OverviewResultRow = LatestResult & {
  fileName: string;
  fileKindRaw: string;
  fileVersionId?: string;
  tilePreview?: TilePreviewEntry;
  legacyImageSrc?: string;
};

async function readResults(context: OverviewContext) {
  const { namespaceId, space, webBase, timeZone } = context;
  const { items, next_cursor } = await call(listNamespaceResults, {
    namespace: namespaceId,
    view: "results",
    space_id: space.id,
    // For me first orders only what this read returns.
    limit: 100,
  });
  const previews = await loadTilePreviewMap({
    namespaceId,
    items: items.flatMap((result) => {
      const [file] = result.files;
      return file && file.kind !== "link" && file.version_id
        ? [
            {
              spaceId: result.space.id,
              fileId: file.id,
              versionId: file.version_id,
            },
          ]
        : [];
    }),
  });
  const rows = items.flatMap((result): OverviewResultRow | never[] => {
    const [file] = result.files;
    if (!file) return [];
    const reported = result.files.find(
      (item) => (item.link?.reports.length ?? 0) > 0,
    );
    const delivered = age(context, result.delivered_at);
    const isLink = file.kind === "link";
    const legacyImageSrc =
      !previews.previewsReleased &&
      file.kind === "image" &&
      previewsAsImage(file.name)
        ? spaceFileDownloadHref(
            webBase,
            {
              namespace: context.namespaceId,
              spaceSlug: space.slug,
              spaceId: space.id,
            },
            file.id,
            file.version,
          )
        : undefined;
    return {
      id: result.task.task_id,
      taskKey: result.task.key,
      title: result.task.title,
      href: page(context, "task", { key: result.task.key }),
      space,
      agent: {
        ...agentMark(result.agent.id, result.agent.name),
        name: agentName(
          context.t,
          result.agent.name,
          result.agent.sponsor,
          context.readerPersonId,
        ),
        harness: result.agent.vendor?.name,
      },
      file: {
        name: file.title,
        kind: fileKindLabel(context.t, file.kind),
        facts:
          file.size === undefined
            ? ""
            : formats(context.locale).size(file.size),
        preview: legacyImageSrc
          ? {
              kind: "image",
              src: legacyImageSrc,
            }
          : {
              kind: "cover",
              file: {
                kind: isLink ? "link" : fileNameKind(file.name),
              },
            },
      },
      fileName: file.name,
      fileKindRaw: file.kind,
      fileVersionId: file.version_id,
      tilePreview:
        !isLink && file.version_id
          ? previews.entries[file.version_id]
          : undefined,
      legacyImageSrc,
      review: resultState(result),
      waitsOnId: result.waits_on_you ? context.personId : undefined,
      age: delivered.label,
      ageMinutes: delivered.minutes,
      deliveredOn: formats(context.locale, timeZone).isoDay(
        result.delivered_at,
      ),
      cantOpenNotice: reported?.link
        ? formatLinkReports(
            context.t,
            formats(context.locale, timeZone),
            reported.link.reports,
          )
        : undefined,
    };
  });
  return {
    rows,
    previewsReleased: previews.previewsReleased,
    complete: !next_cursor,
  };
}

async function readSeen({
  namespaceId,
  space,
}: OverviewContext): Promise<SinceYouLookedCounts> {
  const { by_kind } = await call(getSpaceUnseenCounts, {
    namespace: namespaceId,
    space: space.id,
  });
  return Object.fromEntries(
    Object.entries(changeIds).map(([kind, id]) => [id, by_kind[kind] ?? 0]),
  );
}

const recordKindKeys: Readonly<Record<string, Parameters<Translate>[0]>> = {
  goal: "web.pageServer.overview.recordGoal",
  task: "web.pageServer.overview.recordTask",
  knowledge: "web.pageServer.overview.recordKnowledge",
  request: "web.pageServer.overview.recordRequest",
  space: "web.pageServer.overview.recordSpace",
  person: "web.pageServer.overview.recordPerson",
  agent: "web.pageServer.overview.recordAgent",
};

async function readActivity(context: OverviewContext) {
  const { items } = await call(listFeed, {
    namespace: context.namespaceId,
    space: context.space.id,
    kind: [],
    // The most rows any size draws.
    limit: 8,
  });
  return items.map(({ id, record, lines }) => {
    const line = lines[0];
    const actor = line?.actor;
    const name = actor?.name ?? "";
    const kindKey = recordKindKeys[record.kind];
    return {
      id,
      title: record.title || (kindKey ? context.t(kindKey) : record.kind),
      note: lines[0]?.text,
      credit:
        !name || (line && feedSentenceNamesActor(line))
          ? undefined
          : actor?.kind === "agent"
            ? {
                kind: "agent" as const,
                agent: {
                  ...spaceActor(name),
                  name: feedAgentName(
                    context.t,
                    line?.kind ?? "",
                    name,
                    actor.sponsor,
                    context.readerPersonId,
                  ),
                  harness: actor.vendor?.name,
                },
              }
            : {
                kind: "person" as const,
                person: { name, initial: personInitials(name, 1) },
              },
      href:
        record.key && (record.kind === "goal" || record.kind === "task")
          ? page(context, record.kind, { key: record.key })
          : page(context, "space_feed"),
    };
  });
}

export async function readPins(
  context: Pick<
    OverviewContext,
    "namespace" | "namespaceId" | "space" | "webBase" | "t" | "readerPersonId"
  >,
  kinds?: readonly string[],
) {
  const allItems = await walk((cursor) =>
    call(listSpacePins, {
      namespace: context.namespaceId,
      space: context.space.id,
      limit: 100,
      cursor,
    }),
  );
  const items = kinds
    ? allItems.filter(({ target }) => kinds.includes(target.kind))
    : allItems;
  const liveTargets = items.filter(({ target }) => target.kind === "live_view");
  const liveViews = new Map<string, TaskDetail>();
  // Bound concurrent reads so one large space doesn't flood task endpoints.
  for (let start = 0; start < liveTargets.length; start += 4) {
    const batch = liveTargets.slice(start, start + 4);
    const entries = await Promise.all(
      batch.map(async ({ target }) => {
        try {
          const task = await call(readTask, {
            namespace: context.namespaceId,
            space: context.space.id,
            task: target.id,
          });
          return [target.id, task] as const;
        } catch (error) {
          if (error instanceof WebApiError && error.status === 401) throw error;
          return undefined;
        }
      }),
    );
    for (const entry of entries) {
      if (entry) liveViews.set(entry[0], entry[1]);
    }
  }
  type Pin = PinnedRecord & {
    hiddenBefore: number;
    pinnedBy: string;
    pinnedVersion?: number;
  };
  const pins: Pin[] = [];
  for (const item of items) {
    const { target, version, newer } = item;
    const record = {
      id: target.id,
      title: target.name,
      access: "open" as const,
      hiddenBefore: Math.max(0, item.place - 1 - pins.length),
      pinnedBy: item.pinned_by.name,
    };
    if (target.kind === "entry") {
      if (target.path)
        pins.push({
          ...record,
          kind: "entry",
          href: page(context, "knowledge", { path: target.path }),
        });
      continue;
    }
    if (target.kind === "live_view") {
      const task = liveViews.get(target.id);
      if (!task) continue;
      const agent = taskAgent(task);
      pins.push({
        ...record,
        kind: "live-view",
        href: page(context, "task_live", { key: target.key }),
        state: isQuietTask(task) ? "quiet" : task.state,
        by:
          agent.id && agent.name
            ? {
                kind: "agent",
                ...agentMark(agent.id, agent.name),
                name: agentName(
                  context.t,
                  agent.name,
                  agent.sponsor,
                  context.readerPersonId,
                ),
              }
            : { kind: "person", name: task.person },
        summary: task.latest_checkpoint?.headline ?? task.state_reason ?? "",
      });
      continue;
    }
    if (target.kind !== "file" && target.kind !== "link") continue;
    const href = page(context, "file", { path: target.id });
    if (target.kind === "link") {
      pins.push({
        ...record,
        kind: "link",
        href,
        source: fileKindName(context.t, "link"),
      });
      continue;
    }
    pins.push({
      ...record,
      kind: "file",
      pinnedVersion: version?.number,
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
    });
  }
  return pins;
}

const sources = {
  feed: readActivity,
  goals: readGoals,
  knowledgeHealth: readKnowledgeHealthSource,
  members: readMembers,
  pins: readPins,
  results: readResults,
  returned: readReturned,
  seen: readSeen,
  spend: readSpend,
  tasks: readTasks,
  waiting: readWaiting,
} satisfies Record<
  OverviewSource,
  (context: OverviewContext) => Promise<unknown>
>;

type OverviewKnowledgeHealth = {
  counts: KnowledgeHealthCoreCounts;
  driftCounts?: KnowledgeHealthDriftCounts;
  entries: KnowledgeHealthEntry[];
  totalFlagged?: number;
};

const coreFlagPriority = ["broken_link", "review_date_passed"] as const;

type CoreHealthFlag = (typeof coreFlagPriority)[number];

const healthFlagRank: Readonly<Record<CoreHealthFlag, number>> = {
  broken_link: 0,
  review_date_passed: 1,
};

function highestCoreFlag(item: KnowledgeHealthItem) {
  for (const code of coreFlagPriority) {
    const found = item.flags.find((flag) => flag.flag === code);
    if (found) return found;
  }
  return undefined;
}

function compareHealthItems(a: KnowledgeHealthItem, b: KnowledgeHealthItem) {
  const flagA = highestCoreFlag(a);
  const flagB = highestCoreFlag(b);
  const rankA =
    flagA && flagA.flag in healthFlagRank
      ? healthFlagRank[flagA.flag as CoreHealthFlag]
      : 9;
  const rankB =
    flagB && flagB.flag in healthFlagRank
      ? healthFlagRank[flagB.flag as CoreHealthFlag]
      : 9;
  if (rankA !== rankB) return rankA - rankB;
  if (flagA?.flag === "review_date_passed") {
    if (a.review_date && b.review_date) {
      if (a.review_date < b.review_date) return -1;
      if (a.review_date > b.review_date) return 1;
    } else if (a.review_date) return -1;
    else if (b.review_date) return 1;
  }
  if (a.agent_reads.reads !== b.agent_reads.reads)
    return b.agent_reads.reads - a.agent_reads.reads;
  if (a.id < b.id) return -1;
  if (a.id > b.id) return 1;
  return 0;
}

async function readKnowledgeHealthSource(
  context: OverviewContext,
): Promise<OverviewKnowledgeHealth> {
  const first = await call(getKnowledgeHealth, {
    namespace: context.namespaceId,
    space: context.space.id,
    limit: 100,
  });
  const counts: KnowledgeHealthCoreCounts = {
    brokenLinks: first.counts.broken_link,
    reviewDatesPassed: first.counts.review_date_passed,
  };
  const drift: KnowledgeHealthDriftCounts = {
    ...(first.counts.changed_since_marked_up_to_date !== undefined
      ? {
          changedSinceMarkedUpToDate:
            first.counts.changed_since_marked_up_to_date,
        }
      : {}),
    ...(first.counts.orphaned !== undefined
      ? { orphaned: first.counts.orphaned }
      : {}),
    ...(first.counts.unused !== undefined
      ? { unused: first.counts.unused }
      : {}),
  };
  const driftCounts = Object.keys(drift).length > 0 ? drift : undefined;
  // Exclude change_waiting-only entries so totalFlagged matches /knowledge/health.
  const totalFlagged =
    first.next_cursor === null
      ? countFiveGroupEntries(first.items)
      : first.counts.change_waiting === 0
        ? first.flagged
        : undefined;
  const coreTotal = counts.brokenLinks + counts.reviewDatesPassed;
  if (coreTotal === 0) {
    return { counts, driftCounts, entries: [], totalFlagged };
  }

  const byId = new Map<string, KnowledgeHealthItem>();
  if (first.next_cursor === null) {
    for (const item of first.items) {
      if (highestCoreFlag(item) && !byId.has(item.id)) byId.set(item.id, item);
    }
  } else {
    const collectFlag = async (flag: CoreHealthFlag, stopAt?: number) => {
      const seenCursors = new Set<string>();
      let cursor: string | undefined;
      do {
        const answer = await call(getKnowledgeHealth, {
          namespace: context.namespaceId,
          space: context.space.id,
          flag,
          limit: 100,
          cursor,
        });
        for (const item of answer.items) {
          if (!byId.has(item.id)) byId.set(item.id, item);
        }
        if (stopAt !== undefined && byId.size >= stopAt) break;
        const next = answer.next_cursor ?? undefined;
        if (!next || seenCursors.has(next)) break;
        seenCursors.add(next);
        cursor = next;
      } while (cursor);
    };

    if (first.counts.broken_link > 0) await collectFlag("broken_link", 3);
    // Walk all overdue pages so the true longest-past review date wins.
    if (byId.size < 3 && first.counts.review_date_passed > 0)
      await collectFlag("review_date_passed");
  }

  const folderNames = new Map(
    first.folders.map((folder) => [folder.path, folder.name]),
  );
  const utcFormat = formats(context.locale, "UTC");
  const displayPath = (item: KnowledgeHealthItem) => {
    const segments = item.path.split("/").slice(0, -1).filter(Boolean);
    const labels = segments.map((segment, index) =>
      index === 0
        ? (folderNames.get(segment) ?? deriveFolderName(segment))
        : deriveFolderName(segment),
    );
    return [...labels, item.name].join(" \u203a ");
  };

  const entries = [...byId.values()]
    .sort(compareHealthItems)
    .slice(0, 3)
    .flatMap((item): KnowledgeHealthEntry[] => {
      const flag = highestCoreFlag(item);
      if (!flag) return [];
      const base = {
        id: item.id,
        name: item.name,
        path: displayPath(item),
        reads: item.agent_reads.reads,
        href: page(context, "knowledge", { path: item.path }),
      };
      if (flag.flag === "broken_link") {
        return [{ ...base, flag: "broken", linkCount: flag.count ?? 0 }];
      }
      return [
        {
          ...base,
          flag: "review-passed",
          reviewDate: item.review_date ?? undefined,
          reviewSince: item.review_date
            ? utcFormat.monthDay(item.review_date)
            : undefined,
        },
      ];
    });

  return { counts, driftCounts, entries, totalFlagged };
}

async function readReturned({ namespaceId, space, t }: OverviewContext) {
  const result = await readConsistentPages(
    (cursor) =>
      call(getReturnedFailed, {
        namespace: namespaceId,
        space_id: space.id,
        cursor,
      }),
    (a, b) => a.version === b.version,
  );
  if (result === null)
    throw new Error("Returned and failed changed during both reads");
  return result.items.map<ReturnedAndFailedRecord>(
    ({ refs, points, reasons }) => {
      const kinds = (point: (typeof points)[number]) => ({
        checksFailed: point.checks_failed,
        resultsReturned: point.results_returned,
        resultsDeclined: point.results_declined,
        tasksFailed: point.tasks_failed,
      });
      const previous = kinds(points[0]);
      const current = kinds(points[1]);
      const total = (period: typeof current) =>
        Object.values(period).reduce((sum, count) => sum + count, 0);
      return {
        id: refs[0]?.id ?? "unfiled",
        goal: refs[0]?.name,
        spaceId: space.id,
        previous: total(previous),
        current: total(current),
        previousKinds: previous,
        currentKinds: current,
        reasons: reasons.map(({ code, count }) =>
          t("web.pageServer.overview.returnedReason", { code, count }),
        ),
      };
    },
  );
}

const knownBases = new Set(["metered", "estimated", "subscription_share"]);

type OverviewSpendRecord = AgentSpendRecord & { sponsorId: string };

async function readSpend(ctx: OverviewContext): Promise<{
  days: AgentSpendDay[];
  records: OverviewSpendRecord[];
}> {
  const result = await readConsistentPages(
    (cursor) =>
      call(getAgentSpend, {
        namespace: ctx.namespaceId,
        space_id: ctx.space.id,
        cursor,
      }),
    (a, b) =>
      a.window.start === b.window.start &&
      a.window.time_zone === b.window.time_zone,
  );
  if (result === null)
    throw new Error("Agent spend window changed during both reads");
  const sample = result.items.find((item) => item.points.length > 0);
  if (!sample) return { days: [], records: [] };
  const format = formats(ctx.locale, result.first.window.time_zone);
  const days = sample.points.map(({ start }) => ({
    id: format.isoDay(start),
    label: format.monthDay(start),
  }));
  const lastDay = days.at(-1)?.id ?? "";
  const dayMs = (id: string) => Date.parse(`${id}T00:00:00Z`);
  const label = (iso: string) => {
    const old = (dayMs(lastDay) - dayMs(format.isoDay(iso))) / 86_400_000 >= 7;
    return format.dateTime(iso, {
      ...(old
        ? { month: "short" as const, day: "numeric" as const }
        : { weekday: "short" as const }),
      hour: "numeric",
      minute: "2-digit",
    });
  };
  const records = result.items.map((item): OverviewSpendRecord => {
    const [ref] = item.refs;
    const key = item.unit.toLowerCase();
    const unit = key === "usd" ? undefined : item.unit;
    const minutes = agePast(item.latest.as_of, ctx.nowMs);
    const age = format.age(minutes);
    const base = {
      id: `${ref.id}:${key}`,
      agentId: ref.id,
      unit,
      asOf: item.latest.as_of,
      spaceId: ctx.space.id,
      sponsorId: item.sponsor.id,
      agent: {
        ...spaceActor(ref.name),
        name: agentName(ctx.t, ref.name, item.sponsor, ctx.readerPersonId),
      },
      dailyAmounts: Object.fromEntries(
        item.points.slice(0, -1).map((p) => [format.isoDay(p.start), p.amount]),
      ),
      incompleteDayIds: item.points
        .filter((p) => p.incomplete)
        .map((p) => format.isoDay(p.start)),
      knownIntervals: item.intervals.map((interval, i) => {
        const fromDayId = format.isoDay(interval.from);
        const toMs = Date.parse(interval.to);
        const endId = Number.isFinite(toMs)
          ? format.isoDay(toMs - 1)
          : format.isoDay(interval.to);
        return {
          id: `${interval.from}-${interval.to}-${String(i)}`,
          amount: interval.amount,
          from: { dayId: fromDayId, label: label(interval.from) },
          to: {
            dayId: endId < fromDayId ? fromDayId : endId,
            label: label(interval.to),
          },
        };
      }),
    };
    if (item.reporting) {
      const only =
        item.total.bases.length === 1 ? item.total.bases[0] : undefined;
      return {
        ...base,
        reportAgeMinutes: minutes,
        todayAmount: item.points.at(-1)?.amount ?? 0,
        report: {
          kind: "reported",
          amountPeriod: "cumulative",
          amount: item.total.amount,
          unit,
          age,
          basis:
            only && knownBases.has(only)
              ? (only as "metered" | "estimated" | "subscription_share")
              : "mixed",
          goal: item.latest.goal.name,
        },
      };
    }
    return {
      ...base,
      report: {
        kind: "stopped",
        lastReported: format.monthDay(item.latest.as_of),
        age,
      },
      lastReportedDayId: format.isoDay(item.latest.as_of),
    };
  });
  return { days, records };
}

export type OverviewAnswers = {
  [Source in OverviewSource]: Awaited<ReturnType<(typeof sources)[Source]>>;
};

export function readOverviewSource(
  source: OverviewSource,
  context: OverviewContext,
) {
  return sources[source](context);
}
