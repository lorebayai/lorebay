"use server";

import { host } from "@host";
import { z } from "zod";

import { getProfile } from "../../api/accounts";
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
import { notMe, requiresInboxHandoff, type NotMe } from "../../api/requests";
import { getKnowledge, getTask } from "../../api/objects";
import { getNamespace } from "../../api/tenants";
import { isReleased } from "../../release";
import { isRouteId, routePath } from "../../routes";
import {
  requestAddress as currentAddress,
  webAddress,
} from "../../server/address";
import { call, WebApiError, type WebApiFieldError } from "../../server/caller";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import {
  AccountStoreUnreachable,
  endSessionOnRefusal,
  requireViewer,
} from "../../server/session";
import type { ActionResult } from "../../shell/action-result";
import {
  allowedRouteHref,
  type RouteNavigation,
} from "../../shell/route-navigation";
import {
  inboxCursor,
  inboxFilters,
  readAuthorizedSpace,
  readFocusedRequest,
  readInbox,
  readInboxTarget,
  readInboxReview,
  readOlderInbox,
  requestAddress,
  type InboxCursor,
  type InboxFilters,
  type InboxRequestAddress,
} from "../pages/inbox-data";

const scopeSchema = z.object({
  namespace: z.string().min(1),
  namespaceId: z.uuidv7(),
  viewer: z.string().min(1),
});
export type InboxScope = z.output<typeof scopeSchema>;

const focusSchema = z.union([
  z.strictObject({ request: requestAddress }),
  z.strictObject({ update: z.string().min(1) }),
]);
export type InboxFocus = z.output<typeof focusSchema>;

