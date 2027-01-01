import "server-only";

import { host } from "@host";
import { z } from "zod";
import { getLocale, getTranslations } from "next-intl/server";
import { cookies } from "next/headers";

import { getProfile } from "../../api/accounts";
import type { Endpoint } from "../../api/endpoint";
import type { NavMode } from "../../host";
import {
  goalConfirmation,
  goalConfirmationPreview,
  type GoalConfirmation,
} from "../../api/goal-confirmation";
import {
  requestWrites,
  targetWrites,
  type InboxWriteResult,
} from "../../api/inbox-decisions";
import { getInboxUpdate, markInboxRead } from "../../api/notifications";
import { currentProposalNotMe } from "../../api/proposal-decision";
import {
  inboxKnowledgeProposals,
  notMe,
  requiresInboxHandoff,
  type InboxRequestDetail,
  type NotMe,
  type RelayedDecisionItem,
} from "../../api/requests";
import { readKnowledge, withdrawKnowledgeProposal } from "../../api/knowledge";
import { getGoal, getKnowledge, getTask } from "../../api/objects";
import { getNamespace } from "../../api/namespaces";
import { writesClosed, type WritesClosed } from "../../api/space-settings";
import { isReleased } from "../../capabilities";
import { routePath } from "../../routes";
import { visibleModeEntries } from "../../routes/page-navigation";
import { readPageRoutes } from "../../server/page-routes";
import {
  requestAddress as currentAddress,
  webAddress,
} from "../../server/address";
import { call, WebApiError, type WebApiFieldError } from "../../server/caller";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import { readAllSpaces, readFrameTimeZone } from "../../server/frame";
import { freshChallengeCookie } from "../../server/fresh-challenge";
import { inboxNavigation } from "../../server/gate";
import { endSessionOnRefusal, requireViewer } from "../../server/session";
import { filled, slotContext } from "../../slots";
import type { ActionResult } from "../../shell/action-result";
import {
  allowedRouteHref,
  routeIsVisible,
  type RouteNavigation,
} from "../../shell/route-navigation";
import { answerAction } from "./answer-action";
import { proposalReversalTarget } from "./proposal-reversal";
import {
  inboxCursor,
  inboxFilters,
  readAuthorizedSpace,
  readFocusedRequest,
  readInbox,
  readInboxTarget,
  readInboxReview,
  readRelayedDecision,
  readRemovedKnowledge,
  relayedDecisionRef,
  singleRemovalTarget,
  readOlderInbox,
  requestAddress,
  type InboxCursor,
  type InboxFilters,
  type InboxRequestAddress,
} from "../pages/inbox-data";
import { staleDecisionText } from "../pages/request-projection";

const scopeSchema = z.object({
  namespace: z.string().min(1),
  namespaceId: z.uuidv7(),
  viewer: z.string().min(1),
});
export type InboxScope = z.output<typeof scopeSchema>;

const focusSchema = z.union([
  z.strictObject({ request: requestAddress }),
  z.strictObject({ update: z.string().min(1) }),
  z.strictObject({ relayed: relayedDecisionRef }),
]);
export type InboxFocus = z.output<typeof focusSchema>;

const fields = z.strictObject({
  option: z.string().optional(),
  text: z.string().optional(),
  reason: z.string().optional(),
  revision: z.int().positive().optional(),
  requestVersion: z.int().positive().optional(),
  tag: z.enum(["incomplete", "needs_evidence", "has_errors"]).optional(),
  of: z.string().min(1).optional(),
  ofKey: z
    .string()
    .regex(/^T-[1-9][0-9]*$/u)
    .optional(),
  duplicate_of: z.uuidv7().optional(),
  duplicateKey: z
    .string()
    .regex(/^K-[1-9][0-9]*$/u)
    .optional(),
  answer: z.string().optional(),
  to: z.uuidv7().optional(),
  by: z.iso.datetime({ precision: 3 }).optional(),
  timeZone: z.string().min(1).optional(),
});
const operationSchema = z.enum([
  "answer_request",
  "approve_request",
  "decline_request",
  "accept_task",
  "return_task",
  "decline_task",
  "approve_knowledge",
  "decline_knowledge",
  "dismiss_knowledge",
  "approve_goal",
  "confirm_goal",
  "not_yet_goal",
  "accept_goal",
  "decline_goal",
  "answer_goal",
  "ack_goal",
  "hand_off_request",
  "reassign_request",
  "ack_request",
  "ok_agent",
  "decline_agent",
]);
const goalIntent = z.strictObject({
  request: requestAddress.extend({
    space: requestAddress.shape.space.unwrap(),
  }),
  goal: z.uuidv7(),
  revision: z.int().positive(),
});

const intentSchema = z.discriminatedUnion("kind", [
  goalIntent.extend({ kind: z.literal("goal-preview") }),
  goalIntent.extend({
    kind: z.literal("goal-confirm"),
    preview: goalConfirmation,
  }),
  z.strictObject({
    kind: z.literal("decision"),
    request: requestAddress,
    targetId: z.string().min(1),
    operation: operationSchema,
    bound: z.record(z.string(), z.unknown()),
    fields,
    undo: z.boolean().optional(),
    held: z.uuidv7().optional(),
    deadline: z.string().min(1).optional(),
  }),
  z.strictObject({
    kind: z.literal("mark"),
    body: z.union([
      z.strictObject({ update: z.string().min(1), read: z.boolean() }),
      z.strictObject({ through: z.string().min(1) }),
      z.strictObject({ task: z.string().min(1) }),
    ]),
  }),
  z.strictObject({
    kind: z.literal("not-me"),
    source: focusSchema,
    space: requestAddress.shape.space,
    target: notMe,
    proposalId: z.uuidv7().optional(),
    phase: z.enum(["preview", "confirm", "hold", "undo"]),
    held: z.uuidv7().optional(),
    preview: z.array(z.unknown()).optional(),
  }),
]);
export type InboxIntent = z.output<typeof intentSchema>;

