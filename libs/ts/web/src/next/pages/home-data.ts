import { agentName } from "../../agent-name";
import type { Translate } from "@lorebay/ui/messages";
import "server-only";

import { host } from "@host";
import type { ConnectedToolRecord } from "@lorebay/ui/connected-tools";
import { formats } from "@lorebay/ui/format";
import { formatLinkReports } from "@lorebay/ui/link-report-format";
import { unstable_rethrow } from "next/navigation";

import type { ListedAgent } from "../../api/agents";
import { listAgents } from "../../api/agents";
import { getDoneLately, type DoneLatelyFigure } from "../../api/figures";
import {
  getFileStorage,
  getFileTrimStatus,
  listNamespaceResults,
  type LatestResultAnswer,
} from "../../api/files";
import type { TilePreviewEntry } from "../../api/previews";
import {
  feedRequestKind,
  getUnseenCounts,
  type FeedCard,
} from "../../api/catch-up";
import { listInbox } from "../../api/notifications";
import { waitingProposals } from "./inbox-projection";
import { listWaitingFirst, type InboxRequest } from "../../api/requests";
import { isReleased } from "../../capabilities";
import { call, WebApiError } from "../../server/caller";
import { getConfig } from "../../server/config";
import { readAllSpaces } from "../../server/frame";
import { loadTilePreviewMap } from "../../server/preview-grants";
import { endSessionOnRefusal } from "../../server/session";
import { routePath } from "../../routes";
import type { PageNamespace } from "../../server/namespace";
import {
  oauthToolLabel,
  reportedToolNameDetail,
} from "../../shell/oauth-tool-words";
import type {
  HomeFeedRow,
  HomeSecondaryData,
  ResultCard,
} from "../../views/home/home-page/secondary";
import type { HomeTool } from "../../views/home/home-page/widget-order";
import type { Request } from "../../views/spaces/requests/request";
import {
  requestHref,
  spaceOnlyTarget,
} from "../../views/spaces/requests/request";
import type { Activity } from "../../views/catch-up/notifications/inbox/activity";
import type { HomeAgent, HomeChange } from "../../views/home/home-page/model";
import { type HomeSource, changeKinds } from "../../widgets";
import { agentRow, emptyAgentPageFacts, taskTitleKey } from "./agents-data";
import { readAgentTasks } from "./agents-enrichment";
import { readFeed } from "./feed-data";
import { resultState, spaceFileDownloadHref } from "./files-data";
import { previewsAsImage } from "../../views/spaces/tasks/task-page/files-model";
import { requestView } from "./inbox-projection";
import { listUpdateActivity } from "../../views/catch-up/notifications/inbox/activity";

const minuteMs = 60_000;

export type HomeContext = {
  namespace: string;
  namespaceId: string;
  userId: string;
  personId: string;
  readerPersonId?: string;
  released: ReadonlySet<string>;
  timeZone: string;
  webBase: string;
  nowMs: number;
  t: Translate;
  locale: string;
  /** Done lately counts every goal, not only the reader's. */
  allGoals?: boolean;
  storageSpaces?: ReadonlySet<string>;
};

// What Home's orders, filters, chart and links read, so a projection can't leave one out.
type ProjectedAgent = HomeAgent &
  Required<
    Pick<HomeAgent, "connection" | "recentActivity" | "spaceIds" | "vendor">
  >;
type ProjectedResult = ResultCard &
  Required<Pick<ResultCard, "deliveredOn" | "reviewer">> & {
    fileName: string;
    fileKindRaw: string;
    fileSize: string;
    fileVersionId?: string;
    tilePreview?: TilePreviewEntry;
  };
type ProjectedRow = HomeFeedRow &
  Required<Pick<Activity, "href" | "space" | "unread">>;

