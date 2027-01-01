"use server";

import { host } from "@host";
import { getLocale, getTranslations } from "next-intl/server";
import { cookies } from "next/headers";
import { z } from "zod";

import { formats } from "@lorebay/ui/format";
import {
  approveKnowledge,
  declineKnowledge,
  dismissKnowledge,
} from "../../api/knowledge";
import { goalEdits, type StepUpEditReview } from "../../api/decision-review";
import { goalEditReview } from "../../api/goals";
import { requestWrites, targetWrites } from "../../api/inbox-decisions";
import { createStepUp } from "../../api/requests";
import { isReleased } from "../../capabilities";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { freshChallengeCookie } from "../../server/fresh-challenge";
import { readFrameTimeZone } from "../../server/frame";
import {
  rereadGoalLinkStepUp,
  resolveGoalDecisionLink,
} from "../../server/goal-link-step-up";
import {
  InvalidDuplicateError,
  resolveKnowledgeDecline,
} from "../../server/knowledge-decline";
import {
  readRuleStepUp,
  resolveRuleStepUpLink,
  type RequestStepUpModel,
} from "../../server/request-step-up";
import { sessionRefusalAddress, requireViewer } from "../../server/session";
import type { WebMessageKey } from "../../../messages";
import {
  newIdempotencyKey,
  type ActionResult,
} from "../../shell/action-result";
import { answerAction } from "./answer-action";

const approveSchema = z.strictObject({
  token: z.string().min(1),
  viewerId: z.string().min(1),
  proposal: z.uuidv7(),
  hash: z.string().min(1),
  stepUpKey: z.uuidv7(),
  approveKey: z.uuidv7(),
  shown: z.array(z.uuidv7()),
  password: z.string().min(1).optional(),
  resumed: z.boolean().optional(),
});

const rereadSchema = z.strictObject({
  token: z.string().min(1),
  goalLink: z.literal(true).optional(),
  shown: z.array(z.uuidv7()),
});

const declineSchema = z.strictObject({
  token: z.string().min(1),
  proposal: z.uuidv7(),
  hash: z.string().min(1),
  idempotencyKey: z.uuidv7(),
  shown: z.array(z.uuidv7()),
  dismiss: z.boolean(),
  selectedId: z.string().nullable(),
  text: z.string().optional(),
});

export type RuleStepUpActionOutcome =
  | { kind: "password" }
  | {
      kind: "sign_in";
      viewerId: string;
      key: string;
      stage: "step_up" | "decision";
    }
  | { kind: "other_account" }
  | { kind: "not_recorded" }
  | { kind: "unknown_outcome" }
  | {
      kind: "refused_refresh_failed";
      detail?: string;
      messageKey?: WebMessageKey;
    }
  | { kind: "redirect"; href: string }
  | {
      kind: "refused";
      code: string;
      detail?: string;
      retryAtLabel?: string;
    }
  | {
      kind: "decline_refused";
      detail?: string;
      messageKey?: WebMessageKey;
    }
  | {
      kind: "changed";
      page: RequestStepUpModel;
      detail?: string;
      messageKey?: WebMessageKey;
    }
  | { kind: "done"; page: RequestStepUpModel }
  | { kind: "recorded_refresh_failed" }
  | { kind: "not_found" };

async function runStepUpAction(
  run: (viewerId: string) => Promise<RuleStepUpActionOutcome>,
  unavailableKey:
    | "web.requestStepUp.dialog.approveUnavailable"
    | "web.requestStepUp.dialog.declineUnavailable"
    | "web.goalStepUp.approveUnavailable"
    | "web.goalStepUp.decisionApproveUnavailable"
    | "web.goalStepUp.declineUnavailable",
  expectedViewerId?: string,
): Promise<ActionResult<RuleStepUpActionOutcome>> {
  const t = await getTranslations();
  const unavailable = t(unavailableKey, { brand: t("brand") });
  const result = await answerAction<RuleStepUpActionOutcome>(async () => {
    const viewer = await requireViewer(await requestAddress());
    if (expectedViewerId && viewer.userId !== expectedViewerId) {
      return { kind: "other_account" };
    }
    return run(viewer.userId);
  }, unavailable);
  if (result.ok) return result;
  return {
    ok: false,
    code: result.code,
    detail: result.detail ?? unavailable,
    messageKey: result.messageKey,
  };
}

