import { z } from "zod";
import { getLocale, getTranslations } from "next-intl/server";
import type { Translate } from "@lorebay/ui/messages";
import { agentName } from "../../agent-name";
import {
  fileTombstoneText,
  type GoneFileClock,
} from "@lorebay/ui/file-tombstone";

import {
  diffGoalTerms,
  type DecisionReview,
  type ReviewEvidence,
} from "../../api/decision-review";

import { getInboxCounts, listInbox } from "../../api/notifications";
import { getGoal, getKnowledge } from "../../api/objects";
import {
  approvedRemovals,
  getInboxNamespaceRequest,
  getInboxRequest,
  listAlsoDecide,
  listInboxRequests,
  listRelayedDecisions,
  listWaitingFirst,
  listWaitingNext,
  requiresInboxHandoff,
  type InboxRequest,
  type RelayedDecisionItem,
  type RelayedDecisionsPage,
} from "../../api/requests";
import { readInboxTask, type TaskDetail } from "../../api/tasks";
import { routePath } from "../../routes";
import { call, WebApiError } from "../../server/caller";
import { getConfig } from "../../server/config";
import { readFrameTimeZone } from "../../server/frame";
import { readSpace } from "../../server/space";
import type { RouteNavigation } from "../../shell/route-navigation";
import { isKnowledgeProposal } from "../../tables/request-notice";
import { fileVersionHref } from "./files-data";
import {
  hasProposalEntryLink,
  readKnowledgeBatch,
  readKnowledgeEntryLinks,
  withKnowledgeEntryLinks,
} from "./knowledge-batch";
import { withUnlisted } from "./knowledge-unlisted";
import { deliverableFiles } from "./task-projection";

const filter = z.string().min(1);
export const inboxFilters = z.object({
  tab: z.enum(["waiting", "all"]),
  resolvedFilter: z.enum(["recent", "relayed"]).optional(),
  space: z.uuidv7().optional(),
  kind: filter.optional(),
  agent: z.uuidv7().optional(),
  order: z.enum(["default", "oldest", "space", "kind"]),
  unread: z.boolean().optional(),
});
export type InboxFilters = z.output<typeof inboxFilters>;

export async function readInboxSpaceFilter(
  namespace: string,
  reference?: string | string[],
) {
  if (reference === undefined) return undefined;
  if (typeof reference !== "string" || !reference) return null;
  try {
    const { id } = await readSpace(namespace, reference);
    const requestedId = z.uuidv7().safeParse(reference).data;
    return requestedId && id !== requestedId.toLowerCase() ? null : id;
  } catch (error) {
    if (error instanceof WebApiError && [403, 404].includes(error.status))
      return null;
    throw error;
  }
}

