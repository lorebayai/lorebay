import type { Translate } from "@lorebay/ui/messages";
import "server-only";

import type { ConnectedToolRecord } from "@lorebay/ui/connected-tools";

import type { ListedAgent } from "../../api/agents";
import { listAgents } from "../../api/agents";
import type { FeedCard } from "../../api/catch-up";
import { getDoneLately, type DoneLatelyFigure } from "../../api/figures";
import { listNamespaceResults, type LatestResultAnswer } from "../../api/files";
import { getUnseenCounts } from "../../api/catch-up";
import { listInbox } from "../../api/notifications";
import { listWaitingFirst, type InboxRequest } from "../../api/requests";
import { isReleased } from "../../capabilities";
import { call } from "../../server/caller";
import { endSessionOnRefusal } from "../../server/session";
import { routePath } from "../../routes";
import type {
  HomeFeedRow,
  HomeSecondaryData,
  ResultCard,
} from "../../views/home/home-page/secondary";
import type { HomeTool } from "../../views/home/home-page/widget-order";
import type { Request } from "../../views/spaces/requests/request";
import {
  ageText,
  requestHref,
  spaceOnlyTarget,
} from "../../views/spaces/requests/request";
import type { Activity } from "../../views/catch-up/notifications/inbox/activity";
import type {
  HomeAgent,
  HomeChange,
  HomeContributor,
} from "../../views/home/home-page/model";
import { homeWidgets, type HomeSource, changeKinds } from "../../widgets";
import { agentRow } from "./agents-data";
import { readFeed } from "./feed-data";
import { requestView } from "./inbox-projection";
import { listUpdateActivity } from "../../views/catch-up/notifications/inbox/activity";

const minuteMs = 60_000;

export type HomeSpaceRef = { id: string; slug: string; name: string };

export type HomeContext = {
  namespace: string;
  namespaceId: string;
  userId: string;
  personId: string;
  spaces: readonly HomeSpaceRef[];
  released: ReadonlySet<string>;
  timeZone: string;
  webBase: string;
  nowMs: number;
  t: Translate;
  /** Done lately counts every goal, not only the reader's. */
  allGoals?: boolean;
};

// What Home's orders, filters, chart and links read, so a projection can't leave one out.
type ProjectedAgent = HomeAgent &
  Required<
    Pick<HomeAgent, "connection" | "recentActivity" | "spaceIds" | "vendor">
  >;
type ProjectedResult = ResultCard &
  Required<Pick<ResultCard, "deliveredOn" | "reviewer">>;
type ProjectedRow = HomeFeedRow &
  Required<Pick<Activity, "href" | "space" | "unread">>;

export type HomeReads = {
  queue: Request[];
  agents: HomeAgent[];
  contributors: Record<string, HomeContributor>;
  changes: HomeChange[];
  widgets: HomeSecondaryData;
  failed: HomeSource[];
};

/** Every source this server serves: Edit layout previews and adds widgets not yet on Home. */
export function homeSources(released: ReadonlySet<string>): Set<HomeSource> {
  return new Set(
    Object.values(homeWidgets).flatMap(({ source, surface }) =>
      source && released.has(surface) ? [source] : [],
    ),
  );
}

function dayIn(timeZone: string, at: number): string {
  return new Intl.DateTimeFormat("en-CA", { timeZone }).format(at);
}