async function rereadAfterChange(
  token: string,
  shown: readonly string[],
  goalLink?: true,
): Promise<
  RequestStepUpModel | { kind: "redirect"; href: string } | undefined
> {
  try {
    return goalLink
      ? await rereadGoalLinkStepUp(token)
      : await readRuleStepUp(token, { allowClosed: true, shown });
  } catch (error) {
    if (
      error instanceof WebApiError &&
      (error.status === 404 || error.status === 403)
    ) {
      return undefined;
    }
    throw error;
  }
}

async function requireStepUpSurfaces() {
  const surfaces = await readReleasedSurfaces();
  if (
    !isReleased("step_up", surfaces) ||
    !isReleased("short_links", surfaces)
  ) {
    throw new WebApiError(403, "server.feature_unsupported", "problem");
  }
}

async function sessionRedirect(
  error: unknown,
): Promise<Extract<RuleStepUpActionOutcome, { kind: "redirect" }> | undefined> {
  const cleanReturn = new URL(await requestAddress(), "http://localhost");
  cleanReturn.searchParams.delete("resume");
  const destination = sessionRefusalAddress(
    host.bases,
    error,
    `${cleanReturn.pathname}${cleanReturn.search}`,
  );
  return destination ? { kind: "redirect", href: destination.href } : undefined;
}

async function changedOutcome(
  token: string,
  shown: readonly string[],
  error: WebApiError | undefined,
  goalLink?: true,
): Promise<RuleStepUpActionOutcome> {
  const goalChanged =
    !error ||
    error.code === "goal.version_changed" ||
    (goalLink &&
      (error.code === "goal.check_changed" || error.code === "goal.not_ready"));
  const changedRefusal = goalChanged
    ? { messageKey: "web.goalStepUp.goalChanged" as const }
    : error.status === 409 && error.detail
      ? { detail: error.detail }
      : {};
  const failedRefreshRefusal = goalChanged
    ? { messageKey: "web.goalStepUp.goalChangedRefreshFailed" as const }
    : error.status === 409 && error.detail
      ? { detail: error.detail }
      : {};
  try {
    const page = await rereadAfterChange(token, shown, goalLink);
    if (!page) return { kind: "not_found" };
    if (page.kind === "redirect") return page;
    if (goalLink && page.kind === "goal" && !page.preview)
      return { kind: "changed", page };
    return goalChanged || error.status === 409
      ? { kind: "changed", page, ...changedRefusal }
      : { kind: "changed", page };
  } catch (readError) {
    const redirectOutcome = await sessionRedirect(readError);
    if (redirectOutcome) return redirectOutcome;
    // Keep the write refusal intact when the follow-up read fails.
    return {
      kind: "refused_refresh_failed",
      ...failedRefreshRefusal,
    };
  }
}

async function rereadAfterDecision(
  token: string,
  shown: readonly string[],
  goalLink?: true,
): Promise<RuleStepUpActionOutcome> {
  try {
    const page = await rereadAfterChange(token, shown, goalLink);
    return page?.kind === "redirect"
      ? page
      : page
        ? { kind: "done", page }
        : { kind: "not_found" };
  } catch (error) {
    if (
      error instanceof WebApiError &&
      (error.status === 404 || error.status === 403)
    ) {
      return { kind: "not_found" };
    }
    return { kind: "recorded_refresh_failed" };
  }
}

function isChangedOrGone(error: WebApiError): boolean {
  return (
    error.status === 409 ||
    error.code === "not_found.generic" ||
    error.code === "access.role_not_allowed"
  );
}

async function resolveOrNotFound(token: string) {
  try {
    return await resolveRuleStepUpLink(token);
  } catch (error) {
    if (
      error instanceof WebApiError &&
      (error.status === 404 || error.status === 403)
    ) {
      return undefined;
    }
    throw error;
  }
}

