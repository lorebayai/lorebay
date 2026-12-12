import { z } from "zod";

import {
  listKnowledgeProposalBatch,
  type DecisionReview,
  type KnowledgeReview,
} from "../../api/decision-review";

import {
  getInboxCounts,
  getInboxUpdate,
  listInbox,
} from "../../api/notifications";
import {
  getGoal,
  getKnowledge,
  getKnowledgeVersion,
  getSpace,
  getTask,
  getTaskReview,
} from "../../api/objects";
import {
  getInboxNamespaceRequest,
  getInboxRequest,
  listInboxRequests,
  listWaitingFirst,
  listWaitingNext,
  type InboxRequest,
} from "../../api/requests";
import { call, WebApiError } from "../../server/caller";

const size = 50;
const filter = z.string().min(1);
export const inboxFilters = z.object({
  tab: z.enum(["waiting", "all"]),
  space: filter.optional(),
  kind: filter.optional(),
  agent: z.uuidv7().optional(),
  order: z.enum(["default", "oldest", "space", "kind"]),
  unread: z.boolean().optional(),
});
export type InboxFilters = z.output<typeof inboxFilters>;

export const inboxCursor = z.discriminatedUnion("tab", [
  z.object({ tab: z.literal("waiting"), cursor: filter }),
  z.object({
    tab: z.literal("all"),
    requests: z
      .object({
        after: filter.optional(),
        asOf: z.iso.datetime({ precision: 3 }),
      })
      .optional(),
    updates: z.object({ after: filter.optional() }).optional(),
  }),
]);
export type InboxCursor = z.output<typeof inboxCursor>;

type Waiting = z.output<typeof listWaitingFirst.answer>;
type Update = z.output<typeof listInbox.answer>["items"][number];
export type UpdateDetail = z.output<typeof getInboxUpdate.answer>;
export type InboxItem = { row: InboxRequest } | { update: Update };

export type InboxData = {
  waiting: Waiting | null;
  items: InboxItem[];
  unread: number;
  readAt: number;
  cursor?: InboxCursor;
};
export type InboxPageData = Omit<InboxData, "waiting"> & {
  waiting: z.output<typeof listWaitingNext.answer> | null;
};

function invalidProjection(): never {
  throw new WebApiError(200, "server.invalid_answer", "invalid_answer");
}

function updateKind(kind: string | undefined) {
  return listInbox.input.shape.kind.safeParse(kind).data;
}

function requestTime(row: InboxRequest) {
  return row.resolution?.resolved_at ?? row.asked_at;
}

function compareInstants(a: string, b: string): number {
  const milliseconds = Date.parse(a) - Date.parse(b);
  if (milliseconds !== 0) return milliseconds;
  const aFraction = /\.(\d+)/u.exec(a)?.[1] ?? "";
  const bFraction = /\.(\d+)/u.exec(b)?.[1] ?? "";
  const precision = Math.max(aFraction.length, bFraction.length);
  const left = aFraction.padEnd(precision, "0");
  const right = bFraction.padEnd(precision, "0");
  return left < right ? -1 : left > right ? 1 : 0;
}

async function readAll(
  namespace: string,
  namespaceId: string,
  { agent, space, kind, unread, order }: InboxFilters,
  cursor: Extract<InboxCursor, { tab: "all" }> | undefined,
) {
  const readAt = Date.now();
  const requestCursor = cursor?.requests;
  const updateCursor = cursor?.updates;
  const query = {
    namespace,
    limit: size,
    space,
    agent,
    order: order === "oldest" ? ("oldest" as const) : ("newest" as const),
  };
  const filter = updateKind(kind);
  const [requests, updates] = await Promise.all([
    !unread && (!filter || filter === "requests") && (!cursor || requestCursor)
      ? call(listInboxRequests, {
          ...query,
          view: "inbox",
          after: requestCursor?.after,
          as_of: requestCursor?.asOf,
        })
      : undefined,
    !cursor || updateCursor
      ? call(listInbox, {
          ...query,
          kind: filter,
          unread: unread || undefined,
          after: updateCursor?.after,
        })
      : undefined,
  ]);

  if (
    (updates &&
      (updates.namespace.id !== namespaceId || updates.items.length > size)) ||
    (requests && requestCursor && requests.as_of !== requestCursor.asOf)
  )
    invalidProjection();

  const rows = requests?.items ?? [];
  const notifications = updates?.items ?? [];
  const items: InboxItem[] = [];
  let r = 0;
  let u = 0;

  while (items.length < size) {
    const row = rows[r];
    const update = notifications[u];
    if (!row && !update) break;

    const comparison =
      row && update ? compareInstants(requestTime(row), update.occurred_at) : 0;
    if (
      row &&
      (!update || (order === "oldest" ? comparison <= 0 : comparison >= 0))
    ) {
      items.push({ row });
      r++;
    } else if (update) {
      items.push({ update });
      u++;
    }
  }

  const nextRequests =
    requests && (r < rows.length || requests.next_cursor)
      ? {
          after: rows[r - 1]?.position ?? requestCursor?.after,
          asOf: requests.as_of,
        }
      : undefined;
  const nextUpdates =
    updates && (u < notifications.length || updates.next_cursor)
      ? { after: notifications[u - 1]?.position ?? updateCursor?.after }
      : undefined;
  const next: InboxCursor | undefined =
    nextRequests || nextUpdates
      ? { tab: "all", requests: nextRequests, updates: nextUpdates }
      : undefined;
  return { items, cursor: next, readAt };
}