export type InboxReceipt =
  | { kind: "write"; value: InboxWriteResult }
  | { kind: "preview"; items: unknown[] }
  | { kind: "preview-changed"; items?: unknown[] }
  | { kind: "goal-preview"; preview: GoalConfirmation }
  | { kind: "goal-changed" };

function localError(
  status: number,
  code: string,
  detail: string,
  messageKey?: NonNullable<WebApiError["messageKey"]>,
): WebApiError {
  const error = new WebApiError(status, code, "problem", detail);
  error.messageKey = messageKey;
  return error;
}

async function alreadyDecided(
  row: Extract<InboxRequestDetail, { state: "resolved" }>,
  reader?: string,
): Promise<never> {
  const [t, locale, timeZone] = await Promise.all([
    getTranslations(),
    getLocale(),
    readFrameTimeZone(),
  ]);
  const detail = staleDecisionText(t, row, {
    locale,
    timeZone,
    now: Date.now(),
    reader,
  });
  if (!detail) changed();
  throw localError(409, "request.already_decided", detail);
}

function changed(): never {
  throw localError(
    409,
    "request.version_changed",
    "This decision changed. Open the request again.",
    "web.catchUp.inbox.decisionChanged",
  );
}

function invalidTaskDecline(
  detail: string,
  messageKey: NonNullable<WebApiError["messageKey"]>,
): never {
  throw localError(422, "validation.failed", detail, messageKey);
}

function actionResult<T>(run: () => Promise<T>) {
  return answerAction(run, {
    detail: "Lorebay couldn't load the Inbox. Try again.",
    messageKey: "web.catchUp.inbox.loadFailedRetry",
  });
}

async function authorize(scope: InboxScope) {
  const checked = scopeSchema.safeParse(scope);
  if (!checked.success) changed();
  const address = webAddress(host.bases, routePath("inbox"));
  address.searchParams.set("namespace", scope.namespace);
  const [viewer, released] = await Promise.all([
    requireViewer(address.pathname + address.search),
    readReleasedSurfaces(),
  ]);
  if (viewer.userId !== scope.viewer || !isReleased("inbox", released))
    throw localError(
      403,
      "access.denied",
      "This Inbox is unavailable.",
      "web.catchUp.inbox.inboxUnavailable",
    );
  const namespace = await call(getNamespace, { namespace: scope.namespaceId });
  if (namespace.id !== scope.namespaceId)
    throw localError(
      404,
      "not_found.generic",
      "This namespace is unavailable.",
      "web.catchUp.inbox.namespaceUnavailable",
    );
  const mode = host.restrictedTo?.({
    namespace: { ...namespace, permissions: new Set(namespace.permissions) },
    capabilities: (await readDiscovery()).capabilities,
    surfaces: released,
    space: null,
    locale: await getLocale(),
  });
  if (inboxNavigation(mode).kind !== "open")
    throw localError(
      403,
      "access.denied",
      "This Inbox is unavailable.",
      "web.catchUp.inbox.inboxUnavailable",
    );
  return { namespace, released, mode };
}

export async function refreshInbox(
  scope: InboxScope,
  filters: InboxFilters,
  relayedCursor?: string,
) {
  "use server";

  return actionResult(async () => {
    const { namespace } = await authorize(scope);
    const cursor =
      typeof relayedCursor === "string" && relayedCursor
        ? relayedCursor
        : undefined;
    const [data, spaces] = await Promise.all([
      readInbox(
        scope.namespaceId,
        scope.namespaceId,
        inboxFilters.parse(filters),
        cursor,
      ),
      namespace.permissions.includes("read_content")
        ? readAllSpaces(scope.namespaceId)
        : [],
    ]);
    return { ...data, readableSpaces: spaces.map(({ id }) => id) };
  });
}

export async function olderInbox(
  scope: InboxScope,
  filters: InboxFilters,
  cursor: InboxCursor,
) {
  "use server";

  return actionResult(async () => {
    await authorize(scope);
    return readOlderInbox(
      scope.namespaceId,
      scope.namespaceId,
      inboxFilters.parse(filters),
      inboxCursor.parse(cursor),
    );
  });
}

const stepUpRoutes = ["request_link", "goal_link", "step_up_link"] as const;

async function targetNavigation(
  scope: InboxScope,
  access: Awaited<ReturnType<typeof authorize>>,
  space: InboxRequestAddress["space"],
): Promise<RouteNavigation & { writesClosed?: WritesClosed }> {
  const { namespace, released } = access;
  const permissions = new Set(namespace.permissions);
  const readable =
    space && permissions.has("read_content")
      ? await readAuthorizedSpace(scope.namespaceId, space)
      : null;
  const scopedMode = space
    ? host.restrictedTo?.({
        namespace: { ...namespace, permissions },
        capabilities: (await readDiscovery()).capabilities,
        surfaces: released,
        space,
        locale: await getLocale(),
      })
    : undefined;
  const entries = (mode: ReturnType<NavMode> | undefined) =>
    visibleModeEntries(mode, readPageRoutes());
  const namespaceEntries = entries(access.mode);
  const spaceEntries = entries(scopedMode);
  const restrictedTo =
    spaceEntries?.filter((id) => namespaceEntries?.includes(id) ?? true) ??
    namespaceEntries;
  return {
    released,
    permissions,
    namespace: namespace.slug,
    namespaceId: namespace.id,
    writesClosed: readable ? writesClosed(readable) : undefined,
    restrictedTo,
    spaces: readable
      ? [
          {
            id: readable.id,
            href: routePath("space", {
              namespace: namespace.slug,
              space: readable.slug,
            }),
            lead: readable.role === "owner" || readable.role === "admin",
          },
        ]
      : [],
  };
}

