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
import { resolveKnowledgeDecline } from "../../server/knowledge-decline";
import {
  readRuleStepUp,
  resolveRuleStepUpLink,
  type RuleStepUpModel,
} from "../../server/request-step-up";
import {
  AccountStoreUnreachable,
  endSessionOnRefusal,
  requireViewer,
} from "../../server/session";
import {
  signInUnreachableKey,
  type ActionResult,
} from "../../shell/action-result";

const approveSchema = z.strictObject({
  token: z.string().min(1),
  proposal: z.uuidv7(),
  hash: z.string().min(1),
  stepUpKey: z.uuidv7(),
  approveKey: z.uuidv7(),
  password: z.string().min(1).optional(),
});

const declineSchema = z.strictObject({
  token: z.string().min(1),
  proposal: z.uuidv7(),
  hash: z.string().min(1),
  idempotencyKey: z.uuidv7(),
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
      retryAt?: string;
      retryAtLabel?: string;
    }
  | { kind: "decline_refused"; detail?: string }
  | { kind: "changed"; page: RuleStepUpModel; detail?: string }
  | { kind: "done"; page: RuleStepUpModel }
  | { kind: "not_found" };

async function runStepUpAction(
  run: () => Promise<RuleStepUpActionOutcome>,
  unavailableKey:
    | "web.requests.stepUp.approveUnavailable"
    | "web.requests.stepUp.declineUnavailable",
): Promise<ActionResult<RuleStepUpActionOutcome>> {
  const address = await requestAddress();
  try {
    await requireViewer(address);
    const surfaces = await readReleasedSurfaces();
    if (
      !isReleased("step_up", surfaces) ||
      !isReleased("short_links", surfaces)
    ) {
      return { ok: false, code: "server.feature_unsupported" };
    }
    return { ok: true, value: await run() };
  } catch (error) {
    endSessionOnRefusal(error, address);
    if (error instanceof AccountStoreUnreachable) {
      const t = await getTranslations();
      return {
        ok: false,
        code: "unavailable",
        detail: t("web.requests.stepUp.signInUnreachable"),
        messageKey: signInUnreachableKey,
      };
    }
    if (!(error instanceof WebApiError)) throw error;
    const t = await getTranslations();
    if (error.kind !== "problem" || error.status >= 500) {
      return {
        ok: false,
        code: "unavailable",
        detail: error.detail ?? t(unavailableKey),
      };
    }
    return {
      ok: false,
      code: error.code,
      detail: error.detail ?? t(unavailableKey),
    };
  }
}

async function rereadAfterChange(
  token: string,
): Promise<RuleStepUpModel | undefined> {
  try {
    return await readRuleStepUp(token, { allowClosed: true });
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

function isChangedOrGone(error: WebApiError): boolean {
  return error.status === 409 || error.code === "not_found.generic";
}

export async function approveRuleAction(
  input: z.input<typeof approveSchema>,
): Promise<ActionResult<RuleStepUpActionOutcome>> {
  const checked = approveSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { token, proposal, hash, stepUpKey, approveKey, password } =
    checked.data;

  return runStepUpAction(async () => {
    const link = await resolveRuleStepUpLink(token);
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
        const page = await rereadAfterChange(token);
        return page
          ? { kind: "changed", page, detail: error.detail }
          : { kind: "not_found" };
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
          retryAt: error.retryAt,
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
        const page = await rereadAfterChange(token);
        return page
          ? { kind: "changed", page, detail: error.detail }
          : { kind: "not_found" };
      }
      throw error;
    }

    const page = await rereadAfterChange(token);
    return page ? { kind: "done", page } : { kind: "not_found" };
  }, "web.requests.stepUp.approveUnavailable");
}

export async function declineRuleAction(
  input: z.input<typeof declineSchema>,
): Promise<ActionResult<RuleStepUpActionOutcome>> {
  const checked = declineSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { token, proposal, hash, idempotencyKey, dismiss, selectedId, text } =
    checked.data;

  return runStepUpAction(async () => {
    const link = await resolveRuleStepUpLink(token);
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
        const page = await rereadAfterChange(token);
        return page
          ? { kind: "changed", page, detail: error.detail }
          : { kind: "not_found" };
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

    const page = await rereadAfterChange(token);
    return page ? { kind: "done", page } : { kind: "not_found" };
  }, "web.requests.stepUp.declineUnavailable");
}