async function stepUpRefusal(
  error: unknown,
  {
    token,
    shown,
    password,
    viewerId,
    stepUpKey,
    goalLink,
  }: {
    token: string;
    shown: readonly string[];
    password?: string;
    viewerId: string;
    stepUpKey: string;
    goalLink?: true;
  },
): Promise<RuleStepUpActionOutcome> {
  if (!(error instanceof WebApiError)) throw error;
  if (error.kind === "unreachable") return { kind: "unknown_outcome" };
  if (isChangedOrGone(error)) {
    return changedOutcome(token, shown, error, goalLink);
  }
  if (error.code === "session.fresh_sign_in_required") {
    const challenge = freshChallengeCookie(error);
    if (challenge) (await cookies()).set(challenge);
    return { kind: "sign_in", viewerId, key: stepUpKey, stage: "step_up" };
  }
  const passwordField = error.fieldErrors?.find(
    ({ field }) => field === "password",
  );
  if (
    error.status === 422 &&
    error.code === "validation.failed" &&
    passwordField
  ) {
    if (!password) return { kind: "password" };
    return {
      kind: "refused",
      code: error.code,
      detail: passwordField.detail || error.detail,
    };
  }
  if (error.status === 422 && error.code === "step_up.password_mismatch") {
    return { kind: "refused", code: error.code, detail: error.detail };
  }
  if (error.status === 429 && error.code === "sign_in.locked") {
    const [locale, timeZone] = await Promise.all([
      getLocale(),
      readFrameTimeZone(),
    ]);
    const retryAtLabel = error.retryAt
      ? formats(locale, timeZone).time(error.retryAt)
      : undefined;
    return {
      kind: "refused",
      code: error.code,
      detail: error.detail,
      retryAtLabel,
    };
  }
  const redirectOutcome = await sessionRedirect(error);
  if (redirectOutcome) return redirectOutcome;
  throw error;
}

export async function approveRuleAction(
  input: z.input<typeof approveSchema>,
): Promise<ActionResult<RuleStepUpActionOutcome>> {
  const checked = approveSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { token, proposal, hash, stepUpKey, approveKey, shown, password } =
    checked.data;

  return runStepUpAction(
    async (viewerId) => {
      let link;
      try {
        await requireStepUpSurfaces();
        link = await resolveOrNotFound(token);
      } catch (error) {
        if (error instanceof WebApiError && error.kind === "unreachable") {
          return { kind: "unknown_outcome" };
        }
        throw error;
      }
      if (!link?.spaceId) return { kind: "not_found" };
      const spaceId = link.spaceId;

      try {
        await call(
          createStepUp,
          {
            namespace: link.namespaceId,
            request: link.requestId,
            decision: "approve",
            proposal,
            hash,
            ...(password ? { password } : {}),
          },
          { idempotencyKey: stepUpKey },
        );
      } catch (error) {
        return stepUpRefusal(error, {
          token,
          shown,
          password,
          viewerId,
          stepUpKey,
        });
      }

      try {
        const answer = await call(
          approveKnowledge,
          {
            namespace: link.namespaceId,
            space: spaceId,
            proposal,
            hash,
          },
          { idempotencyKey: approveKey },
        );
        if (answer.outcome === "waiting") {
          return checked.data.resumed
            ? { kind: "not_recorded" }
            : { kind: "password" };
        }
      } catch (error) {
        if (error instanceof WebApiError && error.kind === "unreachable") {
          return { kind: "unknown_outcome" };
        }
        if (error instanceof WebApiError && isChangedOrGone(error)) {
          return changedOutcome(token, shown, error);
        }
        const redirectOutcome = await sessionRedirect(error);
        if (redirectOutcome) return redirectOutcome;
        throw error;
      }

      return rereadAfterDecision(token, shown);
    },
    "web.requestStepUp.dialog.approveUnavailable",
    checked.data.viewerId,
  );
}

export async function rereadRuleStepUpAction(
  input: z.input<typeof rereadSchema>,
): Promise<
  ActionResult<
    RequestStepUpModel | { kind: "redirect"; href: string } | undefined
  >
> {
  const checked = rereadSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const t = await getTranslations();
  const unavailable = t("web.stepUp.refreshUnavailable");
  return answerAction(async () => {
    await requireViewer(await requestAddress());
    await requireStepUpSurfaces();
    return rereadAfterChange(
      checked.data.token,
      checked.data.shown,
      checked.data.goalLink,
    );
  }, unavailable);
}