async function updateDestination(
  scope: InboxScope,
  update: z.output<typeof getInboxUpdate.answer>,
  namespaceSlug: string,
) {
  const reportedLink =
    update.kind === "task" && update.records[0]?.kind === "file";
  if (
    (!["comment", "knowledge"].includes(update.kind) && !reportedLink) ||
    !update.space
  )
    return;
  const pageScope = { namespace: namespaceSlug, space: update.space.slug };
  const record =
    update.records.find(({ kind }) => kind === "request") ?? update.records[0];
  if (
    !record ||
    record.state === "Erased" ||
    (!record.id && !(record.kind === "knowledge" && record.state === "Removed"))
  )
    return;
  switch (record.kind) {
    case "request":
    case "task":
      return routePath(record.kind, { ...pageScope, key: record.key });
    case "file":
      if (!record.id) return;
      return routePath("file", { ...pageScope, path: record.id });
    case "knowledge": {
      try {
        const entry = await call(getKnowledge, {
          namespace: scope.namespaceId,
          space: update.space.id,
          entry: record.key,
        });
        return routePath("knowledge", { ...pageScope, path: entry.path });
      } catch (error) {
        if (
          error instanceof WebApiError &&
          [402, 403, 404].includes(error.status)
        )
          return;
        throw error;
      }
    }
  }
}

async function relayedDestination(
  scope: InboxScope,
  item: RelayedDecisionItem,
  namespaceSlug: string,
) {
  const pageScope = { namespace: namespaceSlug, space: item.space.slug };
  if (item.request?.key)
    return routePath("request", { ...pageScope, key: item.request.key });
  if (!item.target) return;
  if (item.target.kind === "task" || item.target.kind === "goal")
    return routePath(item.target.kind, { ...pageScope, key: item.target.key });
  try {
    const entry = await call(getKnowledge, {
      namespace: scope.namespaceId,
      space: item.space.id,
      entry: item.target.id,
    });
    return routePath("knowledge", { ...pageScope, path: entry.path });
  } catch (error) {
    if (error instanceof WebApiError && [402, 403, 404].includes(error.status))
      return;
    throw error;
  }
}

async function approvedKnowledgeText(
  scope: InboxScope,
  {
    not_me: target,
    space,
  }: { not_me: NotMe | null; space: { id: string } | null },
) {
  if (
    !space ||
    target?.state !== "available" ||
    target.operation !== "not_me_knowledge" ||
    target.version === undefined
  )
    return;
  try {
    const entry = await call(readKnowledge, {
      namespace: scope.namespaceId,
      space: space.id,
      entry: target.entry.id,
      r: target.version,
    });
    if (entry.version === target.version) {
      return { summary: entry.summary, content: entry.content };
    }
  } catch (error) {
    if (!(
      error instanceof WebApiError &&
      [402, 403, 404, 410].includes(error.status)
    ))
      throw error;
  }
}

// What a relayed approval approved, which later changes don't move.
async function approvedGoalTerms(
  scope: InboxScope,
  { not_me: target, space }: z.output<typeof getInboxUpdate.answer>,
) {
  if (
    !space ||
    target?.state !== "available" ||
    target.operation !== "not_me_request"
  )
    return;
  try {
    const row = await readFocusedRequest(
      scope.namespaceId,
      { id: target.request.id, space },
      false,
    );
    const resolution = row.state === "resolved" ? row.resolution : null;
    const { target: subject, words } = row;
    if (
      !resolution?.not_me ||
      !sameTarget(resolution.not_me, target) ||
      !["approve_goal", "approve_request"].includes(resolution.decision) ||
      subject?.kind !== "goal" ||
      !words ||
      !("proposals" in words)
    )
      return;
    const [proposal] = words.proposals;
    // A change carries its changed lines or its drop; only a new goal has no base.
    if (proposal && "base_version" in proposal && proposal.base_version)
      return {
        kind: "goal-changes" as const,
        lines: proposal.difference,
      };
    // Not me keeps an edit made while active, so a later approval may be of a newer version.
    const goal = await call(getGoal, {
      namespace: scope.namespaceId,
      space: space.id,
      goal: subject.id,
      v: 1,
    });
    if (
      goal.id === subject.id &&
      goal.space.id === space.id &&
      goal.terms?.version === 1 &&
      goal.terms.made.at === resolution.resolved_at &&
      resolution.by
    )
      return {
        kind: "goal-terms" as const,
        terms: goal.terms,
        // Ownership can pass on without a new version; only the owner then could approve.
        owner: resolution.by,
      };
  } catch (error) {
    // 409: the request was withdrawn or went stale.
    if (!(
      error instanceof WebApiError &&
      [402, 403, 404, 409, 410].includes(error.status)
    ))
      throw error;
  }
}

const takeBackSchema = z.strictObject({
  space: z.uuidv7(),
  request: z.uuidv7(),
  proposal: z.uuidv7(),
  idempotencyKey: z.uuidv7(),
});

// Knowledge's own action needs its pages released; the Inbox offers this without them.
export async function takeBackKnowledge(
  scope: InboxScope,
  write: z.input<typeof takeBackSchema>,
) {
  "use server";

  return answerAction(
    async () => {
      await authorize(scope);
      const { idempotencyKey, ...input } = takeBackSchema.parse(write);
      await call(
        withdrawKnowledgeProposal,
        { namespace: scope.namespaceId, ...input },
        { idempotencyKey },
      );
    },
    {
      detail: "Lorebay couldn’t take this change back. Try again.",
      messageKey: "web.catchUp.inbox.takeChangeBackFailedRetry",
    },
  );
}