function waitingQuery(namespace: string, filter: InboxFilters) {
  return {
    namespace,
    view: "waiting" as const,
    limit: size,
    space: filter.space,
    agent: filter.agent,
    kind: filter.kind,
    order: filter.order === "default" ? undefined : filter.order,
  };
}

function waitingCursor(cursor: string | null): InboxCursor | undefined {
  return cursor ? { tab: "waiting", cursor } : undefined;
}

export async function readInbox(
  namespace: string,
  namespaceId: string,
  filter: InboxFilters,
): Promise<InboxData> {
  const counts = call(getInboxCounts, { namespace });

  if (filter.tab === "all") {
    const [all, count] = await Promise.all([
      readAll(namespace, namespaceId, filter, undefined),
      counts,
    ]);
    return { ...all, waiting: null, unread: count.unread };
  }

  const [waiting, count] = await Promise.all([
    call(listWaitingFirst, waitingQuery(namespace, filter)),
    counts,
  ]);
  if (
    waiting.items.length > size ||
    waiting.items.length > waiting.head.total ||
    waiting.also_decide.length > size ||
    waiting.also_decide.length > waiting.also_decide_count
  )
    invalidProjection();
  return {
    items: [],
    waiting,
    unread: count.unread,
    readAt: Date.parse(waiting.server_time),
    cursor: waitingCursor(waiting.next_cursor),
  };
}

export async function readOlderInbox(
  namespace: string,
  namespaceId: string,
  filter: InboxFilters,
  cursor: InboxCursor,
): Promise<InboxPageData> {
  if (cursor.tab !== filter.tab) invalidProjection();
  if (cursor.tab === "all")
    return {
      ...(await readAll(namespace, namespaceId, filter, cursor)),
      waiting: null,
      unread: 0,
    };
  const waiting = await call(listWaitingNext, {
    ...waitingQuery(namespace, filter),
    cursor: cursor.cursor,
  });
  if (waiting.items.length > size || waiting.items.length > waiting.head.total)
    invalidProjection();
  return {
    items: [],
    waiting,
    unread: 0,
    readAt: Date.parse(waiting.server_time),
    cursor: waitingCursor(waiting.next_cursor),
  };
}

export const requestAddress = z.object({
  id: z.uuidv7(),
  space: z.object({ id: z.uuidv7(), slug: filter }).nullable(),
});
export type InboxRequestAddress = z.output<typeof requestAddress>;

export async function readFocusedRequest(
  namespace: string,
  subject: InboxRequestAddress,
) {
  const { id: request, space } = subject;
  const row = space
    ? await call(getInboxRequest, { namespace, space: space.slug, request })
    : await call(getInboxNamespaceRequest, { namespace, request });
  if (
    row.id !== request ||
    (row.space?.id ?? null) !== (space?.id ?? null) ||
    (row.space?.slug ?? null) !== (space?.slug ?? null)
  )
    invalidProjection();
  return row;
}

export async function readAuthorizedSpace(
  namespace: string,
  space: NonNullable<InboxRequestAddress["space"]>,
) {
  const record = await call(getSpace, { namespace, space: space.slug });
  if (space.id !== record.id || space.slug !== record.slug) invalidProjection();
  return record;
}