export async function declineRuleAction(
  input: z.input<typeof declineSchema>,
): Promise<ActionResult<RuleStepUpActionOutcome>> {
  const checked = declineSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const {
    token,
    proposal,
    hash,
    idempotencyKey,
    shown,
    dismiss,
    selectedId,
    text,
  } = checked.data;

  return runStepUpAction(async () => {
    await requireStepUpSurfaces();
    const link = await resolveOrNotFound(token);
    if (!link?.spaceId) return { kind: "not_found" };
    const spaceId = link.spaceId;

    try {
      if (dismiss) {
        await call(
          dismissKnowledge,
          {
            namespace: link.namespaceId,
            space: spaceId,
            proposal,
          },
          { idempotencyKey },
        );
      } else {
        const decline = await resolveKnowledgeDecline({
          namespace: link.namespaceId,
          space: spaceId,
          selectedId,
          text,
        });
        await call(
          declineKnowledge,
          {
            namespace: link.namespaceId,
            space: spaceId,
            proposal,
            hash,
            ...decline,
          },
          { idempotencyKey, channel: "step-up" },
        );
      }
    } catch (error) {
      if (error instanceof WebApiError && isChangedOrGone(error)) {
        return changedOutcome(token, shown, error);
      }
      if (error instanceof InvalidDuplicateError) {
        return {
          kind: "decline_refused",
          detail: error.detail,
          messageKey: error.messageKey,
        };
      }
      if (
        error instanceof WebApiError &&
        error.status === 422 &&
        error.code === "validation.failed"
      ) {
        return { kind: "decline_refused", detail: error.detail };
      }
      throw error;
    }

    return rereadAfterDecision(token, shown);
  }, "web.requestStepUp.dialog.declineUnavailable");
}

async function resolveGoalTarget(token: string, goal: string, goalLink?: true) {
  if (!goalLink) {
    const link = await resolveOrNotFound(token);
    return (
      link?.spaceId && {
        namespace: link.namespaceId,
        space: link.spaceId,
        request: link.requestId,
        goal,
      }
    );
  }
  try {
    const link = await resolveGoalDecisionLink(token);
    return link?.input.goal === goal
      ? { ...link.input, request: undefined }
      : undefined;
  } catch (error) {
    if (
      error instanceof WebApiError &&
      (error.status === 403 || error.status === 404)
    )
      return undefined;
    throw error;
  }
}

const confirmGoalSchema = z.strictObject({
  token: z.string().min(1),
  goalLink: z.literal(true).optional(),
  viewerId: z.string().min(1),
  goal: z.uuidv7(),
  revision: z.int().positive(),
  passes: z.array(z.string()),
  stepUpKey: z.uuidv7(),
  confirmKey: z.uuidv7(),
  password: z.string().min(1).optional(),
  resumed: z.boolean().optional(),
});
export async function confirmGoalAction(
  input: z.input<typeof confirmGoalSchema>,
): Promise<ActionResult<RuleStepUpActionOutcome>> {
  const checked = confirmGoalSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const {
    token,
    goalLink,
    goal,
    revision,
    passes,
    stepUpKey,
    confirmKey,
    password,
    resumed,
  } = checked.data;
  return runStepUpAction(
    async (viewerId) => {
      let link;
      try {
        await requireStepUpSurfaces();
        link = await resolveGoalTarget(token, goal, goalLink);
      } catch (error) {
        if (error instanceof WebApiError && error.kind === "unreachable") {
          return { kind: "unknown_outcome" };
        }
        throw error;
      }
      if (!link) return { kind: "not_found" };
      if (link.request || passes.length) {
        const verification = link.request
          ? { namespace: link.namespace, request: link.request }
          : { namespace: link.namespace, space: link.space, goal: link.goal };
        try {
          await call(
            createStepUp,
            {
              ...verification,
              decision: "confirm",
              ...(password ? { password } : {}),
            },
            { idempotencyKey: stepUpKey },
          );
        } catch (error) {
          return stepUpRefusal(error, {
            token,
            shown: [],
            password,
            viewerId,
            stepUpKey,
            goalLink,
          });
        }
      }
      try {
        const answer = await call(
          targetWrites.confirm_goal,
          {
            ...link,
            revision,
            passes,
            confirm: true,
          },
          {
            idempotencyKey: confirmKey,
            ...(goalLink ? { channel: "step-up" } : {}),
          },
        );
        if (answer.outcome === "waiting") {
          if (goalLink && passes.length === 0)
            return await changedOutcome(token, [], undefined, goalLink);
          return { kind: resumed ? "not_recorded" : "password" };
        }
      } catch (error) {
        if (error instanceof WebApiError && error.kind === "unreachable")
          return { kind: "unknown_outcome" };
        if (error instanceof WebApiError && isChangedOrGone(error))
          return changedOutcome(token, [], error, goalLink);
        const moved = await sessionRedirect(error);
        if (moved) return moved;
        throw error;
      }
      return rereadAfterDecision(token, [], goalLink);
    },
    "web.goalStepUp.approveUnavailable",
    checked.data.viewerId,
  );
}
const notYetGoalSchema = z.strictObject({
  token: z.string().min(1),
  goalLink: z.literal(true).optional(),
  goal: z.uuidv7(),
  revision: z.int().positive(),
  reason: z.string().trim().min(1),
  idempotencyKey: z.uuidv7(),
});
export async function notYetGoalAction(
  input: z.input<typeof notYetGoalSchema>,
): Promise<ActionResult<RuleStepUpActionOutcome>> {
  const checked = notYetGoalSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { token, goalLink, goal, revision, reason, idempotencyKey } =
    checked.data;
  return runStepUpAction(async () => {
    await requireStepUpSurfaces();
    const link = await resolveGoalTarget(token, goal, goalLink);
    if (!link) return { kind: "not_found" };
    try {
      await call(
        targetWrites.not_yet_goal,
        {
          ...link,
          revision,
          reason,
        },
        { idempotencyKey, channel: "step-up" },
      );
    } catch (error) {
      if (error instanceof WebApiError && isChangedOrGone(error))
        return changedOutcome(token, [], error, goalLink);
      if (
        error instanceof WebApiError &&
        error.status === 422 &&
        error.code === "validation.failed"
      ) {
        return { kind: "decline_refused", detail: error.detail };
      }
      const moved = await sessionRedirect(error);
      if (moved) return moved;
      throw error;
    }
    return rereadAfterDecision(token, [], goalLink);
  }, "web.goalStepUp.declineUnavailable");
}