export async function focusInbox(scope: InboxScope, focus: InboxFocus) {
  "use server";

  return actionResult(async () => {
    const access = await authorize(scope);
    const input = focusSchema.parse(focus);
    if ("update" in input) {
      const update = await call(getInboxUpdate, {
        namespace: scope.namespaceId,
        update: input.update,
      });
      if (update.id !== input.update) changed();
      const foreign =
        !update.account && update.org && update.org.id !== scope.namespaceId;
      const navigation =
        foreign ||
        (update.space && !access.namespace.permissions.includes("read_content"))
          ? undefined
          : await targetNavigation(scope, access, update.space).catch(
              (error: unknown) => {
                if (error instanceof WebApiError && error.status === 404)
                  return undefined;
                throw error;
              },
            );
      const [destination, approvedText, approvedGoal] = navigation
        ? await Promise.all([
            updateDestination(scope, update, access.namespace.slug),
            approvedKnowledgeText(scope, update),
            approvedGoalTerms(scope, update),
          ])
        : [];
      return {
        kind: "update" as const,
        update,
        navigation,
        destination,
        approvedText,
        approvedGoal,
      };
    }
    if ("relayed" in input) {
      if (!access.namespace.permissions.includes("read_content")) changed();
      const item = await readRelayedDecision(scope.namespaceId, input.relayed);
      if (!item) changed();
      const navigation = await targetNavigation(
        scope,
        access,
        item.space,
      ).catch((error: unknown) => {
        if (error instanceof WebApiError && error.status === 404)
          return undefined;
        throw error;
      });
      const [destination, approvedText] = navigation
        ? await Promise.all([
            relayedDestination(scope, item, access.namespace.slug),
            approvedKnowledgeText(scope, item),
          ])
        : [];
      return {
        kind: "relayed" as const,
        item,
        navigation,
        destination,
        approvedText,
      };
    }
    const canRead =
      !input.request.space ||
      access.namespace.permissions.includes("read_content");
    const row = await readFocusedRequest(
      scope.namespaceId,
      input.request,
      canRead,
    );
    const navigation = canRead
      ? await targetNavigation(scope, access, row.space)
      : undefined;
    const canDecide =
      !!navigation &&
      routeIsVisible(navigation, "inbox") &&
      !(row.state === "open" && row.kind === "result" && !row.task?.title);
    const [readTarget, review, removedKnowledge] = canDecide
      ? await Promise.all([
          readInboxTarget(scope.namespaceId, row),
          readInboxReview(
            { id: scope.namespaceId, slug: access.namespace.slug },
            row,
            access.namespace.person_id,
            navigation,
          ).then(
            (value) => ({ value }),
            async (error: unknown) => {
              if (!(error instanceof WebApiError)) throw error;
              endSessionOnRefusal(error, await currentAddress());
              return {
                detail:
                  error.detail ??
                  "Lorebay couldn’t load the decision’s review. Try again.",
                messageKey:
                  error.code === "task.result_changed"
                    ? ("web.catchUp.inbox.resultChanged" as const)
                    : error.detail === undefined
                      ? ("web.catchUp.inbox.reviewLoadFailed" as const)
                      : undefined,
                retry: error.kind !== "problem" || error.status >= 500,
              };
            },
          ),
          readRemovedKnowledge(
            { id: scope.namespaceId, slug: access.namespace.slug },
            row,
            navigation,
          ),
        ])
      : [undefined, undefined, undefined];
    const target = readTarget ?? singleRemovalTarget(row, removedKnowledge);
    const handoff =
      row.short_link && navigation && isReleased("step_up", navigation.released)
        ? allowedRouteHref(
            host.bases.web,
            navigation,
            row.short_link,
            stepUpRoutes,
            {
              spaceId: row.space?.id,
            },
          )
        : undefined;
    const timeZone =
      canDecide &&
      row.state === "open" &&
      row.decisions.some(
        (decision) =>
          decision.operation === "ack_request" ||
          decision.operation === "ack_goal",
      ) &&
      isReleased("profile", access.released)
        ? (await call(getProfile, {})).time_zone
        : undefined;
    const focusedRow =
      row.kind === "achievement" && row.target && target?.kind === "goal"
        ? {
            ...row,
            target: { ...row.target, title: target.title },
          }
        : row;
    const discovery = await readDiscovery();
    const slotCtx = slotContext(
      discovery,
      {
        ...access.namespace,
        permissions: new Set(access.namespace.permissions),
      },
      row.space ?? null,
      await getLocale(),
    );
    const detailsValue = await Promise.resolve(
      host.slots.inboxPaneDetails?.(slotCtx, {
        id: row.id,
        key: row.key ?? "",
      }),
    ).catch(() => undefined);
    const paneDetails = filled(detailsValue) ? detailsValue : undefined;
    return {
      kind: "request" as const,
      row: focusedRow,
      target,
      review,
      removedKnowledge,
      handoff,
      timeZone,
      canRead,
      navigation,
      canDecide,
      paneDetails,
    };
  });
}
export type InboxDetail = Extract<
  Awaited<ReturnType<typeof focusInbox>>,
  { ok: true }
>["value"];

function sameBinding(
  left: Record<string, unknown>,
  right: Record<string, unknown>,
) {
  return (
    Object.keys(left).length === Object.keys(right).length &&
    Object.keys(left).every((key) => left[key] === right[key])
  );
}

async function prepareGoal(
  scope: InboxScope,
  intent: Extract<InboxIntent, { kind: "goal-preview" | "goal-confirm" }>,
  reader?: string,
): Promise<PreparedWrite | { kind: "goal-changed" }> {
  const { request, revision, goal } = intent;
  const row = await readFocusedRequest(scope.namespaceId, request);
  if (row.state === "resolved") await alreadyDecided(row, reader);
  if (row.state === "withdrawn")
    throw localError(
      409,
      "request.already_withdrawn",
      "This request is no longer open.",
      "web.catchUp.inbox.requestClosed",
    );
  if (
    !row.target ||
    row.target.id !== goal ||
    row.target.kind !== "goal" ||
    !row.words ||
    !("checks" in row.words)
  )
    changed();
  const decision = row.decisions.find(
    (entry) =>
      entry.operation === "confirm_goal" &&
      entry.bound.goal === goal &&
      entry.bound.revision === revision,
  );
  if (!decision || requiresInboxHandoff(decision))
    return { kind: "goal-changed" };
  if (decision.required_parts.length > 0) changed();
  const target = await readInboxTarget(scope.namespaceId, row);
  if (target?.kind !== "goal") changed();

  const endpoint = targetWrites.confirm_goal;
  const argumentsForGoal = {
    namespace: scope.namespaceId,
    space: request.space.id,
    request: request.id,
    goal,
  };
  if (
    intent.kind === "goal-confirm" &&
    (intent.preview.revision !== revision ||
      intent.preview.checks.some(({ state }) => state === "claimed_pass"))
  )
    changed();
  return prepareWrite(
    endpoint,
    intent.kind === "goal-confirm"
      ? {
          ...argumentsForGoal,
          revision: intent.preview.revision,
          passes: [],
          confirm: true,
        }
      : argumentsForGoal,
  );
}

