"use server";

import { getLocale, getTranslations } from "next-intl/server";
import { z } from "zod";

import { formats } from "@lorebay/ui/format";
import {
  approveKnowledge,
  declineKnowledge,
  dismissKnowledge,
} from "../../api/knowledge";
import { createStepUp } from "../../api/requests";
import { isReleased } from "../../capabilities";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { readFrameTimeZone } from "../../server/frame";
import {
  InvalidDuplicateError,
  resolveKnowledgeDecline,
} from "../../server/knowledge-decline";
import {
  readRuleStepUp,
  resolveRuleStepUpLink,
  type RuleStepUpModel,
} from "../../server/request-step-up";
import { requireViewer } from "../../server/session";
import type { WebMessageKey } from "../../../messages";
import type { ActionResult } from "../../shell/action-result";
import { answerAction } from "./answer-action";

const approveSchema = z.strictObject({
  token: z.string().min(1),
  proposal: z.uuidv7(),
  hash: z.string().min(1),
  stepUpKey: z.uuidv7(),
  approveKey: z.uuidv7(),
  shown: z.array(z.uuidv7()),
  password: z.string().min(1).optional(),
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
  | { kind: "changed"; page: RuleStepUpModel; detail?: string }
  | { kind: "done"; page: RuleStepUpModel }
  | { kind: "recorded_refresh_failed" }
  | { kind: "not_found" };

async function runStepUpAction(
  run: () => Promise<RuleStepUpActionOutcome>,
  unavailableKey:
    | "web.requests.stepUp.approveUnavailable"
    | "web.requests.stepUp.declineUnavailable",
): Promise<ActionResult<RuleStepUpActionOutcome>> {
  const t = await getTranslations();
  const unavailable = t(unavailableKey, { brand: t("brand") });
  const result = await answerAction(async () => {
    await requireViewer(await requestAddress());
    const surfaces = await readReleasedSurfaces();
    if (
      !isReleased("step_up", surfaces) ||
      !isReleased("short_links", surfaces)
    ) {
      throw new WebApiError(403, "server.feature_unsupported", "problem");
    }
    return run();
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
): Promise<RuleStepUpModel | undefined> {
  try {
    return await readRuleStepUp(token, { allowClosed: true, shown });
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

async function changedOutcome(
  token: string,
  shown: readonly string[],
  error: WebApiError,
): Promise<RuleStepUpActionOutcome> {
  const page = await rereadAfterChange(token, shown);
  if (!page) return { kind: "not_found" };
  return error.status === 409
    ? { kind: "changed", page, detail: error.detail }
    : { kind: "changed", page };
}

async function rereadAfterDecision(
  token: string,
  shown: readonly string[],
): Promise<RuleStepUpActionOutcome> {
  try {
    const page = await readRuleStepUp(token, { allowClosed: true, shown });
    return page ? { kind: "done", page } : { kind: "not_found" };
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

export async function approveRuleAction(
  input: z.input<typeof approveSchema>,
): Promise<ActionResult<RuleStepUpActionOutcome>> {
  const checked = approveSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { token, proposal, hash, stepUpKey, approveKey, shown, password } =
    checked.data;

  return runStepUpAction(async () => {
    const link = await resolveOrNotFound(token);
    if (!link) return { kind: "not_found" };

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
      if (!(error instanceof WebApiError)) throw error;
      if (isChangedOrGone(error)) {
        return changedOutcome(token, shown, error);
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
      throw error;
    }

    try {
      const answer = await call(
        approveKnowledge,
        {
          namespace: link.namespaceId,
          space: link.spaceId,
          proposal,
          hash,
        },
        { idempotencyKey: approveKey },
      );
      if (answer.outcome === "waiting") return { kind: "password" };
    } catch (error) {
      if (error instanceof WebApiError && isChangedOrGone(error)) {
        return changedOutcome(token, shown, error);
      }
      throw error;
    }

    return rereadAfterDecision(token, shown);
  }, "web.requests.stepUp.approveUnavailable");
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
    const link = await resolveOrNotFound(token);
    if (!link) return { kind: "not_found" };

    try {
      if (dismiss) {
        await call(
          dismissKnowledge,
          {
            namespace: link.namespaceId,
            space: link.spaceId,
            proposal,
          },
          { idempotencyKey },
        );
      } else {
        const decline = await resolveKnowledgeDecline({
          namespace: link.namespaceId,
          space: link.spaceId,
          selectedId,
          text,
        });
        await call(
          declineKnowledge,
          {
            namespace: link.namespaceId,
            space: link.spaceId,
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
  }, "web.requests.stepUp.declineUnavailable");
}