export async function readInboxTarget(namespace: string, row: InboxRequest) {
  if (!row.space) return;
  const { target } = row;
  const scope = { namespace, space: row.space.slug };
  if (target.kind === "task" || target.kind === "result") {
    const record = await call(getTask, { ...scope, task: target.id });
    if (record.task_id !== target.id || record.space.id !== row.space.id)
      invalidProjection();
    return { kind: "task" as const, key: record.key, title: record.title };
  }
  if (target.kind === "goal") {
    const record = await call(getGoal, { ...scope, goal: target.id });
    if (record.id !== target.id || record.space.id !== row.space.id)
      invalidProjection();
    return { kind: "goal" as const, key: record.key, title: record.title };
  }
  if (target.kind === "knowledge") {
    if ("proposals" in row.words) return;
    const record = await call(getKnowledge, { ...scope, entry: target.id });
    if (
      record.id !== target.id ||
      (record.space && record.space.id !== row.space.id)
    )
      invalidProjection();
    return {
      kind: "knowledge" as const,
      path: record.path,
      title: record.name,
    };
  }
}

export async function readInboxReview(
  namespace: string,
  row: InboxRequest,
): Promise<DecisionReview | undefined> {
  const { space, target, words } = row;
  if (!space || row.state !== "open") return;
  const scope = { namespace, space: space.slug };
  if (
    "headline" in words &&
    (target.kind === "task" || target.kind === "result")
  ) {
    const task = await call(getTaskReview, { ...scope, task: target.id });
    if (
      task.task_id !== target.id ||
      task.space.id !== space.id ||
      task.result.version !== words.version
    )
      throw new WebApiError(
        409,
        "task.result_changed",
        "problem",
        "This task result changed. Open the request again.",
      );
    return { kind: "result", task };
  }

  if (!("proposals" in words)) return;
  if (target.kind === "goal") {
    const approval = row.decisions.find(
      (decision) => decision.operation === "approve_goal",
    );
    if (approval && approval.bound.goal !== target.id) invalidProjection();
    const version = approval?.bound.version ?? target.version;
    if (typeof version !== "number") invalidProjection();
    const exact = words.proposals.length === 1 ? words.proposals[0] : undefined;
    const change = exact && "fields" in exact ? exact : undefined;
    const goal = await call(getGoal, {
      ...scope,
      goal: target.id,
      v: change ? undefined : version,
    });
    if (goal.id !== target.id || goal.space.id !== space.id)
      invalidProjection();
    if (
      goal.state === "proposed" &&
      goal.terms &&
      goal.owner &&
      goal.terms.version === version
    )
      return { kind: "goal-terms", terms: goal.terms, owner: goal.owner };
    if (
      goal.state === "active" &&
      change &&
      goal.terms?.version === change.version
    )
      return { kind: "goal", change };
    invalidProjection();
  }

  if (target.kind !== "knowledge" || !row.key) return;
  const request = row.key;
  const selected = words.proposals.flatMap((proposal) =>
    "change" in proposal ? [proposal] : [],
  );
  if (!selected.length || selected.length !== words.proposals.length)
    invalidProjection();
  const byId = new Map<string, KnowledgeReview>();
  let cursor: string | undefined;
  const cursors = new Set<string>();
  for (let reads = 0; reads <= selected.length; reads++) {
    const page = await call(listKnowledgeProposalBatch, {
      ...scope,
      batch: request,
      limit: 50,
      cursor,
    });
    for (const group of page.items) {
      for (const proposal of group.proposals) {
        if (proposal.request.id !== row.id || proposal.request.key !== request)
          invalidProjection();
        if (byId.has(proposal.id)) invalidProjection();
        if (selected.some(({ id }) => id === proposal.id))
          byId.set(proposal.id, proposal);
      }
    }
    if (!page.next_cursor || byId.size === selected.length) break;
    if (cursors.has(page.next_cursor)) invalidProjection();
    cursors.add(page.next_cursor);
    cursor = page.next_cursor;
  }

  const proposals = await Promise.all(
    selected.map(async (proposal) => {
      const area = byId.get(proposal.id);
      if (!area || area.change.hash !== proposal.change.hash)
        invalidProjection();
      const reviewed = {
        ...area,
        title: proposal.title,
        placement: proposal.placement,
        effects: proposal.effects,
        change: { ...proposal.change, folder: area.change.folder },
      };
      const content = reviewed.change.entry;
      const contentReadable =
        content === null || typeof content.body === "string";
      if (Array.isArray(reviewed.change.difference))
        return { ...reviewed, complete: contentReadable };
      if (reviewed.written_for === null || !contentReadable)
        return { ...reviewed, complete: false };
      const before = await call(getKnowledgeVersion, {
        ...scope,
        entry: reviewed.entry.id,
        r: reviewed.written_for,
      });
      if (
        before.id !== reviewed.entry.id ||
        (before.space && before.space.id !== space.id)
      )
        invalidProjection();
      return {
        ...reviewed,
        complete: typeof before.body === "string",
        previousBody: typeof before.body === "string" ? before.body : undefined,
      };
    }),
  );
  return { kind: "knowledge", proposals };
}