async function prepareDecision(
  scope: InboxScope,
  intent: Extract<InboxIntent, { kind: "decision" }>,
  reader?: string,
): Promise<PreparedWrite> {
  const { request, targetId, operation, bound, fields, undo, held } = intent;
  if (operation === "confirm_goal") changed();
  const row = await readFocusedRequest(scope.namespaceId, request);
  if (row.state === "resolved") await alreadyDecided(row, reader);
  if (row.state === "withdrawn")
    throw localError(
      409,
      "request.already_withdrawn",
      "This request is no longer open.",
      "web.catchUp.inbox.requestClosed",
    );
  const taskDecision =
    operation === "accept_task" ||
    operation === "return_task" ||
    operation === "decline_task";
  const knowledgeDecision =
    operation === "approve_knowledge" ||
    operation === "decline_knowledge" ||
    operation === "dismiss_knowledge";
  if (knowledgeDecision) {
    if (
      row.state !== "open" ||
      !row.space ||
      !request.space ||
      row.space.id !== request.space.id ||
      !row.words ||
      !("proposals" in row.words) ||
      !row.words.proposals.some(({ id }) => id === bound.proposal)
    )
      changed();
  } else if ((row.target?.id ?? row.id) !== targetId) changed();
  const authorized = row.decisions.find(
    (decision) =>
      decision.operation === operation &&
      // The server judges a preview: a change that now does less than was read still goes through.
      sameBinding(
        { ...decision.bound, preview: undefined },
        { ...bound, preview: undefined },
      ),
  );
  if (knowledgeDecision) {
    if (authorized && requiresInboxHandoff(authorized)) changed();
  } else if (!authorized || requiresInboxHandoff(authorized)) {
    if (
      row.state === "open" &&
      row.kind === "question" &&
      operation === "answer_request" &&
      !authorized
    )
      throw localError(
        403,
        "request.not_decider",
        "You can’t answer this request.",
        "web.catchUp.inbox.focusUnavailable",
      );
    changed();
  }
  if (
    undo &&
    (operation !== "answer_request" ||
      row.hold?.kind !== "pick" ||
      row.hold.state !== "held" ||
      (intent.deadline !== undefined && row.hold.deadline !== intent.deadline))
  )
    changed();

  const goalProposal =
    operation === "approve_goal" ||
    (operation === "decline_goal" &&
      row.kind === "proposal" &&
      row.target?.kind === "goal");
  if (taskDecision && bound.task !== row.target?.id) changed();
  if (goalProposal && bound.goal !== row.target?.id) changed();
  const open = row.state === "open";
  const review =
    open && (taskDecision || goalProposal)
      ? await readInboxReview(
          { id: scope.namespaceId, slug: scope.namespace },
          row,
        )
      : undefined;
  if (open) {
    if (
      taskDecision &&
      (review?.kind !== "result" ||
        review.task.result.version !== bound.version)
    )
      changed();
    if (
      goalProposal &&
      review?.kind !== "goal" &&
      review?.kind !== "goal-terms"
    )
      changed();
    if (!review && operation !== "answer_request" && request.space) {
      const target = await readInboxTarget(scope.namespaceId, row);
      if (
        operation === "not_yet_goal" &&
        (fields.revision === undefined ||
          fields.requestVersion === undefined ||
          row.target?.version !== fields.requestVersion ||
          target?.kind !== "goal" ||
          target.revision !== fields.revision)
      )
        changed();
    } else if (operation === "not_yet_goal") changed();
  }

  const taskDecline =
    operation === "decline_task"
      ? targetWrites.decline_task.input.shape.reason.safeParse(fields.reason)
      : undefined;
  if (taskDecline && !taskDecline.success)
    invalidTaskDecline(
      "Choose a reason to decline the result.",
      "web.catchUp.inbox.declineReasonRequired",
    );
  if (taskDecline?.data === "duplicate" && !fields.ofKey && !fields.of)
    invalidTaskDecline(
      "Enter another task’s key in this space.",
      "web.catchUp.inbox.duplicateTaskKeyRequired",
    );

  if (!undo && authorized) {
    const entered = {
      ...fields,
      of: fields.of ?? fields.ofKey,
      duplicate_of: fields.duplicate_of ?? fields.duplicateKey,
    };
    const has = (part: string) => {
      const value = entered[part as keyof typeof entered];
      return (
        Object.hasOwn(entered, part) &&
        value !== undefined &&
        (typeof value !== "string" || Boolean(value.trim()))
      );
    };
    if (
      !authorized.required_parts.every((part) =>
        typeof part === "string"
          ? has(part)
          : part.one_of.filter(has).length === 1,
      )
    )
      changed();
  }

  const base = {
    namespace: scope.namespaceId,
    space: request.space?.id,
    request: request.id,
  };
  const path = request.space ? "space" : "namespace";
  const { option, text, reason, answer, to, by, timeZone } = fields;
  const space = request.space?.id;
  const goal = { ...base, goal: bound.goal };
  const task = {
    namespace: scope.namespaceId,
    space,
    task: bound.task,
    version: bound.version,
  };
  const proposalInput = {
    namespace: scope.namespaceId,
    space,
    proposal: bound.proposal,
    hash: bound.hash,
  };

  switch (operation) {
    case "answer_request": {
      if (
        option !== undefined &&
        (!row.words ||
          !("options" in row.words) ||
          !row.words.options.some((item) => item.id === option))
      )
        changed();

      const endpoint = requestWrites.answer_request[path];
      return prepareWrite(
        endpoint,
        endpoint.input.parse({
          ...base,
          version: bound.version,
          ...(undo
            ? { undo: true, ...(held !== undefined ? { held } : {}) }
            : option !== undefined
              ? { option, hold: true }
              : { text, ...(held !== undefined ? { held } : {}) }),
        }),
      );
    }
    case "approve_request":
      return prepareWrite(
        requestWrites.approve_request[path],
        requestWrites.approve_request[path].input.parse({
          ...base,
          version: bound.version,
          preview: bound.preview,
        }),
      );
    case "decline_request":
      return prepareWrite(
        requestWrites.decline_request[path],
        requestWrites.decline_request[path].input.parse({
          ...base,
          version: bound.version,
          reason: reason || undefined,
          ...(held !== undefined ? { held } : {}),
        }),
      );
    case "accept_task":
      return prepareWrite(
        targetWrites.accept_task,
        targetWrites.accept_task.input.parse(task),
      );
    case "return_task":
      return prepareWrite(
        targetWrites.return_task,
        targetWrites.return_task.input.parse({
          ...task,
          reason,
          tag: fields.tag,
        }),
      );
    case "decline_task": {
      if (!space) changed();
      let of: string | undefined;
      const reference = fields.ofKey ?? fields.of;
      if (taskDecline?.data === "duplicate" && reference) {
        const duplicate = await call(getTask, {
          namespace: scope.namespaceId,
          space,
          task: reference,
        }).catch((error: unknown) => {
          if (error instanceof WebApiError && error.status === 404)
            invalidTaskDecline(
              "Enter another task’s key in this space.",
              "web.catchUp.inbox.duplicateTaskKeyRequired",
            );
          throw error;
        });
        if (
          (fields.ofKey && duplicate.key !== fields.ofKey) ||
          (fields.of && duplicate.task_id !== fields.of) ||
          duplicate.space.id !== row.space?.id ||
          duplicate.task_id === bound.task
        )
          invalidTaskDecline(
            "Enter another task’s key in this space.",
            "web.catchUp.inbox.duplicateTaskKeyRequired",
          );
        of = duplicate.task_id;
      }
      return prepareWrite(
        targetWrites.decline_task,
        targetWrites.decline_task.input.parse({ ...task, reason, of }),
      );
    }
    case "approve_knowledge":
      return prepareWrite(
        targetWrites.approve_knowledge,
        targetWrites.approve_knowledge.input.parse(proposalInput),
      );
    case "dismiss_knowledge":
      return prepareWrite(
        targetWrites.dismiss_knowledge,
        targetWrites.dismiss_knowledge.input.parse({
          namespace: scope.namespaceId,
          space,
          proposal: bound.proposal,
        }),
      );
    case "decline_knowledge": {
      if (!space) changed();
      let duplicate_of = fields.duplicate_of;
      if (fields.duplicateKey) {
        const duplicate = await call(getKnowledge, {
          namespace: scope.namespaceId,
          space,
          entry: fields.duplicateKey,
        });
        if (
          duplicate.key !== fields.duplicateKey ||
          (duplicate.space && duplicate.space.id !== row.space?.id)
        )
          changed();
        duplicate_of = duplicate.id;
      }
      return prepareWrite(
        targetWrites.decline_knowledge,
        targetWrites.decline_knowledge.input.parse({
          ...proposalInput,
          reason,
          duplicate_of,
          text: text || undefined,
        }),
      );
    }
    case "approve_goal":
      return prepareWrite(
        targetWrites.approve_goal,
        targetWrites.approve_goal.input.parse({
          ...goal,
          version: bound.version,
        }),
      );
    case "not_yet_goal":
      return prepareWrite(
        targetWrites.not_yet_goal,
        targetWrites.not_yet_goal.input.parse({
          ...goal,
          revision: fields.revision,
          reason,
        }),
      );
    case "accept_goal":
      return prepareWrite(
        targetWrites.accept_goal,
        targetWrites.accept_goal.input.parse(goal),
      );
    case "decline_goal":
      return prepareWrite(
        targetWrites.decline_goal,
        targetWrites.decline_goal.input.parse({
          ...goal,
          ...("version" in bound ? { version: bound.version } : {}),
          reason: reason || undefined,
        }),
      );
    case "answer_goal":
      return prepareWrite(
        targetWrites.answer_goal,
        targetWrites.answer_goal.input.parse({ ...goal, answer }),
      );
    case "ack_goal":
    case "ack_request": {
      if (!by || !timeZone) changed();
      if ((await call(getProfile, {})).time_zone !== timeZone) changed();
      const settings = { timeZone };
      if (operation === "ack_goal")
        return prepareWrite(
          targetWrites.ack_goal,
          targetWrites.ack_goal.input.parse({ ...goal, by }),
          settings,
        );
      const endpoint = requestWrites.ack_request[path];
      return prepareWrite(
        endpoint,
        endpoint.input.parse({ ...base, by }),
        settings,
      );
    }
    case "reassign_request":
    case "hand_off_request": {
      if (
        !row.deciders?.some(({ id }) => id === to) ||
        (operation === "reassign_request" && !space)
      )
        changed();
      const endpoint = requestWrites[operation][path];
      return prepareWrite(
        endpoint,
        endpoint.input.parse({ ...base, to, reason }),
      );
    }
    case "ok_agent":
    case "decline_agent":
      if (bound.space !== request.space?.id) changed();
      return prepareWrite(
        targetWrites[operation],
        targetWrites[operation].input.parse({
          namespace: scope.namespaceId,
          agent: bound.agent,
          space: bound.space,
        }),
      );
  }
  changed();
}