const reviewGoalEditsSchema = z.strictObject({
  token: z.string().min(1),
  goal: z.uuidv7(),
  version: z.int().positive(),
  edit: goalEdits,
});

export type GoalEditReviewActionOutcome =
  | { kind: "ok"; review: StepUpEditReview }
  | { kind: "invalid"; detail: string; field?: string }
  | {
      kind: "changed";
      page: RequestStepUpModel;
      detail?: string;
      messageKey?: WebMessageKey;
    }
  | {
      kind: "refused_refresh_failed";
      detail?: string;
      messageKey?: WebMessageKey;
    }
  | { kind: "redirect"; href: string }
  | { kind: "not_found" };

export async function reviewGoalEditsAction(
  input: z.input<typeof reviewGoalEditsSchema>,
): Promise<ActionResult<GoalEditReviewActionOutcome>> {
  const checked = reviewGoalEditsSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { token, goal, version, edit } = checked.data;
  const t = await getTranslations();
  const unavailable = t("web.goalStepUp.editPreviewFailed");
  return answerAction<GoalEditReviewActionOutcome>(async () => {
    await requireViewer(await requestAddress());
    await requireStepUpSurfaces();
    const link = await resolveOrNotFound(token);
    if (!link?.spaceId) return { kind: "not_found" };
    const spaceId = link.spaceId;
    try {
      const review = await call(goalEditReview, {
        namespace: link.namespaceId,
        space: spaceId,
        goal,
        request: link.requestId,
        version,
        ...edit,
      });
      return { kind: "ok", review };
    } catch (error) {
      if (error instanceof WebApiError) {
        if (
          error.code === "validation.failed" ||
          error.code === "goal.decider_not_allowed" ||
          error.code === "goal.unit_mismatch"
        ) {
          const first = error.fieldErrors?.[0];
          return {
            kind: "invalid",
            detail: first?.detail || error.detail || unavailable,
            field: first?.field,
          };
        }
        if (isChangedOrGone(error)) {
          const outcome = await changedOutcome(token, [], error);
          if (
            outcome.kind === "changed" ||
            outcome.kind === "refused_refresh_failed" ||
            outcome.kind === "redirect" ||
            outcome.kind === "not_found"
          ) {
            return outcome;
          }
        }
        const moved = await sessionRedirect(error);
        if (moved) return moved;
      }
      throw error;
    }
  }, unavailable);
}