export function homeContext({
  namespace,
  ...read
}: Pick<
  HomeContext,
  | "userId"
  | "released"
  | "timeZone"
  | "t"
  | "locale"
  | "allGoals"
  | "storageSpaces"
> & {
  namespace: Pick<PageNamespace, "id" | "slug" | "person_id">;
}): HomeContext {
  return {
    ...read,
    namespace: namespace.slug,
    namespaceId: namespace.id,
    personId: namespace.person_id ?? read.userId,
    readerPersonId: namespace.person_id,
    webBase: host.bases.web,
    nowMs: Date.now(),
  };
}

/** Home's data before any source has answered. */
export function emptyData(context: HomeContext): HomeSecondaryData {
  const date = formats(context.locale, context.timeZone).isoDay(context.nowMs);
  return {
    today: date,
    asOf: context.nowMs,
    allGoals: [],
    galleryRequests: [],
    latestResults: [],
    askedByYou: [],
    feed: [],
    live: [],
    spend: [],
    done: { today: date, weeks: [], goals: [] },
    accepted: [],
    knowledge: { reader: { id: context.personId }, batches: [] },
    pinned: { pins: [] },
    tools: [],
    inaccessible: [],
  };
}

export function agePast(iso: string, nowMs: number): number {
  return Math.max(0, Math.floor((nowMs - Date.parse(iso)) / minuteMs));
}

// A row with no task or goal opens in its space, which shows the request there.
export function requestPage(
  row: InboxRequest,
  context: Pick<HomeContext, "namespace" | "webBase">,
) {
  if (!row.space) return undefined;
  const scope = { namespace: context.namespace, space: row.space.slug };
  const key = row.target?.key;
  const path =
    key && row.target?.kind === "goal"
      ? routePath("goal", { ...scope, key })
      : row.task
        ? routePath("task", { ...scope, key: row.task.key })
        : routePath("space", scope);
  return new URL(path.slice(1), context.webBase.replace(/\/?$/u, "/")).href;
}

function waitingRequest(row: InboxRequest, context: HomeContext): Request {
  const view = requestView(
    context.t,
    context.locale,
    row,
    {
      namespace: context.namespace,
      namespaceId: context.namespaceId,
      viewer: context.userId,
    },
    context.nowMs,
    undefined,
    context.readerPersonId,
    context.timeZone,
  );
  const href = requestPage(row, context);
  const target = view.target.spaceOnly
    ? spaceOnlyTarget(
        context.t,
        view.target.spaceId,
        view.askerLabel ?? view.asker,
        view.kind,
      )
    : view.target;
  return { ...view, target: { ...target, href } };
}

function knowledgeBatch(
  row: InboxRequest,
  request: Request,
  waitingOn: { id: string; name: string },
): HomeSecondaryData["knowledge"]["batches"][number] | undefined {
  const words = row.words;
  if (!words || !("proposals" in words) || !row.space) return undefined;
  if (row.target?.kind === "goal") return undefined;
  const proposer =
    row.asker.kind === "agent"
      ? {
          kind: "agent" as const,
          id: row.asker.id,
          name: request.askerLabel ?? request.asker,
          bareName: row.asker.name,
          harness: row.asker.vendor?.name,
        }
      : {
          kind: "person" as const,
          id: row.asker.id,
          name: row.asker.name ?? "",
        };
  const remaining = waitingProposals(row);
  const changeCount =
    row.proposals.length > 0 ? remaining.length : words.proposals.length;
  if (changeCount === 0) return undefined;
  const remainingIds =
    row.proposals.length > 0
      ? new Set(
          remaining.flatMap((proposal) =>
            typeof proposal === "object" &&
            proposal !== null &&
            "id" in proposal &&
            typeof proposal.id === "string"
              ? [proposal.id]
              : [],
          ),
        )
      : undefined;
  return {
    id: row.id,
    requestId: row.id,
    proposer,
    space: { id: row.space.id, name: row.space.name },
    waitingOn,
    changeCount,
    entryTitles: words.proposals.flatMap((proposal) =>
      (!remainingIds || ("id" in proposal && remainingIds.has(proposal.id))) &&
      "target" in proposal &&
      typeof proposal.target === "object" &&
      "key" in proposal.target
        ? [proposal.target.key]
        : [],
    ),
    age: request.age,
    ageMinutes: request.minutes,
    canReview: waitingOn.id === row.waits_on?.id,
    href: requestHref(request),
  };
}