function sameTarget(left: NotMe, right: NotMe) {
  if (
    left.operation === "not_me_request" &&
    right.operation === "not_me_request"
  )
    return (
      left.request.id === right.request.id &&
      left.decision === right.decision &&
      left.mode === right.mode
    );
  if (left.operation === "not_me_task" && right.operation === "not_me_task")
    return (
      left.task.task_id === right.task.task_id &&
      left.decision === right.decision
    );
  return (
    left.operation === "not_me_knowledge" &&
    right.operation === "not_me_knowledge" &&
    left.entry.id === right.entry.id &&
    left.version === right.version &&
    left.mark === right.mark
  );
}

async function prepareReversal(
  scope: InboxScope,
  intent: Extract<InboxIntent, { kind: "not-me" }>,
  key: string,
): Promise<PreparedWrite> {
  const { source, target, phase, space, preview, proposalId } = intent;
  if (proposalId && !("request" in source)) changed();
  let candidates: (NotMe | null | undefined)[];
  if ("update" in source) {
    const update = await call(getInboxUpdate, {
      namespace: scope.namespaceId,
      update: source.update,
    });
    if (
      update.id !== source.update ||
      update.account ||
      (update.org && update.org.id !== scope.namespaceId) ||
      (update.space?.id ?? null) !== (space?.id ?? null)
    )
      changed();
    candidates = [update.not_me];
  } else if ("relayed" in source) {
    const item = await readRelayedDecision(scope.namespaceId, source.relayed);
    if (
      !item ||
      !space ||
      item.space.id !== space.id ||
      item.relay.agent.id !== source.relayed.agentId
    )
      changed();
    candidates = [item.not_me];
  } else {
    const row = await readFocusedRequest(scope.namespaceId, source.request);
    if ((row.space?.id ?? null) !== (space?.id ?? null)) changed();
    if (proposalId) {
      const proposals = inboxKnowledgeProposals.safeParse(row.proposals).data;
      const child = await proposalReversalTarget({
        namespace: scope.namespaceId,
        request: row.id,
        phase,
        key,
        target,
        current:
          proposals && (row.state === "open" || row.state === "resolved")
            ? currentProposalNotMe(
                proposals,
                row.id,
                proposalId,
                row.resolution,
              )
            : undefined,
      });
      candidates = [child];
    } else {
      candidates = [
        row.resolution?.not_me,
        row.acknowledged?.not_me,
        ...row.hand_offs.map(({ not_me }) => not_me),
      ];
    }
  }
  const exact = candidates.find(
    (candidate) => candidate && sameTarget(candidate, target),
  );
  if (!exact || exact.state !== (phase === "undo" ? "held" : "available"))
    changed();

  const namespace = scope.namespaceId;
  if (exact.operation === "not_me_knowledge") {
    if (!space || (phase !== "preview" && phase !== "confirm")) changed();
    const endpoint = targetWrites.not_me_knowledge;
    return prepareWrite(
      endpoint,
      endpoint.input.parse({
        namespace,
        space: space.id,
        entry: exact.entry.id,
        ...(exact.version === undefined
          ? { mark: exact.mark }
          : { version: exact.version }),
        ...(phase === "confirm" ? { confirm: true, preview } : {}),
      }),
    );
  }
  if (exact.operation === "not_me_task") {
    if (!space || (phase !== "preview" && phase !== "confirm")) changed();
    const endpoint = targetWrites.not_me_task;
    return prepareWrite(
      endpoint,
      endpoint.input.parse({
        namespace,
        space: space.id,
        task: exact.task.task_id,
        decision: exact.decision,
        ...(phase === "confirm" ? { confirm: true, preview } : {}),
      }),
    );
  }

  if ((exact.mode === "hold") !== (phase === "hold" || phase === "undo"))
    changed();
  const endpoint = requestWrites.not_me_request[space ? "space" : "namespace"];
  return prepareWrite(
    endpoint,
    endpoint.input.parse({
      namespace,
      space: space?.id,
      request: exact.request.id,
      decision: exact.decision,
      ...(phase === "hold"
        ? { hold: true }
        : phase === "undo"
          ? {
              undo: true,
              ...(proposalId && exact.state === "held"
                ? { held: exact.hold.id }
                : intent.held !== undefined
                  ? { held: intent.held }
                  : {}),
            }
          : phase === "confirm"
            ? {
                confirm: true,
                preview,
                ...(intent.held !== undefined ? { held: intent.held } : {}),
              }
            : {}),
    }),
  );
}