function emptyData(context: HomeContext): HomeSecondaryData {
  const date = dayIn(context.timeZone, context.nowMs);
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

function agePast(iso: string, nowMs: number): number {
  return Math.max(0, Math.floor((nowMs - Date.parse(iso)) / minuteMs));
}

// A row with no task or goal opens in its space, which shows the request there.
function requestPage(row: InboxRequest, context: HomeContext) {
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
    row,
    {
      namespace: context.namespace,
      namespaceId: context.namespaceId,
      viewer: context.userId,
    },
    context.nowMs,
  );
  const href = requestPage(row, context);
  const target = view.target.spaceOnly
    ? spaceOnlyTarget(
        context.t,
        view.target.spaceId,
        row.asker.name ?? "",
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
          name: row.asker.name,
          harness: row.asker.vendor?.name,
        }
      : {
          kind: "person" as const,
          id: row.asker.id,
          name: row.asker.name ?? "",
        };
  return {
    id: row.id,
    requestId: row.id,
    proposer,
    space: { id: row.space.id, name: row.space.name },
    waitingOn,
    changeCount: words.proposals.length,
    entryTitles: words.proposals.flatMap((proposal) =>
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
    namespace: context.namespace,
    view: "waiting",
    limit: 100,
  });
  const queue = answer.items.map((row) => waitingRequest(row, context));
  const batches = [
    ...answer.items.map((row, index) =>
      knowledgeBatch(row, queue[index] as Request, {
        id: context.personId,
        name: "You",
      }),
    ),
    ...answer.also_decide.map(
      (row) =>
        row.waits_on &&
        knowledgeBatch(row, waitingRequest(row, context), row.waits_on),
    ),
  ].flatMap((batch) => (batch ? [batch] : []));
  // The queue puts the most pressing first, so an agent links to its first request.
  const asked = new Map<string, string>();
  for (const row of answer.items)
    if (row.asker.kind === "agent" && !asked.has(row.asker.id))
      asked.set(row.asker.id, row.id);
  return { queue, batches, asked };
}