async function readWaiting(context: HomeContext) {
  const answer = await call(listWaitingFirst, {
    namespace: context.namespaceId,
    view: "waiting",
    limit: 100,
  });
  const queue = answer.items.map((row) => waitingRequest(row, context));
  const batches = [
    ...answer.items.map((row, index) =>
      knowledgeBatch(row, queue[index] as Request, {
        id: context.personId,
        name: "",
      }),
    ),
    ...answer.also_decide.map(
      (row) =>
        row.waits_on &&
        knowledgeBatch(row, waitingRequest(row, context), row.waits_on),
    ),
  ].flatMap((batch) => (batch ? [batch] : []));
  // The queue puts the most pressing first, so an agent links to its first request.
  const asked: Record<string, string> = {};
  for (const row of answer.items)
    if (row.asker.kind === "agent") asked[row.asker.id] ??= row.id;
  return { queue, total: answer.head.total, batches, asked };
}

async function readChanges(context: HomeContext): Promise<HomeChange[]> {
  const { bars } = await call(getUnseenCounts, {
    namespace: context.namespaceId,
    bars: 8,
  });
  return bars.map(({ space, by_kind }) => ({
    space,
    parts: changeKinds.map((kind) => by_kind[kind] ?? 0),
  }));
}

const feedKinds: Partial<Record<string, Pick<Activity, "group" | "kind">>> = {
  goal: { kind: "Goal", group: "Goals" },
  task: { kind: "Task", group: "Results and tasks" },
  knowledge: { kind: "Knowledge", group: "Results and tasks" },
  request: { group: "Requests" },
  space: { kind: "Space", group: "People and spaces" },
  person: { group: "People and spaces" },
  agent: { group: "People and spaces" },
};

function feedRow(
  card: FeedCard,
  unread: boolean,
  context: HomeContext,
): ProjectedRow {
  const line = card.lines[0];
  const actor = line?.actor;
  const scope = { namespace: context.namespace, space: card.space.slug };
  const key = card.record.key;
  const path =
    key && (card.record.kind === "goal" || card.record.kind === "task")
      ? routePath(card.record.kind, { ...scope, key })
      : routePath("space_feed", scope);
  return {
    id: card.id,
    object: card.record.title,
    title: card.record.title,
    by:
      actor?.kind === "agent"
        ? agentName(
            context.t,
            actor.name,
            actor.sponsor,
            context.readerPersonId,
          )
        : undefined,
    byId: actor?.kind === "agent" ? actor.id : undefined,
    byBareName: actor?.kind === "agent" ? actor.name : undefined,
    byHarness: actor?.kind === "agent" ? actor.vendor?.name : undefined,
    actor: actor?.kind === "person" ? actor.name : undefined,
    note: line?.text ?? "",
    kind:
      card.record.kind === "request"
        ? feedRequestKind(card.lines.find((line) => line.request)?.request)
        : feedKinds[card.record.kind]?.kind,
    group: feedKinds[card.record.kind]?.group,
    space: card.space.id,
    minutes: agePast(card.newest_at, context.nowMs),
    unread,
    href: new URL(path.slice(1), context.webBase.replace(/\/?$/u, "/")).href,
  };
}

async function readActivity(context: HomeContext) {
  const seen = isReleased("seen_state", context.released);
  const data = await readFeed(
    { namespace: context.namespaceId, kind: [] },
    seen,
    false,
  );
  const unseen = seen ? data.items : [];
  const earlier = data.earlier?.items ?? [];
  return [
    ...unseen.map((card) => feedRow(card, true, context)),
    ...(seen ? earlier : data.items).map((card) =>
      feedRow(card, false, context),
    ),
  ];
}