function checkReceipt(intent: InboxIntent, result: InboxWriteResult) {
  const phase =
    intent.kind === "not-me"
      ? intent.phase
      : intent.kind === "decision" && intent.operation === "answer_request"
        ? intent.undo
          ? "undo"
          : intent.fields.option !== undefined
            ? "hold"
            : undefined
        : undefined;
  if (phase !== "hold" && phase !== "undo") return;
  // The proposal rereads its own hold. A replay's request receipt may show a newer hold.
  if (
    intent.kind === "not-me" &&
    intent.proposalId &&
    result.outcome === "done"
  )
    return;
  const hold = result.hold;
  if (
    result.outcome !== "done" ||
    !hold ||
    hold.state !== (phase === "hold" ? "held" : "taken_back") ||
    (intent.kind === "not-me" &&
      (hold.kind !== "not_me" ||
        intent.target.operation !== "not_me_request" ||
        hold.decision !== intent.target.decision)) ||
    (intent.kind === "decision" &&
      (hold.kind !== "pick" ||
        (intent.fields.option !== undefined &&
          hold.option.id !== intent.fields.option)))
  )
    throw new WebApiError(200, "server.invalid_answer", "invalid_answer");
}

type WriteEndpoint = Endpoint<z.ZodType, z.ZodType<InboxWriteResult>> & {
  readonly method: "POST";
};

const endpoints: readonly WriteEndpoint[] = [
  markInboxRead,
  ...Object.values(requestWrites).flatMap(({ namespace, space }) => [
    namespace,
    space,
  ]),
  ...Object.values(targetWrites),
];

type PreparedWrite = { path: string; input: unknown; timeZone?: string };
export type InboxSubmission = ActionResult<InboxReceipt> & {
  fieldErrors?: WebApiFieldError[];
};

function prepareWrite<In extends z.ZodType>(
  endpoint: Endpoint<In, z.ZodType>,
  input: z.input<In>,
  options?: { timeZone?: string },
): PreparedWrite {
  return { path: endpoint.path, input, timeZone: options?.timeZone };
}

function intentSpace(intent: InboxIntent) {
  switch (intent.kind) {
    case "mark":
      return null;
    case "not-me":
      return intent.space;
    default:
      return intent.request.space;
  }
}

async function currentWriteScope(
  scope: InboxScope,
  space: InboxRequestAddress["space"],
) {
  const access = await authorize(scope);
  if (!space) return access;
  if (!access.namespace.permissions.includes("read_content"))
    throw localError(
      403,
      "access.denied",
      "This Inbox is unavailable.",
      "web.catchUp.inbox.inboxUnavailable",
    );
  const navigation = await targetNavigation(scope, access, space);
  if (!routeIsVisible(navigation, "inbox"))
    throw localError(
      403,
      "access.denied",
      "This Inbox is unavailable.",
      "web.catchUp.inbox.inboxUnavailable",
    );
  return access;
}