const fields = z.strictObject({
  option: z.string().optional(),
  text: z.string().optional(),
  reason: z.string().optional(),
  tag: z.enum(["incomplete", "needs_evidence", "has_errors"]).optional(),
  of: z.uuidv7().optional(),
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
    retry: z.boolean().optional(),
  }),
  z.strictObject({
    kind: z.literal("decision"),
    request: requestAddress,
    targetId: z.uuidv7(),
    operation: operationSchema,
    bound: z.record(z.string(), z.unknown()),
    fields,
    undo: z.boolean().optional(),
    retry: z.boolean().optional(),
  }),
  z.strictObject({
    kind: z.literal("mark"),
    body: z.union([
      z.strictObject({ update: z.string().min(1), read: z.boolean() }),
      z.strictObject({ through: z.string().min(1) }),
    ]),
  }),
  z.strictObject({
    kind: z.literal("not-me"),
    source: focusSchema,
    space: requestAddress.shape.space,
    target: notMe,
    phase: z.enum(["preview", "confirm", "hold", "undo"]),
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

function changed(): never {
  throw new WebApiError(
    409,
    "request.version_changed",
    "problem",
    "This decision changed. Open the request again.",
  );
}

async function actionResult<T>(
  run: () => Promise<T>,
): Promise<ActionResult<T> & { fieldErrors?: WebApiFieldError[] }> {
  try {
    return { ok: true, value: await run() };
  } catch (error) {
    endSessionOnRefusal(error, await currentAddress());
    if (error instanceof AccountStoreUnreachable)
      return {
        ok: false,
        code: "unavailable",
        detail: "Lorebay couldn't reach sign-in. Try again.",
      };
    if (!(error instanceof WebApiError)) throw error;
    if (error.kind !== "problem" || error.status >= 500)
      return {
        ok: false,
        code: "unavailable",
        detail: error.detail ?? "Lorebay couldn't load the Inbox. Try again.",
      };
    return {
      ok: false,
      code: error.code,
      detail: error.detail,
      fieldErrors: error.fieldErrors,
    };
  }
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
    throw new WebApiError(
      403,
      "access.denied",
      "problem",
      "This Inbox is unavailable.",
    );
  const namespace = await call(getNamespace, { namespace: scope.namespace });
  if (namespace.id !== scope.namespaceId || namespace.slug !== scope.namespace)
    throw new WebApiError(
      404,
      "not_found.generic",
      "problem",
      "This namespace is unavailable.",
    );
  const mode = host.restrictedTo?.({
    namespace: { ...namespace, permissions: new Set(namespace.permissions) },
    capabilities: (await readDiscovery()).capabilities,
    surfaces: released,
    space: null,
  });
  if (mode && (!mode.entries.includes("inbox") || mode.redirects.inbox))
    throw new WebApiError(
      403,
      "access.denied",
      "problem",
      "This Inbox is unavailable.",
    );
  return { namespace, released };
}

export async function refreshInbox(scope: InboxScope, filters: InboxFilters) {
  return actionResult(async () => {
    await authorize(scope);
    return readInbox(
      scope.namespace,
      scope.namespaceId,
      inboxFilters.parse(filters),
    );
  });
}

export async function olderInbox(
  scope: InboxScope,
  filters: InboxFilters,
  cursor: InboxCursor,
) {
  return actionResult(async () => {
    await authorize(scope);
    return readOlderInbox(
      scope.namespace,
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
): Promise<RouteNavigation> {
  const { namespace, released } = access;
  const permissions = new Set(namespace.permissions);
  const readable =
    space && permissions.has("read_content")
      ? await readAuthorizedSpace(scope.namespace, space)
      : null;
  const mode = host.restrictedTo?.({
    namespace: { ...namespace, permissions },
    capabilities: (await readDiscovery()).capabilities,
    surfaces: released,
    space,
  });
  return {
    released,
    permissions,
    namespace: namespace.slug,
    restrictedTo: mode?.entries.filter(isRouteId),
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

export async function focusInbox(scope: InboxScope, focus: InboxFocus) {
  return actionResult(async () => {
    const access = await authorize(scope);
    const input = focusSchema.parse(focus);
    if ("update" in input) {
      const update = await call(getInboxUpdate, {
        namespace: scope.namespace,
        update: input.update,
      });
      if (update.id !== input.update) changed();
      const foreign =
        !update.account && update.org && update.org.id !== scope.namespaceId;
      const navigation =
        foreign ||
        (update.space && !access.namespace.permissions.includes("read_content"))
          ? undefined
          : await targetNavigation(
              scope,
              access,
              update.not_me ||
                update.short_link ||
                update.action ||
                update.records.some((record) => record.short_link)
                ? update.space
                : null,
            ).catch((error: unknown) => {
              if (error instanceof WebApiError && error.status === 404)
                return undefined;
              throw error;
            });
      return { kind: "update" as const, update, navigation };
    }
    const row = await readFocusedRequest(scope.namespace, input.request);
    const canRead =
      !row.space || access.namespace.permissions.includes("read_content");
    const [target, navigation, review] = canRead
      ? await Promise.all([
          readInboxTarget(scope.namespace, row),
          targetNavigation(scope, access, row.space),
          readInboxReview(scope.namespace, row).then(
            (value) => ({ value }),
            async (error: unknown) => {
              if (!(error instanceof WebApiError)) throw error;
              endSessionOnRefusal(error, await currentAddress());
              return {
                detail:
                  error.detail ??
                  "Lorebay couldn’t load the decision’s review. Try again.",
              };
            },
          ),
        ])
      : [undefined, undefined, undefined];
    const handoff =
      row.link && navigation && isReleased("step_up", navigation.released)
        ? allowedRouteHref(host.bases.web, navigation, row.link, stepUpRoutes, {
            spaceId: row.space?.id,
          })
        : undefined;
    const timeZone =
      row.state === "open" &&
      row.decisions.some(
        (decision) =>
          decision.operation === "ack_request" ||
          decision.operation === "ack_goal",
      ) &&
      isReleased("profile", access.released)
        ? (await call(getProfile, {})).time_zone
        : undefined;
    return {
      kind: "request" as const,
      row,
      target,
      review,
      handoff,
      timeZone,
      canRead,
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

async function confirmGoal(
  scope: InboxScope,
  intent: Extract<InboxIntent, { kind: "goal-preview" | "goal-confirm" }>,
  idempotencyKey: string,
): Promise<InboxReceipt> {
  const { request, revision, goal } = intent;
  const row = await readFocusedRequest(scope.namespace, request);
  if (
    row.target.id !== goal ||
    row.target.kind !== "goal" ||
    !("checks" in row.words)
  )
    changed();
  const decision = row.decisions.find(
    (entry) =>
      entry.operation === "confirm_goal" &&
      entry.bound.goal === goal &&
      entry.bound.revision === revision,
  );
  const retry =
    intent.kind === "goal-confirm" &&
    intent.retry &&
    row.resolution?.decision === "confirm_goal" &&
    row.resolution.bound.revision === revision &&
    row.resolution.bound.goal === goal;
  if ((!decision && !retry) || (decision && requiresInboxHandoff(decision)))
    return { kind: "goal-changed" };
  if (decision && decision.required_parts.length > 0) changed();
  const target = await readInboxTarget(scope.namespace, row);
  if (target?.kind !== "goal") changed();

  const endpoint = targetWrites.confirm_goal;
  const argumentsForGoal = {
    namespace: scope.namespace,
    space: request.space.slug,
    request: request.id,
    goal,
  };
  if (
    intent.kind === "goal-confirm" &&
    (intent.preview.revision !== revision ||
      intent.preview.checks.some(({ state }) => state === "claimed_pass"))
  )
    changed();
  try {
    const result = await call(
      endpoint,
      intent.kind === "goal-confirm"
        ? {
            ...argumentsForGoal,
            revision: intent.preview.revision,
            passes: [],
            confirm: true,
          }
        : argumentsForGoal,
      { idempotencyKey },
    );
    if (intent.kind === "goal-preview" && result.outcome !== "waiting")
      throw new WebApiError(200, "server.invalid_answer", "invalid_answer");
    return { kind: "write", value: result };
  } catch (error) {
    if (!(error instanceof WebApiError) || error.kind !== "problem")
      throw error;
    if (error.status === 409 && error.code === "goal.check_changed")
      return { kind: "goal-changed" };
    if (
      intent.kind !== "goal-preview" ||
      error.status !== 422 ||
      error.code !== "validation.failed"
    )
      throw error;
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
    return preview.revision === revision
      ? { kind: "goal-preview", preview }
      : { kind: "goal-changed" };
  }
}

async function decide(
  scope: InboxScope,
  intent: Extract<InboxIntent, { kind: "decision" }>,
  idempotencyKey: string,
) {
  const { request, targetId, operation, bound, fields, undo, retry } = intent;
  if (operation === "confirm_goal") changed();
  const row = await readFocusedRequest(scope.namespace, request);
  if (row.target.id !== targetId) changed();
  const authorized = row.decisions.find(
    (decision) =>
      decision.operation === operation && sameBinding(decision.bound, bound),
  );
  if (authorized && requiresInboxHandoff(authorized)) changed();

  const taskDecision =
    operation === "accept_task" ||
    operation === "return_task" ||
    operation === "decline_task";
  const knowledgeDecision =
    operation === "approve_knowledge" || operation === "decline_knowledge";
  const goalProposal =
    operation === "approve_goal" ||
    (operation === "decline_goal" && "proposals" in row.words);
  if (taskDecision && bound.task !== row.target.id) changed();
  if (goalProposal && bound.goal !== row.target.id) changed();
  const open = row.state === "open";
  const review =
    open && (taskDecision || knowledgeDecision || goalProposal)
      ? await readInboxReview(scope.namespace, row)
      : undefined;
  const proposal =
    review?.kind === "knowledge"
      ? review.proposals.find(
          ({ id, change }) =>
            id === bound.proposal && change.hash === bound.hash,
        )
      : undefined;
  const resolvedRetry =
    retry &&
    row.state === "resolved" &&
    row.resolution.decision === operation &&
    sameBinding(row.resolution.bound, bound);
  const proposalRetry =
    retry &&
    proposal &&
    (operation === "approve_knowledge"
      ? proposal.state === "approved" && !proposal.rule_change
      : operation === "decline_knowledge" && proposal.state === "declined");
  if (!authorized && !resolvedRetry && !proposalRetry) changed();

  if (open && !proposalRetry) {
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
    if (
      knowledgeDecision &&
      (!proposal ||
        !proposal.complete ||
        proposal.state !== "open" ||
        (operation === "approve_knowledge" &&
          (proposal.rule_change || proposal.out_of_date)))
    )
      changed();
    if (!review && operation !== "answer_request" && request.space)
      await readInboxTarget(scope.namespace, row);
  }

  if (authorized && !undo) {
    const entered = {
      ...fields,
      of: fields.of ?? fields.ofKey,
      duplicate_of: fields.duplicate_of ?? fields.duplicateKey,
    };
    const has = (part: string) =>
      Object.hasOwn(entered, part) &&
      Boolean(entered[part as keyof typeof entered]?.trim());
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
    namespace: scope.namespace,
    space: request.space?.slug,
    request: request.id,
  };
  const path = request.space ? "space" : "namespace";
  const { option, text, reason, answer, to, by, timeZone } = fields;
  const options = { idempotencyKey };
  const space = request.space?.slug;
  const goal = { ...base, goal: bound.goal };
  const task = {
    namespace: scope.namespace,
    space,
    task: bound.task,
    version: bound.version,
  };
  const proposalInput = {
    namespace: scope.namespace,
    space,
    proposal: bound.proposal,
    hash: bound.hash,
  };

  switch (operation) {
    case "answer_request": {
      if (
        option !== undefined &&
        (!("options" in row.words) ||
          !row.words.options.some((item) => item.id === option))
      )
        changed();

      const endpoint = requestWrites.answer_request[path];
      return call(
        endpoint,
        endpoint.input.parse({
          ...base,
          version: bound.version,
          ...(undo
            ? { undo: true }
            : option !== undefined
              ? { option, hold: true }
              : { text }),
        }),
        options,
      );
    }
    case "approve_request":
      return call(
        requestWrites.approve_request[path],
        requestWrites.approve_request[path].input.parse({
          ...base,
          version: bound.version,
        }),
        options,
      );
    case "decline_request":
      return call(
        requestWrites.decline_request[path],
        requestWrites.decline_request[path].input.parse({
          ...base,
          version: bound.version,
          reason: reason || undefined,
        }),
        options,
      );
    case "accept_task":
      return call(
        targetWrites.accept_task,
        targetWrites.accept_task.input.parse(task),
        options,
      );
    case "return_task":
      return call(
        targetWrites.return_task,
        targetWrites.return_task.input.parse({
          ...task,
          reason,
          tag: fields.tag,
        }),
        options,
      );
    case "decline_task": {
      if (!space) changed();
      let of = fields.of;
      if (fields.ofKey) {
        const duplicate = await call(getTask, {
          namespace: scope.namespace,
          space,
          task: fields.ofKey,
        });
        if (
          duplicate.key !== fields.ofKey ||
          duplicate.space.id !== row.space?.id ||
          duplicate.id === bound.task
        )
          changed();
        of = duplicate.id;
      }
      return call(
        targetWrites.decline_task,
        targetWrites.decline_task.input.parse({ ...task, reason, of }),
        options,
      );
    }
    case "approve_knowledge":
      return call(
        targetWrites.approve_knowledge,
        targetWrites.approve_knowledge.input.parse(proposalInput),
        options,
      );
    case "decline_knowledge": {
      if (!space) changed();
      let duplicate_of = fields.duplicate_of;
      if (fields.duplicateKey) {
        const duplicate = await call(getKnowledge, {
          namespace: scope.namespace,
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
      return call(
        targetWrites.decline_knowledge,
        targetWrites.decline_knowledge.input.parse({
          ...proposalInput,
          reason,
          duplicate_of,
          text,
        }),
        options,
      );
    }
    case "approve_goal":
      return call(
        targetWrites.approve_goal,
        targetWrites.approve_goal.input.parse({
          ...goal,
          version: bound.version,
        }),
        options,
      );
    case "not_yet_goal":
      return call(
        targetWrites.not_yet_goal,
        targetWrites.not_yet_goal.input.parse({ ...goal, reason }),
        options,
      );
    case "accept_goal":
      return call(
        targetWrites.accept_goal,
        targetWrites.accept_goal.input.parse(goal),
        options,
      );
    case "decline_goal":
      return call(
        targetWrites.decline_goal,
        targetWrites.decline_goal.input.parse({
          ...goal,
          reason: reason || undefined,
        }),
        options,
      );
    case "answer_goal":
      return call(
        targetWrites.answer_goal,
        targetWrites.answer_goal.input.parse({ ...goal, answer }),
        options,
      );
    case "ack_goal":
    case "ack_request": {
      if (!by || !timeZone) changed();
      if (!retry && (await call(getProfile, {})).time_zone !== timeZone)
        changed();
      const settings = { ...options, timeZone };
      if (operation === "ack_goal")
        return call(
          targetWrites.ack_goal,
          targetWrites.ack_goal.input.parse({ ...goal, by }),
          settings,
        );
      const endpoint = requestWrites.ack_request[path];
      return call(endpoint, endpoint.input.parse({ ...base, by }), settings);
    }
    case "reassign_request":
    case "hand_off_request": {
      if (
        !row.deciders?.some(({ id }) => id === to) ||
        (operation === "reassign_request" && !space)
      )
        changed();
      const endpoint = requestWrites[operation][path];
      return call(
        endpoint,
        endpoint.input.parse({ ...base, to, reason }),
        options,
      );
    }
    case "ok_agent":
      changed();
      break;
    case "decline_agent":
      if (bound.space !== request.space?.id) changed();
      return call(
        targetWrites.decline_agent,
        targetWrites.decline_agent.input.parse({
          namespace: scope.namespace,
          agent: bound.agent,
          space: bound.space,
        }),
        options,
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
  return (
    left.operation === "not_me_knowledge" &&
    right.operation === "not_me_knowledge" &&
    left.entry.id === right.entry.id &&
    left.version === right.version &&
    left.mark === right.mark
  );
}

async function reverseDecision(
  scope: InboxScope,
  intent: Extract<InboxIntent, { kind: "not-me" }>,
  idempotencyKey: string,
) {
  const { source, target, phase, space, preview } = intent;
  let candidates: (NotMe | null | undefined)[];
  if ("update" in source) {
    const update = await call(getInboxUpdate, {
      namespace: scope.namespace,
      update: source.update,
    });
    if (
      update.id !== source.update ||
      update.account ||
      (update.org && update.org.id !== scope.namespaceId) ||
      (update.space?.id ?? null) !== (space?.id ?? null) ||
      (update.space?.slug ?? null) !== (space?.slug ?? null)
    )
      changed();
    candidates = [update.not_me];
  } else {
    const row = await readFocusedRequest(scope.namespace, source.request);
    if (
      (row.space?.id ?? null) !== (space?.id ?? null) ||
      (row.space?.slug ?? null) !== (space?.slug ?? null)
    )
      changed();
    candidates = [
      row.resolution?.not_me,
      row.acknowledged?.not_me,
      ...row.hand_offs.map(({ not_me }) => not_me),
    ];
  }
  const exact = candidates.find(
    (candidate) => candidate && sameTarget(candidate, target),
  );
  if (
    !exact ||
    (exact.state === "held" && phase !== "hold" && phase !== "undo")
  )
    changed();
  if (exact.state === "voided" && phase !== "confirm") changed();

  const namespace = scope.namespace;
  const options = { idempotencyKey };
  if (exact.operation === "not_me_knowledge") {
    if (!space || (phase !== "preview" && phase !== "confirm")) changed();
    const endpoint = targetWrites.not_me_knowledge;
    return call(
      endpoint,
      endpoint.input.parse({
        namespace,
        space: space.slug,
        entry: exact.entry.id,
        ...(exact.version === undefined
          ? { mark: exact.mark }
          : { version: exact.version }),
        ...(phase === "confirm" ? { confirm: true } : {}),
      }),
      options,
    );
  }

  if ((exact.mode === "hold") !== (phase === "hold" || phase === "undo"))
    changed();
  const endpoint = requestWrites.not_me_request[space ? "space" : "namespace"];
  return call(
    endpoint,
    endpoint.input.parse({
      namespace,
      space: space?.slug,
      request: exact.request.id,
      decision: exact.decision,
      ...(phase === "hold"
        ? { hold: true }
        : phase === "undo"
          ? { undo: true }
          : phase === "confirm"
            ? { confirm: true, preview }
            : {}),
    }),
    options,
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

export async function submitInbox(
  scope: InboxScope,
  input: InboxIntent,
  key: string,
): Promise<ActionResult<InboxReceipt> & { fieldErrors?: WebApiFieldError[] }> {
  return actionResult(async () => {
    const access = await authorize(scope);
    const intent = intentSchema.safeParse(input);
    const idempotencyKey = z.uuidv7().safeParse(key);
    if (!intent.success || !idempotencyKey.success) changed();
    const write = intent.data;
    const space =
      write.kind === "decision" ||
      write.kind === "goal-preview" ||
      write.kind === "goal-confirm"
        ? write.request.space
        : write.kind === "not-me"
          ? write.space
          : null;
    if (space) {
      if (!access.namespace.permissions.includes("read_content")) changed();
      await readAuthorizedSpace(scope.namespace, space);
    }
    if (write.kind === "goal-preview" || write.kind === "goal-confirm")
      return confirmGoal(scope, write, idempotencyKey.data);
    try {
      const result =
        write.kind === "mark"
          ? await call(
              markInboxRead,
              { namespace: scope.namespace, ...write.body },
              { idempotencyKey: idempotencyKey.data },
            )
          : write.kind === "decision"
            ? await decide(scope, write, idempotencyKey.data)
            : await reverseDecision(scope, write, idempotencyKey.data);
      checkReceipt(write, result);
      if (write.kind === "not-me" && write.phase === "preview")
        throw new WebApiError(200, "server.invalid_answer", "invalid_answer");
      return { kind: "write", value: result };
    } catch (error) {
      if (error instanceof z.ZodError) changed();
      if (
        write.kind === "not-me" &&
        error instanceof WebApiError &&
        error.kind === "problem"
      ) {
        if (
          write.phase === "preview" &&
          error.status === 422 &&
          error.code === "validation.failed" &&
          error.preview
        )
          return { kind: "preview", items: error.preview };
        if (
          write.phase === "confirm" &&
          write.target.operation === "not_me_request" &&
          error.status === 409 &&
          error.code === "request.preview_changed"
        )
          return { kind: "preview-changed", items: error.preview };
      }
      throw error;
    }
  });
}