const agentStates = {
  "Waiting on you": "Waiting",
  "Waiting on another person": "Waiting",
  Failed: "Failed",
  Quiet: "Quiet",
  "Blocked by a task": "Working",
  Working: "Working",
  Idle: "Idle",
} as const;

const tints = { "tint-1": 1, "tint-2": 2, "tint-3": 3 } as const;

function homeAgent(
  item: ListedAgent,
  context: HomeContext,
  tasks: {
    taskTitles: Record<string, string>;
    taskHeadlines: Record<string, string>;
  },
) {
  const { record } = agentRow(item, {
    nowMs: context.nowMs,
    viewerId: context.personId,
    namespaceSlug: context.namespace,
    webBase: context.webBase,
    facts: { ...emptyAgentPageFacts(), taskTitles: tasks.taskTitles },
  });
  const tint = tints[record.tone as keyof typeof tints];
  const space = record.task?.spaceId ?? item.spaces[0]?.id;
  const headline = item.current_task
    ? tasks.taskHeadlines[
        taskTitleKey(item.current_task.space.id, item.current_task.key)
      ]
    : undefined;
  const nameLooksLikeId = /^[0-9a-f]{32}$/iu.test(
    item.name.replace(/^urn:uuid:/iu, "").replace(/[-{}]/gu, ""),
  );
  const href = routePath("agent", {
    name:
      item.sponsor === context.personId && !nameLooksLikeId
        ? item.name
        : item.id,
  });
  const agent: ProjectedAgent = {
    id: item.id,
    name: item.name,
    href,
    space: space ?? "",
    spaceIds: [
      ...new Set([
        ...item.spaces.map(({ id }) => id),
        ...(space ? [space] : []),
      ]),
    ],
    harness: record.harness,
    tint,
    state: agentStates[record.status],
    task: record.task && {
      title: record.task.title,
      update: headline ?? "",
      step: 0,
      total: 0,
    },
    vendor: record.vendor,
    connection: item.connection,
    recentActivity: Date.parse(
      item.last_write_at ?? item.last_task_at ?? item.joined_at,
    ),
  };
  return agent;
}

function agentTools(
  item: ListedAgent,
  agent: HomeAgent,
  context: HomeContext,
): ConnectedToolRecord[] {
  const { monthDay } = formats(context.locale, context.timeZone);
  const date = (iso: string | null) => (iso ? monthDay(iso) : undefined);
  return item.sign_ins.map((signIn) => ({
    id: signIn.id,
    name: oauthToolLabel(signIn.tool, context.t),
    note: signIn.tool.reported_name
      ? reportedToolNameDetail(signIn.tool.reported_name, context.t)
      : undefined,
    agent: {
      id: agent.id,
      name: agent.name,
      harness: agent.harness,
      tint: agent.tint,
    },
    spaceIds: item.spaces.map(({ id }) => id),
    status: { state: signIn.state },
    firstUsed: date(signIn.first_used_at),
    lastUsed: date(signIn.last_used_at),
  }));
}

// A sign-in two agents use is listed under each of them.
function oneRowPerSignIn(records: readonly HomeTool[]): HomeTool[] {
  const rows = new Map<string, HomeTool>();
  for (const record of records) {
    const first = rows.get(record.id);
    rows.set(
      record.id,
      first
        ? {
            ...first,
            spaceIds: [...new Set([...first.spaceIds, ...record.spaceIds])],
            alsoUsedBy: [...(first.alsoUsedBy ?? []), record.agent],
          }
        : record,
    );
  }
  return [...rows.values()];
}

async function readAgents(context: HomeContext) {
  const byId = new Map<string, ListedAgent>();
  let cursor: string | undefined;
  do {
    const page = await call(listAgents, {
      namespace: context.namespaceId,
      limit: 100,
      sort: "name",
      cursor,
    });
    for (const item of page.items) {
      if (!byId.has(item.id)) byId.set(item.id, item);
    }
    cursor = page.next_cursor ?? undefined;
  } while (cursor !== undefined);
  const items = [...byId.values()];
  const tasks = await readAgentTasks(context.namespaceId, items);
  const agents = items.map((item) => homeAgent(item, context, tasks));
  return {
    agents: agents.filter(({ space }, index) => {
      const item = items[index];
      return (
        space || (item?.disconnected === null && item.private_spaces === 0)
      );
    }),
    tools: oneRowPerSignIn(
      items.flatMap((item, index) =>
        agentTools(item, agents[index] as HomeAgent, context),
      ),
    ),
    contributors: Object.fromEntries(
      agents.map(({ id, name, href, harness, tint }) => [
        id,
        { name, href, harness, tint },
      ]),
    ),
  };
}