export async function deliverInboxSubmission(
  scope: InboxScope,
  { intent, prepared: admitted, key }: AdmittedWrite,
): Promise<InboxSubmission> {
  const response = await actionResult<
    InboxReceipt | { kind: "fresh-sign-in"; detail?: string }
  >(async () => {
    await currentWriteScope(scope, intentSpace(intent));
    const prepared =
      intent.kind === "not-me" && intent.proposalId
        ? await prepareReversal(scope, intent, key)
        : admitted;
    if (!prepared) throw new Error("Missing prepared Inbox operation");
    const endpoint = endpoints.find(({ path }) => path === prepared.path);
    if (!endpoint) throw new Error("Missing prepared Inbox operation");
    try {
      const result = await call(endpoint, prepared.input, {
        idempotencyKey: key,
        timeZone: prepared.timeZone,
      });
      checkReceipt(intent, result);
      if (
        (intent.kind === "not-me" && intent.phase === "preview") ||
        (intent.kind === "goal-preview" && result.outcome !== "waiting")
      )
        throw new WebApiError(200, "server.invalid_answer", "invalid_answer");
      return { kind: "write", value: result };
    } catch (error) {
      const challenge = freshChallengeCookie(error);
      if (challenge) (await cookies()).set(challenge);
      if (!(error instanceof WebApiError) || error.kind !== "problem")
        throw error;
      if (error.code === "goal.version_changed" && intent.kind === "decision") {
        if (
          intent.operation === "approve_goal" ||
          intent.operation === "decline_goal"
        )
          changed();
        if (intent.operation === "not_yet_goal")
          throw localError(
            409,
            "goal.version_changed",
            "This confirmation changed. Review the current request.",
            "web.catchUp.inbox.confirmationChanged",
          );
      }
      if (
        error.code === "session.fresh_sign_in_required" &&
        intent.kind === "decision" &&
        intent.operation === "approve_request"
      )
        return { kind: "fresh-sign-in", detail: error.detail };
      if (intent.kind === "not-me") {
        if (
          intent.phase === "preview" &&
          error.status === 422 &&
          error.code === "validation.failed"
        ) {
          if (!error.preview)
            throw new WebApiError(
              422,
              "server.invalid_answer",
              "invalid_answer",
              error.detail,
            );
          return { kind: "preview", items: error.preview };
        }
        if (
          intent.phase === "confirm" &&
          error.status === 409 &&
          error.code === "request.preview_changed"
        )
          return { kind: "preview-changed", items: error.preview };
      }
      if (intent.kind === "goal-preview" || intent.kind === "goal-confirm") {
        if (error.status === 409 && error.code === "goal.check_changed")
          return { kind: "goal-changed" };
        if (
          intent.kind === "goal-preview" &&
          error.status === 422 &&
          error.code === "validation.failed"
        ) {
          if (error.fieldErrors?.length && !error.preview) throw error;
          const parsed = goalConfirmationPreview.safeParse(error.preview);
          if (!parsed.success)
            throw new WebApiError(
              422,
              "server.invalid_answer",
              "invalid_answer",
              error.detail,
            );
          const [preview] = parsed.data;
          return preview.revision === intent.revision
            ? { kind: "goal-preview", preview }
            : { kind: "goal-changed" };
        }
      }
      throw error;
    }
  });
  if (!response.ok) return response;
  if (response.value.kind === "fresh-sign-in")
    return {
      ok: false,
      code: "session.fresh_sign_in_required",
      detail: response.value.detail,
    };
  return { ok: true, value: response.value };
}

type AdmittedWrite = {
  intent: InboxIntent;
  prepared: PreparedWrite | undefined;
  key: string;
};
type GoalChanged = { kind: "goal-changed" };

export type PrepareInboxSubmission = (
  input: InboxIntent,
  key: string,
) => Promise<
  ActionResult<{ execute: () => Promise<InboxSubmission> } | GoalChanged> & {
    fieldErrors?: WebApiFieldError[];
  }
>;

export async function prepareInboxSubmission(
  scope: InboxScope,
  input: InboxIntent,
  key: string,
) {
  return actionResult<AdmittedWrite | GoalChanged>(async () => {
    const intent = intentSchema.safeParse(input);
    const idempotencyKey = z.uuidv7().safeParse(key);
    if (
      !intent.success &&
      z
        .object({
          kind: z.literal("decision"),
          operation: z.literal("decline_task"),
        })
        .safeParse(input).success &&
      intent.error.issues.some(({ path }) => path[0] === "fields")
    )
      invalidTaskDecline(
        "Choose a reason and enter another task’s key if it’s a duplicate.",
        "web.catchUp.inbox.declineReasonAndDuplicateRequired",
      );
    if (!intent.success || !idempotencyKey.success) changed();
    const write = intent.data;
    const acceptedKey = idempotencyKey.data;
    const access = await currentWriteScope(scope, intentSpace(write));
    let prepared: PreparedWrite | { kind: "goal-changed" } | undefined;
    try {
      switch (write.kind) {
        case "mark":
          prepared = prepareWrite(markInboxRead, {
            namespace: scope.namespaceId,
            ...write.body,
          });
          break;
        case "decision":
          prepared = await prepareDecision(
            scope,
            write,
            access.namespace.person_id,
          );
          break;
        case "not-me":
          if (!write.proposalId)
            prepared = await prepareReversal(scope, write, acceptedKey);
          break;
        case "goal-preview":
        case "goal-confirm":
          prepared = await prepareGoal(
            scope,
            write,
            access.namespace.person_id,
          );
          break;
      }
    } catch (error) {
      if (error instanceof z.ZodError) changed();
      throw error;
    }
    if (prepared && "kind" in prepared) return prepared;

    return { intent: write, prepared, key: acceptedKey };
  });
}
