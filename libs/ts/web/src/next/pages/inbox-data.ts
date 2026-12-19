import { z } from "zod";

import type { DecisionReview } from "../../api/decision-review";
import type { ReviewEvidence } from "../../api/goal-confirmation";

import { getInboxCounts, listInbox } from "../../api/notifications";
import { listKnowledgeProposals, readKnowledge } from "../../api/knowledge";
import { getGoal, getKnowledge, getSpace, getTask } from "../../api/objects";
import {
  getInboxNamespaceRequest,
  getInboxRequest,
  listInboxRequests,
  listWaitingFirst,
  listWaitingNext,
  type InboxRequest,
} from "../../api/requests";
import { readTask, type TaskDetail } from "../../api/tasks";
import { routePath } from "../../routes";
import { call, WebApiError } from "../../server/caller";
import { collectPages } from "../../server/knowledge";
import { duplicateStoredFileNames } from "./files-data";
import { deliverableFiles } from "./task-projection";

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
  if (!row.target) return;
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
  if (target.kind === "entry") {
    if (row.words && "proposals" in row.words) return;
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

function reviewEvidenceFromText(
  evidence: string | null,
): ReviewEvidence | null {
  if (!evidence) return null;
  const parsed = URL.parse(evidence);
  const href =
    parsed &&
    (parsed.protocol === "http:" || parsed.protocol === "https:") &&
    !parsed.username &&
    !parsed.password
      ? evidence
      : null;
  return { label: evidence, href, attached: null };
}

function servedResultReview(
  task: TaskDetail,
  namespace: string,
): DecisionReview | undefined {
  const {
    state_changed_agent_id: agentId,
    state_changed_agent_name: agentName,
  } = task;
  const result = task.result;
  if (!agentId || !agentName || !result || task.result_version <= 0) return;
  const files = deliverableFiles(result.deliverables, task.files, task, {
    duplicateNames: duplicateStoredFileNames(
      task.files.map((file) =>
        "link" in file
          ? { name: "", link: file.link }
          : { name: `${task.key}/${file.file_name}` },
      ),
    ),
    fileHref: (path) =>
      routePath("file", { namespace, space: task.space.slug, path }),
  });
  const deliverables = files.flatMap((file, index) => {
    const item = result.deliverables[index];
    if (!item) return [];
    const shortLink = file.tombstone
      ? undefined
      : (file.href ??
        routePath("file", {
          namespace,
          space: task.space.slug,
          path: item.key,
        }));
    return [
      {
        id: file.id,
        key: item.key,
        name: file.title,
        kind: file.kind,
        role: item.role ?? ("supporting" as const),
        hidden: [],
        ...(shortLink ? { short_link: shortLink } : {}),
        ...(file.tombstone ? { tombstone: file.tombstone } : {}),
      },
    ];
  });
  return {
    kind: "result",
    task: {
      agent: { id: agentId, name: agentName },
      result: {
        version: task.result_version,
        headline: result.headline ?? "",
        deliverables,
        decisions: result.decisions.map(({ choice, checkpoint }) => ({
          text: choice,
          ...(checkpoint ? { checkpoint } : {}),
        })),
        verified: result.verified.map((item) => ({
          key: item.key,
          what: item.what,
          outcome: item.outcome,
          evidence: reviewEvidenceFromText(item.evidence),
          outcomes: item.outcomes.map((outcome) => ({
            pass: outcome.pass,
            by: outcome.by,
            evidence: reviewEvidenceFromText(outcome.evidence),
            note: outcome.note,
            at: outcome.at,
            independent: outcome.independent,
          })),
          state: item.state,
          ...(item.checkpoint ? { checkpoint: item.checkpoint } : {}),
        })),
        open: result.open.map(({ text, checkpoint }) => ({
          text,
          ...(checkpoint ? { checkpoint } : {}),
        })),
        next: result.next ?? "",
        ...(result.confidence ? { confidence: result.confidence } : {}),
      },
      verified_count: result.verified_count ?? "",
      related_tasks: [],
    },
  };
}

async function readProposalReview(
  namespace: string,
  space: NonNullable<InboxRequest["space"]>,
  row: InboxRequest,
): Promise<DecisionReview | undefined> {
  const scope = { namespace, space: space.slug };
  const groups = await collectPages((cursor) =>
    call(listKnowledgeProposals, {
      ...scope,
      batch: row.id,
      limit: 100,
      cursor,
    }),
  );
  const group = groups.find((item) => item.request?.id === row.id);
  if (!group || !group.proposals.length) return;
  const proposals = await Promise.all(
    group.proposals.map(async (proposal) => {
      const difference = proposal.change.difference;
      const previousBody =
        !Array.isArray(difference) && proposal.written_for !== null
          ? ((
              await call(readKnowledge, {
                ...scope,
                entry: proposal.entry.id,
                r: proposal.written_for,
              })
            ).content ?? undefined)
          : undefined;
      const complete =
        (proposal.change.entry === null ||
          typeof proposal.change.entry.body === "string") &&
        (Array.isArray(difference) ||
          previousBody !== undefined ||
          proposal.written_for === null);
      return {
        ...proposal,
        complete,
        ...(previousBody !== undefined ? { previousBody } : {}),
      };
    }),
  );
  return { kind: "knowledge", proposals };
}

export async function readInboxReview(
  namespace: string,
  row: InboxRequest,
): Promise<DecisionReview | undefined> {
  const { space, target, words } = row;
  if (!space || row.state !== "open") return;
  if (row.kind === "proposal") return readProposalReview(namespace, space, row);
  if (!target) return;
  const scope = { namespace, space: space.slug };
  if (
    words &&
    "headline" in words &&
    (target.kind === "task" || target.kind === "result")
  ) {
    const task = await call(readTask, {
      ...scope,
      task: target.id,
      include_outline: true,
      limit: 20,
    });
    if (
      task.task_id !== target.id ||
      task.space.id !== space.id ||
      task.result_version !== words.version
    )
      throw new WebApiError(
        409,
        "task.result_changed",
        "problem",
        "This task result changed. Open the request again.",
      );
    return servedResultReview(task, namespace);
  }

  if (target.kind === "goal") {
    if (!words || !("proposals" in words)) return;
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
}