const covers: Record<string, ResultCard["cover"]> = {
  slides: "slide",
  spreadsheet: "grid",
  csv: "grid",
};

function resultCard(
  result: LatestResultAnswer,
  context: HomeContext,
  tilePreview?: TilePreviewEntry,
): ProjectedResult | undefined {
  const [file] = result.files;
  if (!file) return undefined;
  const reported = result.files.find(
    (item) => (item.link?.reports.length ?? 0) > 0,
  );
  const scope = { namespace: context.namespace, space: result.space.slug };
  const path = routePath("task", { ...scope, key: result.task.key });
  const minutes = agePast(result.delivered_at, context.nowMs);
  return {
    id: result.task.task_id,
    title: result.task.title,
    agent: agentName(
      context.t,
      result.agent.name,
      result.agent.sponsor,
      context.readerPersonId,
    ),
    agentId: result.agent.id,
    agentBareName: result.agent.name,
    harness: result.agent.vendor?.name,
    spaceId: result.space.id,
    href: new URL(path.slice(1), context.webBase.replace(/\/?$/u, "/")).href,
    cover: covers[file.kind] ?? "page",
    preview:
      file.kind === "image" && previewsAsImage(file.name)
        ? {
            kind: "image",
            src: spaceFileDownloadHref(
              context.webBase,
              {
                namespace: context.namespaceId,
                spaceSlug: result.space.slug,
                spaceId: result.space.id,
              },
              file.id,
              file.version,
            ),
          }
        : undefined,
    state: resultState(result),
    ageMinutes: minutes,
    age: formats(context.locale).age(minutes),
    reviewer: result.waits_on_you,
    deliveredOn: formats(context.locale, context.timeZone).isoDay(
      result.delivered_at,
    ),
    file: file.title,
    fileName: file.name,
    fileKindRaw: file.kind,
    fileSize:
      file.size === undefined ? "" : formats(context.locale).size(file.size),
    fileVersionId: file.version_id,
    tilePreview,
    version: file.version ? `v${String(file.version)}` : undefined,
    cantOpenNotice: reported?.link
      ? formatLinkReports(
          context.t,
          formats(context.locale, context.timeZone),
          reported.link.reports,
        )
      : undefined,
  };
}