export const inboxCursor = z.discriminatedUnion("tab", [
  z.object({ tab: z.literal("waiting"), cursor: filter }),
  /** A later page of New for you. */
  z.object({ tab: z.literal("new"), cursor: filter }),
  /** A page of You can also decide. */
  z.object({ tab: z.literal("also"), cursor: filter.optional() }),
  /** A later page of Recorded by agents. */
  z.object({ tab: z.literal("relayed"), cursor: filter }),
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
export type InboxListItem = { row: InboxRequest } | { update: Update };
export type InboxItem = InboxListItem | { relayed: RelayedDecisionItem };

export type InboxData = {
  waiting: Waiting | null;
  items: InboxListItem[];
  /** New for you, read with the Waiting on you tab. */
  newWork?: Update[];
  newWorkTotal?: number;
  newWorkCursor?: string;
  /** Additional You can also decide rows when the first read truncated them. */
  alsoDecide?: Waiting["also_decide"];
  alsoDecideCursor?: string;
  alsoDecideHasMore?: boolean;
  /** Relayed decisions recorded in the viewer's name when view=relayed is active. */
  relayed?: RelayedDecisionsPage | null;
  relayedCursor?: string;
  unread: number;
  readAt: number;
  cursor?: InboxCursor;
  /** IDs of the spaces the reader is a member of at this read. */
  readableSpaces?: string[];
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

function requestTime(row: InboxRequest & { shown_at?: string }) {
  return (
    row.shown_at ??
    row.resolution?.resolved_at ??
    (row.state === "withdrawn" || row.state === "stale"
      ? row.decided_at
      : undefined) ??
    row.asked_at
  );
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
  const size = getConfig().lists.largeRows;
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
  const items: InboxListItem[] = [];
  let r = 0;
  let u = 0;

  while (items.length < size) {
    const row = rows[r];
    // Requests not fetched yet can be newer than the next update, which must wait for them.
    if (!row && requests?.next_cursor) break;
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
          after:
            r < rows.length
              ? (rows[r - 1]?.position ?? requestCursor?.after)
              : (requests.next_cursor ?? undefined),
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

function waitingQuery(namespace: string, filter: InboxFilters, size: number) {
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

async function readNewWork(
  namespace: string,
  namespaceId: string,
  cursor?: string,
) {
  const size = getConfig().lists.largeRows;
  const page = await call(listInbox, {
    namespace,
    new_work: true,
    limit: size,
    cursor,
  });
  if (page.namespace.id !== namespaceId || page.items.length > size)
    invalidProjection();
  return {
    newWork: page.items,
    newWorkTotal: page.total,
    newWorkCursor: page.next_cursor ?? undefined,
  };
}

async function readRelayedPage(
  namespaceId: string,
  filter: InboxFilters,
  cursor?: string,
  allowCursorFallback = false,
): Promise<RelayedDecisionsPage> {
  const size = getConfig().lists.largeRows;
  let page: RelayedDecisionsPage;
  try {
    page = await call(listRelayedDecisions, {
      namespace: namespaceId,
      view: "relayed",
      limit: size,
      space: filter.space,
      agent: filter.agent,
      kind: filter.kind,
      cursor,
    });
  } catch (error) {
    if (
      allowCursorFallback &&
      cursor &&
      error instanceof WebApiError &&
      error.status === 422 &&
      error.code === "validation.failed"
    ) {
      page = await call(listRelayedDecisions, {
        namespace: namespaceId,
        view: "relayed",
        limit: size,
        space: filter.space,
        agent: filter.agent,
        kind: filter.kind,
      });
    } else {
      throw error;
    }
  }
  if (page.items.length > size) invalidProjection();
  return page;
}

export const relayedDecisionRef = z.strictObject({
  id: z.uuidv7(),
  space: z.strictObject({ id: z.uuidv7(), slug: filter }),
  agentId: z.uuidv7(),
});
export type RelayedDecisionRef = z.output<typeof relayedDecisionRef>;

export async function readRelayedDecision(
  namespaceId: string,
  ref: Pick<RelayedDecisionRef, "id"> & Partial<RelayedDecisionRef>,
): Promise<RelayedDecisionItem | undefined> {
  let cursor: string | undefined;
  do {
    const page = await call(listRelayedDecisions, {
      namespace: namespaceId,
      view: "relayed",
      space: ref.space?.id,
      agent: ref.agentId,
      limit: 100,
      cursor,
    });
    const match = page.items.find(
      (item) =>
        item.id === ref.id &&
        (!ref.space || item.space.id === ref.space.id) &&
        (!ref.agentId || item.relay.agent.id === ref.agentId),
    );
    if (match) return match;
    cursor = page.next_cursor ?? undefined;
  } while (cursor);
  return undefined;
}

export async function readInbox(
  namespace: string,
  namespaceId: string,
  filter: InboxFilters,
  relayedCursor?: string,
): Promise<InboxData> {
  const counts = call(getInboxCounts, { namespace });

  if (filter.tab === "all") {
    const [all, count] = await Promise.all([
      readAll(namespace, namespaceId, filter, undefined),
      counts,
    ]);
    return { ...all, waiting: null, unread: count.unread };
  }

  const size = getConfig().lists.largeRows;
  const wantsRelayed = filter.resolvedFilter === "relayed";
  const [waiting, count, finished, relayed] = await Promise.all([
    call(listWaitingFirst, waitingQuery(namespace, filter, size)),
    counts,
    readNewWork(namespace, namespaceId),
    wantsRelayed
      ? readRelayedPage(namespaceId, filter, relayedCursor, true)
      : undefined,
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
    ...finished,
    waiting,
    alsoDecideHasMore: waiting.also_decide_count > waiting.also_decide.length,
    relayed: relayed ?? null,
    relayedCursor: relayed?.next_cursor ?? undefined,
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
  if (cursor.tab === "new")
    return {
      ...(await readNewWork(namespace, namespaceId, cursor.cursor)),
      items: [],
      waiting: null,
      unread: 0,
      readAt: Date.now(),
    };
  if (cursor.tab === "also") {
    const size = getConfig().lists.largeRows;
    const page = await call(listAlsoDecide, {
      ...waitingQuery(namespace, filter, size),
      view: "also_decide",
      cursor: cursor.cursor,
    });
    if (page.items.length > size) invalidProjection();
    return {
      items: [],
      waiting: null,
      alsoDecide: page.items,
      alsoDecideCursor: page.next_cursor ?? undefined,
      alsoDecideHasMore: page.next_cursor !== null,
      unread: 0,
      readAt: Date.parse(page.server_time),
    };
  }
  if (cursor.tab === "relayed") {
    const relayed = await readRelayedPage(namespaceId, filter, cursor.cursor);
    return {
      items: [],
      waiting: null,
      relayed,
      relayedCursor: relayed.next_cursor ?? undefined,
      unread: 0,
      readAt: Date.parse(relayed.server_time),
    };
  }
  if (cursor.tab !== filter.tab) invalidProjection();
  if (cursor.tab === "all")
    return {
      ...(await readAll(namespace, namespaceId, filter, cursor)),
      waiting: null,
      unread: 0,
    };
  const size = getConfig().lists.largeRows;
  const waiting = await call(listWaitingNext, {
    ...waitingQuery(namespace, filter, size),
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

/** The request `?request=` names by ID, which the loaded rows may not hold. */
export async function readLinkedRequest(
  namespace: string,
  address?: string,
  includeTitle = false,
) {
  const request = z.uuidv7().safeParse(address).data;
  if (!request) return;
  return call(getInboxNamespaceRequest, {
    namespace,
    request,
    inbox: includeTitle ? true : undefined,
  }).catch((error: unknown) => {
    if (
      error instanceof WebApiError &&
      (error.code.startsWith("not_found.") || error.code === "access.denied")
    )
      return undefined;
    throw error;
  });
}

export async function readFocusedRequest(
  namespace: string,
  subject: InboxRequestAddress,
  includeTitle = true,
): Promise<InboxRequest> {
  const { id: request, space } = subject;
  const inbox = includeTitle ? true : undefined;
  const row = space
    ? await call(getInboxRequest, {
        namespace,
        space: space.id,
        request,
        inbox,
      })
    : await call(getInboxNamespaceRequest, { namespace, request, inbox });
  if (!("id" in row)) {
    const closed = new WebApiError(
      409,
      `request.already_${row.state}`,
      "problem",
      "This request is no longer open.",
    );
    closed.messageKey = "web.catchUp.inbox.requestClosed";
    throw closed;
  }
  if (row.id !== request || (row.space?.id ?? null) !== (space?.id ?? null))
    invalidProjection();
  return row;
}

export async function readAuthorizedSpace(
  namespace: string,
  space: NonNullable<InboxRequestAddress["space"]>,
) {
  const record = await readSpace(namespace, space.id);
  if (space.id !== record.id) invalidProjection();
  return record;
}

export async function readInboxTarget(namespace: string, row: InboxRequest) {
  if (!row.space) return;
  if (
    row.kind === "proposal" &&
    row.state === "open" &&
    !row.target &&
    row.task
  )
    return {
      kind: "task" as const,
      key: row.task.key,
      title: row.task.title ?? row.task.key,
    };
  if (!row.target) return;
  const { target } = row;
  const scope = { namespace, space: row.space.id };
  if (target.kind === "task" || target.kind === "result") {
    if (row.task?.task_id === target.id && row.task.title)
      return {
        kind: "task" as const,
        key: row.task.key,
        title: row.task.title,
      };
    return;
  }
  if (target.kind === "goal") {
    const record = await call(getGoal, { ...scope, goal: target.id });
    if (record.id !== target.id || record.space.id !== row.space.id)
      invalidProjection();
    return {
      kind: "goal" as const,
      key: record.key,
      title: record.title,
      revision: record.revision,
    };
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

export type RemovedKnowledgeFocus = {
  targets: Readonly<Record<string, { path: string; title: string }>>;
  entries?: Readonly<
    Record<string, { readonly href: string; readonly title: string }>
  >;
};

export async function readRemovedKnowledge(
  namespace: { id: string; slug: string },
  row: InboxRequest,
  navigation: RouteNavigation,
): Promise<RemovedKnowledgeFocus | undefined> {
  const removals = approvedRemovals(row);
  if (!row.space || !row.proposals.length) return;
  const hasLink =
    row.state === "resolved" &&
    isKnowledgeProposal(row) &&
    hasProposalEntryLink(row.words);
  if (!removals.length && !hasLink) return;
  const space = row.space;
  const scope = { namespace: namespace.id, space: space.id };
  const resolved = await Promise.all(
    removals.map(async (proposal) => {
      try {
        const record = await call(getKnowledge, {
          ...scope,
          entry: proposal.target.id,
        });
        if (
          record.id !== proposal.target.id ||
          (record.space && record.space.id !== space.id)
        )
          invalidProjection();
        return [
          proposal.id,
          { path: record.path, title: record.name },
        ] as const;
      } catch (error) {
        if (error instanceof WebApiError && error.code === "not_found.generic")
          return undefined;
        throw error;
      }
    }),
  );
  const entries = hasLink
    ? await readKnowledgeEntryLinks(namespace, space, navigation)
    : undefined;
  return {
    targets: Object.fromEntries(resolved.filter((item) => item !== undefined)),
    ...(entries ? { entries } : {}),
  };
}

export function singleRemovalTarget(
  row: InboxRequest,
  removed: RemovedKnowledgeFocus | undefined,
) {
  if (!removed || row.proposals.length !== 1 || row.target?.kind !== "entry")
    return;
  const [only] = approvedRemovals(row);
  const live = only ? removed.targets[only.id] : undefined;
  return live
    ? {
        kind: "knowledge" as const,
        path: live.path,
        title: live.title,
        history: true,
      }
    : undefined;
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
  t: Translate,
  clock: GoneFileClock,
  reader?: string,
): DecisionReview | undefined {
  const {
    state_changed_agent_id: agentId,
    state_changed_agent_name: bareName,
  } = task;
  const result = task.result;
  if (!agentId || !bareName || !result || task.result_version <= 0) return;
  const fileHref = (fileId: string, version?: number) =>
    fileVersionHref(
      routePath("file", { namespace, space: task.space.slug, path: fileId }),
      version,
    );
  const files = deliverableFiles(result.deliverables, task, {
    fileHref,
    t,
    clock,
  });
  const deliverables = files.flatMap((file, index) => {
    const item = result.deliverables[index];
    if (!item) return [];
    const shortLink = file.href ?? (file.url ? fileHref(file.id) : undefined);
    return [
      {
        id: file.id,
        key: item.key,
        name: file.title,
        kind: file.kind,
        role: item.role ?? ("supporting" as const),
        hidden: [],
        ...(shortLink ? { short_link: shortLink } : {}),
        ...(file.cantOpenNotice
          ? { cant_open_notice: file.cantOpenNotice }
          : {}),
        ...(file.tombstone ? { tombstone: file.tombstone } : {}),
        ...("tombstone_code" in item && item.tombstone_code
          ? { tombstone_code: item.tombstone_code }
          : {}),
        ...("tombstone_values" in item && item.tombstone_values
          ? { tombstone_values: item.tombstone_values }
          : {}),
      },
    ];
  });
  return {
    kind: "result",
    task: {
      agent_active: task.agent_active,
      sponsor_can_rework: task.sponsor_can_rework,
      agent: {
        id: agentId,
        name: agentName(t, bareName, task.state_changed_agent_sponsor, reader),
      },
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
          evidence: item.evidence_tombstone
            ? {
                label: item.evidence_tombstone.name,
                href: null,
                attached: fileTombstoneText(t, item.evidence_tombstone, clock),
              }
            : reviewEvidenceFromText(item.evidence),
          outcomes: item.outcomes.map((outcome) => ({
            pass: outcome.pass,
            by: {
              ...outcome.by,
              name:
                outcome.by.kind === "agent"
                  ? agentName(t, outcome.by.name, outcome.by.sponsor, reader)
                  : outcome.by.name,
            },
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

export async function readInboxReview(
  namespace: { id: string; slug: string },
  row: InboxRequest,
  viewerPersonId?: string,
  navigation?: RouteNavigation,
): Promise<DecisionReview | undefined> {
  const { space, target, words } = row;
  if (!space || row.state !== "open") return;
  if (isKnowledgeProposal(row)) {
    const standing = await readSpace(namespace.id, space.id);
    const review = await withUnlisted(
      namespace.id,
      standing,
      row,
      viewerPersonId,
      await readKnowledgeBatch(namespace.id, standing, row, viewerPersonId, {
        includeHeldEdits: true,
      }),
    );
    return navigation
      ? withKnowledgeEntryLinks(namespace, standing, navigation, review)
      : review;
  }
  if (!target) return;
  const scope = { namespace: namespace.id, space: space.id };
  if (
    words &&
    "headline" in words &&
    (target.kind === "task" || target.kind === "result")
  ) {
    if (row.task?.task_id !== target.id || !row.task.title) return;
    const task = await call(readInboxTask, {
      namespace: namespace.id,
      task: target.id,
      include_outline: true,
      limit: 20,
    });
    if (
      task.task_id !== target.id ||
      task.space.id !== space.id ||
      task.state !== "done" ||
      task.result_version !== words.version
    )
      throw new WebApiError(
        409,
        "task.result_changed",
        "problem",
        "This task result changed. Open the request again.",
      );
    const [t, locale, timeZone] = await Promise.all([
      getTranslations(),
      getLocale(),
      readFrameTimeZone(),
    ]);
    return servedResultReview(
      task,
      namespace.slug,
      t,
      { locale, timeZone, now: Date.now() },
      viewerPersonId,
    );
  }

  if (target.kind === "goal") {
    if (row.kind !== "proposal" || !words || !("proposals" in words)) return;
    const version = target.version;
    const decisions = row.decisions.filter(
      ({ operation }) =>
        operation === "approve_goal" || operation === "decline_goal",
    );
    if (
      decisions.some(
        ({ bound }) => bound.goal !== target.id || bound.version !== version,
      )
    )
      invalidProjection();
    const exact = words.proposals.length === 1 ? words.proposals[0] : undefined;
    const goal = await call(getGoal, { ...scope, goal: target.id });
    if (goal.id !== target.id || goal.space.id !== space.id)
      invalidProjection();
    if (
      goal.state === "proposed" &&
      goal.terms &&
      goal.owner &&
      goal.proposed?.version === version
    )
      return { kind: "goal-terms", terms: goal.terms, owner: goal.owner };
    if (
      goal.state !== "active" ||
      !exact ||
      !("preview" in exact) ||
      !Array.isArray(exact.effects) ||
      exact.id !== goal.id ||
      exact.target.id !== goal.id ||
      exact.base_version !== goal.terms?.version ||
      (exact.preview
        ? exact.goal?.id !== goal.id
        : exact.goal || !exact.difference.some((line) => line.trim()))
    )
      invalidProjection();
    const { asker } = row;
    return {
      kind: "goal",
      change: {
        id: goal.id,
        title: goal.title,
        version,
        termsVersion: exact.base_version,
        rationale: exact.rationale,
        difference: exact.difference,
        fields: diffGoalTerms(goal.terms, exact.goal?.terms),
        effects: exact.effects,
        preview:
          exact.preview && exact.goal
            ? { ...exact.preview, checks: exact.goal.terms.checks }
            : null,
        proposed_by:
          asker.kind === "agent"
            ? {
                agent: {
                  id: asker.id,
                  vendor: asker.vendor,
                  name: agentName(
                    await getTranslations(),
                    asker.name,
                    asker.sponsor,
                    viewerPersonId,
                  ),
                },
                for: asker.sponsor,
                at: row.asked_at,
              }
            : undefined,
        freshSignIn: decisions.some(
          (decision) =>
            decision.operation === "approve_goal" &&
            requiresInboxHandoff(decision),
        ),
      },
    };
  }
}