const approveGoalChangeSchema = z.strictObject({
  token: z.string().min(1),
  viewerId: z.string().min(1),
  goal: z.uuidv7(),
  version: z.int().positive(),
  requiresStepUp: z.boolean(),
  edit: goalEdits.optional(),
  editHash: z.string().min(1).optional(),
  stepUpKey: z.uuidv7(),
  approveKey: z.uuidv7(),
  password: z.string().min(1).optional(),
  resumed: z.boolean().optional(),
});

export async function approveGoalChangeAction(
  input: z.input<typeof approveGoalChangeSchema>,
): Promise<ActionResult<RuleStepUpActionOutcome>> {
  const checked = approveGoalChangeSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const {
    token,
    goal,
    version,
    requiresStepUp,
    edit,
    editHash,
    stepUpKey,
    approveKey,
    password,
    resumed,
  } = checked.data;
  return runStepUpAction(
    async (viewerId) => {
      let link;
      try {
        await requireStepUpSurfaces();
        link = await resolveOrNotFound(token);
      } catch (error) {
        if (error instanceof WebApiError && error.kind === "unreachable") {
          return { kind: "unknown_outcome" };
        }
        throw error;
      }
      if (!link?.spaceId) return { kind: "not_found" };
      const spaceId = link.spaceId;
      if (requiresStepUp) {
        try {
          await call(
            createStepUp,
            {
              namespace: link.namespaceId,
              request: link.requestId,
              decision: "approve",
              version,
              ...(editHash ? { edit_hash: editHash } : {}),
              ...(password ? { password } : {}),
            },
            { idempotencyKey: stepUpKey },
          );
        } catch (error) {
          return stepUpRefusal(error, {
            token,
            shown: [],
            password,
            viewerId,
            stepUpKey,
          });
        }
      }
      try {
        const answer = await call(
          targetWrites.approve_goal,
          {
            namespace: link.namespaceId,
            space: spaceId,
            goal,
            request: link.requestId,
            version,
            ...(edit ?? {}),
          },
          { idempotencyKey: approveKey, channel: "step-up" },
        );
        if (answer.outcome === "waiting") {
          return requiresStepUp
            ? { kind: resumed ? "not_recorded" : "password" }
            : await changedOutcome(
                token,
                [],
                new WebApiError(409, "goal.version_changed", "problem"),
              );
        }
      } catch (error) {
        if (error instanceof WebApiError && error.kind === "unreachable")
          return { kind: "unknown_outcome" };
        if (error instanceof WebApiError && isChangedOrGone(error))
          return changedOutcome(token, [], error);
        const moved = await sessionRedirect(error);
        if (moved) return moved;
        throw error;
      }
      return rereadAfterDecision(token, []);
    },
    "web.goalStepUp.decisionApproveUnavailable",
    checked.data.viewerId,
  );
}

const declineGoalChangeSchema = z.strictObject({
  token: z.string().min(1),
  goal: z.uuidv7(),
  version: z.int().positive(),
  reason: z.string().trim().optional(),
  idempotencyKey: z.uuidv7(),
});

export async function declineGoalChangeAction(
  input: z.input<typeof declineGoalChangeSchema>,
): Promise<ActionResult<RuleStepUpActionOutcome>> {
  const checked = declineGoalChangeSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { token, goal, version, reason, idempotencyKey } = checked.data;
  return runStepUpAction(async () => {
    await requireStepUpSurfaces();
    const link = await resolveOrNotFound(token);
    if (!link?.spaceId) return { kind: "not_found" };
    const spaceId = link.spaceId;
    try {
      await call(
        targetWrites.decline_goal,
        {
          namespace: link.namespaceId,
          space: spaceId,
          goal,
          request: link.requestId,
          version,
          ...(reason ? { reason } : {}),
        },
        { idempotencyKey, channel: "step-up" },
      );
    } catch (error) {
      if (error instanceof WebApiError && isChangedOrGone(error))
        return changedOutcome(token, [], error);
      if (
        error instanceof WebApiError &&
        error.status === 422 &&
        error.code === "validation.failed"
      ) {
        return { kind: "decline_refused", detail: error.detail };
      }
      const moved = await sessionRedirect(error);
      if (moved) return moved;
      throw error;
    }
    return rereadAfterDecision(token, []);
  }, "web.goalStepUp.declineUnavailable");
}