async function readChanges(context: HomeContext): Promise<HomeChange[]> {
  const { bars } = await call(getUnseenCounts, {
    namespace: context.namespace,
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

const requestKinds: Partial<Record<string, Activity["kind"]>> = {
  question: "Question",
  approval: "Approval",
  proposal: "Review",
  result: "Review",
};

// A request card names its kind only in the line that opened it.
function requestKind(card: FeedCard) {
  const opened = card.lines
    .map(({ text }) => /^request opened: (\w+)/u.exec(text))
    .find(Boolean);
  return requestKinds[opened?.[1] ?? ""];
}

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
    by: actor?.kind === "agent" ? actor.name : undefined,
    byId: actor?.kind === "agent" ? actor.id : undefined,
    byHarness: actor?.kind === "agent" ? actor.vendor?.name : undefined,
    actor: actor?.kind === "person" ? actor.name : undefined,
    note: line?.text ?? "",
    kind:
      card.record.kind === "request"
        ? requestKind(card)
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
    { namespace: context.namespace, kind: [] },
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
  Quiet: "Quiet",
  Working: "Working",
  Idle: "Idle",
} as const;

const tints = { "tint-1": 1, "tint-2": 2, "tint-3": 3 } as const;

function homeAgent(item: ListedAgent, context: HomeContext) {
  const { record } = agentRow(item, {
    nowMs: context.nowMs,
    timeZone: context.timeZone,
    viewerId: context.personId,
    namespaceSlug: context.namespace,
    webBase: context.webBase,
  });
  const tint = tints[record.tone as keyof typeof tints];
  const space = record.task?.spaceId ?? item.spaces[0]?.id;
  const agent: ProjectedAgent = {
    id: item.id,
    name: item.name,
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
      update: record.line,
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
  const day = new Intl.DateTimeFormat("en-US", {
    month: "short",
    day: "numeric",
    timeZone: context.timeZone,
  });
  const date = (iso: string | null) =>
    iso ? day.format(new Date(iso)) : undefined;
  return item.sign_ins.map((signIn) => ({
    id: signIn.id,
    name: signIn.tool.name,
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
  const { items } = await call(listAgents, {
    namespace: context.namespace,
    limit: 100,
  });
  const agents = items.map((item) => homeAgent(item, context));
  return {
    agents: agents.filter(({ space }) => space),
    tools: oneRowPerSignIn(
      items.flatMap((item, index) =>
        agentTools(item, agents[index] as HomeAgent, context),
      ),
    ),
    contributors: Object.fromEntries(
      agents.flatMap(({ id, name, harness, tint }) => {
        const entry = { name, harness, tint };
        // Latest results passes only its agent's name.
        return [
          [id, entry],
          [name, entry],
        ] as const;
      }),
    ),
  };
}

const covers: Record<string, ResultCard["cover"]> = {
  slides: "slide",
  spreadsheet: "grid",
  csv: "grid",
};

const reviews: Record<string, ResultCard["state"]> = {
  accepted: "accepted",
  changes_requested: "returned",
  declined: "declined",
};

function resultCard(
  result: LatestResultAnswer,
  context: HomeContext,
): ProjectedResult | undefined {
  const [file] = result.files;
  if (!file) return undefined;
  const scope = { namespace: context.namespace, space: result.space.slug };
  const path = routePath("task", { ...scope, key: result.task.key });
  const minutes = agePast(result.delivered_at, context.nowMs);
  return {
    id: result.task.task_id,
    title: result.task.title,
    agent: result.agent.name,
    spaceId: result.space.id,
    href: new URL(path.slice(1), context.webBase.replace(/\/?$/u, "/")).href,
    cover: covers[file.kind] ?? "page",
    state: result.to_review
      ? "to-review"
      : (reviews[result.review] ?? "delivered"),
    ageMinutes: minutes,
    age: ageText(context.t, minutes),
    reviewer: result.waits_on_you,
    deliveredOn: dayIn(context.timeZone, Date.parse(result.delivered_at)),
    file: file.title,
    version: file.version ? `v${String(file.version)}` : undefined,
  };
}

async function readResults(context: HomeContext) {
  const { items } = await call(listNamespaceResults, {
    namespace: context.namespace,
    view: "results",
    // The 30-day chart counts what this read returns.
    limit: 100,
  });
  return items.flatMap((item) => resultCard(item, context) ?? []);
}

function doneWeeks(
  figure: DoneLatelyFigure,
): HomeSecondaryData["done"]["weeks"] {
  const zone = figure.window.time_zone;
  const day = new Intl.DateTimeFormat("en-CA", { timeZone: zone });
  return figure.items.flatMap(({ refs, points }) => {
    const space = refs[0];
    return space
      ? points.map((point) => ({
          spaceId: space.id,
          weekOf: day.format(new Date(point.start)),
          goalsAchieved: 0,
          resultsAccepted: point.accepted,
        }))
      : [];
  });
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
    endSessionOnRefusal(error, address);
    return { ok: false };
  }
}

/** Reads each needed source once; a failed one marks only its own widgets. */
export async function readHome(
  address: string,
  context: HomeContext,
  sources: ReadonlySet<HomeSource>,
): Promise<HomeReads> {
  const [waiting, seen, activity, agents, results, done] = await Promise.all([
    attempt(address, sources.has("waiting"), () => readWaiting(context)),
    attempt(address, sources.has("seen"), () => readChanges(context)),
    attempt(address, sources.has("feed"), () => readActivity(context)),
    attempt(address, sources.has("agents"), () => readAgents(context)),
    attempt(address, sources.has("results"), () => readResults(context)),
    attempt(address, sources.has("done"), () =>
      call(getDoneLately, {
        namespace: context.namespace,
        goals: context.allGoals ? "all" : undefined,
      }),
    ),
  ]);
  const data = emptyData(context);
  const outcomes = { waiting, seen, feed: activity, agents, results, done };
  const queue = (waiting.ok && waiting.value?.queue) || [];
  return {
    queue,
    agents: ((agents.ok && agents.value?.agents) || []).map((agent) => ({
      ...agent,
      requestId:
        agent.state === "Waiting" && waiting.ok
          ? waiting.value?.asked.get(agent.id)
          : undefined,
    })),
    contributors: (agents.ok && agents.value?.contributors) || {},
    changes: (seen.ok && seen.value) || [],
    widgets: {
      ...data,
      galleryRequests: queue,
      knowledge: {
        ...data.knowledge,
        batches: (waiting.ok && waiting.value?.batches) || [],
      },
      feed: (activity.ok && activity.value) || [],
      tools: (agents.ok && agents.value?.tools) || [],
      latestResults: (results.ok && results.value) || [],
      done:
        done.ok && done.value
          ? { ...data.done, weeks: doneWeeks(done.value) }
          : data.done,
    },
    failed: (Object.keys(outcomes) as HomeSource[]).filter(
      (source) => !outcomes[source].ok,
    ),
  };
}

export async function readPersonalUpdates(context: HomeContext) {
  const { items } = await call(listInbox, {
    namespace: context.namespace,
    limit: 20,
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