async function readResults(context: HomeContext) {
  const { items } = await call(listNamespaceResults, {
    namespace: context.namespaceId,
    view: "results",
    // The 30-day chart counts what this read returns.
    limit: 100,
  });
  const previews = await loadTilePreviewMap({
    namespaceId: context.namespaceId,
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
  return {
    previewsReleased: previews.previewsReleased,
    rows: items.flatMap((item) => {
      const [file] = item.files;
      const entry =
        file && file.kind !== "link" && file.version_id
          ? previews.entries[file.version_id]
          : undefined;
      return resultCard(item, context, entry) ?? [];
    }),
  };
}

function doneWeeks(
  figure: DoneLatelyFigure,
  locale: string,
): HomeSecondaryData["done"]["weeks"] {
  const zone = figure.window.time_zone;
  const { isoDay } = formats(locale, zone);
  return figure.items.flatMap(({ refs, points }) => {
    const space = refs[0];
    return space
      ? points.map((point) => ({
          spaceId: space.id,
          weekOf: isoDay(point.start),
          resultsAccepted: point.accepted,
        }))
      : [];
  });
}

async function readDone(context: HomeContext) {
  const figure = await call(getDoneLately, {
    namespace: context.namespaceId,
    goals: context.allGoals ? "all" : undefined,
  });
  return doneWeeks(figure, context.locale);
}

export type HomeStorageRead = Awaited<ReturnType<typeof readStorage>>[number];

async function readStorage(context: HomeContext) {
  const [active, archived] = await Promise.all([
    readAllSpaces(context.namespaceId),
    readAllSpaces(context.namespaceId, "archived"),
  ]);
  const spaces = [...active, ...archived].filter(
    ({ id }) => !context.storageSpaces || context.storageSpaces.has(id),
  );
  const trimReleased = isReleased("trim", context.released);
  const result = [];
  const batch = getConfig().lists.spacesAtOnce;
  for (let from = 0; from < spaces.length; from += batch) {
    const rows = await Promise.all(
      spaces.slice(from, from + batch).map(async (space) => {
        const target = { namespace: context.namespaceId, space: space.id };
        try {
          const canTrim =
            trimReleased &&
            (space.role === "owner" ||
              (space.role === "admin" && !space.archived_at));
          const status = canTrim
            ? await call(getFileTrimStatus, target).catch((error: unknown) => {
                if (
                  error instanceof WebApiError &&
                  [403, 404, 409].includes(error.status)
                )
                  return undefined;
                throw error;
              })
            : undefined;
          const storage = await call(getFileStorage, target);
          return { id: space.id, name: space.name, storage, trim: status };
        } catch (error) {
          if (error instanceof WebApiError && [403, 404].includes(error.status))
            return undefined;
          throw error;
        }
      }),
    );
    result.push(...rows.flatMap((row) => (row ? [row] : [])));
  }
  return result;
}

const sources = {
  agents: readAgents,
  done: readDone,
  feed: readActivity,
  results: readResults,
  seen: readChanges,
  storage: readStorage,
  waiting: readWaiting,
} satisfies Record<HomeSource, (context: HomeContext) => Promise<unknown>>;

export type HomeAnswers = {
  [Source in HomeSource]: Awaited<ReturnType<(typeof sources)[Source]>>;
};

export function readHomeSource(source: HomeSource, context: HomeContext) {
  return sources[source](context);
}

type Outcome<T> = { ok: true; value: T } | { ok: false };

export async function attempt<T>(
  address: string,
  needed: boolean,
  read: () => Promise<T>,
): Promise<Outcome<T | undefined>> {
  if (!needed) return { ok: true, value: undefined };
  try {
    return { ok: true, value: await read() };
  } catch (error) {
    unstable_rethrow(error);
    endSessionOnRefusal(error, address);
    return { ok: false };
  }
}

export async function readPersonalUpdates(context: HomeContext) {
  const { items } = await call(listInbox, {
    namespace: context.namespace,
    limit: getConfig().lists.rows,
  });
  return items.map((update) => {
    const activity = listUpdateActivity(update, context.nowMs);
    return {
      id: update.id,
      title: activity.object ?? activity.text ?? activity.note,
      detail: activity.note,
    };
  });
}

/** Reads the lost-access moment update for a personal landing page when `?notice=lost` is present. */
export async function readLostAccessNotice(
  address: string,
  namespace: Pick<PageNamespace, "slug" | "kind">,
  released: ReadonlySet<string>,
): Promise<{ message?: string } | undefined> {
  if (namespace.kind !== "personal") return undefined;
  const query = new URL(address, host.bases.web).searchParams;
  if (!query.getAll("notice").includes("lost")) return undefined;
  const lostId = query.get("org") ?? query.get("lost");
  if (!lostId || !isReleased("inbox", released)) return {};
  try {
    const { items } = await call(listInbox, {
      namespace: namespace.slug,
      kind: "people_and_spaces",
      limit: 20,
    });
    const match = items.find((item) => item.org?.id === lostId);
    const text = match?.text.trim();
    return { message: text || undefined };
  } catch (error) {
    unstable_rethrow(error);
    endSessionOnRefusal(error, address);
    return {};
  }
}