const approveApprovalSchema = z.strictObject({
  token: z.string().min(1),
  viewerId: z.string().min(1),
  version: z.int().positive(),
  preview: z.string().optional(),
  stepUpKey: z.uuidv7(),
  approveKey: z.uuidv7(),
  password: z.string().min(1).optional(),
  resumed: z.boolean().optional(),
});

export async function approveApprovalAction(
  input: z.input<typeof approveApprovalSchema>,
): Promise<ActionResult<RuleStepUpActionOutcome>> {
  const checked = approveApprovalSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { token, version, preview, stepUpKey, approveKey, password, resumed } =
    checked.data;
  return runStepUpAction(
    async (viewerId) => {
      let link;
      try {
        await requireStepUpSurfaces();
        link = await resolveOrNotFound(token);
      } catch (error) {
        if (error instanceof WebApiError && error.kind === "unreachable") {
          return { kind: "unknown_outcome" };
        }
        throw error;
      }
      if (!link) return { kind: "not_found" };
      try {
        await call(
          createStepUp,
          {
            namespace: link.namespaceId,
            request: link.requestId,
            decision: "approve",
            ...(password ? { password } : {}),
          },
          { idempotencyKey: stepUpKey },
        );
      } catch (error) {
        return stepUpRefusal(error, {
          token,
          shown: [],
          password,
          viewerId,
          stepUpKey,
        });
      }
      try {
        const payload = {
          namespace: link.namespaceId,
          request: link.requestId,
          version,
          ...(preview !== undefined ? { preview } : {}),
        };
        const answer = link.spaceId
          ? await call(
              requestWrites.approve_request.space,
              { ...payload, space: link.spaceId },
              { idempotencyKey: approveKey, channel: "step-up" },
            )
          : await call(requestWrites.approve_request.namespace, payload, {
              idempotencyKey: approveKey,
              channel: "step-up",
            });
        if (answer.outcome === "waiting") {
          return { kind: resumed ? "not_recorded" : "password" };
        }
      } catch (error) {
        if (error instanceof WebApiError && error.kind === "unreachable")
          return { kind: "unknown_outcome" };
        if (
          error instanceof WebApiError &&
          error.code === "session.fresh_sign_in_required"
        ) {
          const challenge = freshChallengeCookie(error);
          if (challenge) (await cookies()).set(challenge);
          return {
            kind: "sign_in",
            viewerId,
            key: newIdempotencyKey(),
            stage: "decision",
          };
        }
        if (error instanceof WebApiError && isChangedOrGone(error))
          return changedOutcome(token, [], error);
        const moved = await sessionRedirect(error);
        if (moved) return moved;
        throw error;
      }
      return rereadAfterDecision(token, []);
    },
    "web.requestStepUp.dialog.approveUnavailable",
    checked.data.viewerId,
  );
}

const declineApprovalSchema = z.strictObject({
  token: z.string().min(1),
  version: z.int().positive(),
  reason: z.string().trim().optional(),
  idempotencyKey: z.uuidv7(),
});

export async function declineApprovalAction(
  input: z.input<typeof declineApprovalSchema>,
): Promise<ActionResult<RuleStepUpActionOutcome>> {
  const checked = declineApprovalSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { token, version, reason, idempotencyKey } = checked.data;
  return runStepUpAction(async () => {
    await requireStepUpSurfaces();
    const link = await resolveOrNotFound(token);
    if (!link) return { kind: "not_found" };
    try {
      const payload = {
        namespace: link.namespaceId,
        request: link.requestId,
        version,
        ...(reason ? { reason } : {}),
      };
      if (link.spaceId) {
        await call(
          requestWrites.decline_request.space,
          { ...payload, space: link.spaceId },
          { idempotencyKey, channel: "step-up" },
        );
      } else {
        await call(requestWrites.decline_request.namespace, payload, {
          idempotencyKey,
          channel: "step-up",
        });
      }
    } catch (error) {
      if (error instanceof WebApiError && isChangedOrGone(error))
        return changedOutcome(token, [], error);
      if (
        error instanceof WebApiError &&
        error.status === 422 &&
        error.code === "validation.failed"
      ) {
        return { kind: "decline_refused", detail: error.detail };
      }
      const moved = await sessionRedirect(error);
      if (moved) return moved;
      throw error;
    }
    return rereadAfterDecision(token, []);
  }, "web.requestStepUp.dialog.declineUnavailable");
}
