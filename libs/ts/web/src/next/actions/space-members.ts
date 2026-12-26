"use server";

import { getTranslations } from "next-intl/server";
import { z } from "zod";

import {
  addMember,
  changeMember,
  leaveSpace,
  parseSpaceMemberPreview,
  removeMember,
  spaceRole,
  type SpaceMemberPreview,
  type SpaceMemberWrite,
} from "../../api/space-members";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import type { WebMessageKey } from "../../../messages";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { requireViewer } from "../../server/session";
import type { ActionResult } from "../../shell/action-result";
import { answerAction } from "./answer-action";

const usernameSegment = z
  .string()
  .trim()
  .min(1)
  .refine(
    (value) => !value.includes("/") && value !== "." && value !== "..",
    "Invalid username.",
  );

const addSchema = z.strictObject({
  namespace: liveSlug,
  space: liveSlug,
  person: usernameSegment,
  role: spaceRole.optional(),
  idempotencyKey: z.uuidv7(),
});

const changeSchema = z.strictObject({
  namespace: liveSlug,
  space: liveSlug,
  member: usernameSegment,
  /** The sponsor's ID when `member` is an agent's ID. */
  sponsor: z.uuid().optional(),
  role: spaceRole,
  confirm: z.literal(true).optional(),
  idempotencyKey: z.uuidv7(),
});

const leaveSchema = z.strictObject({
  namespace: liveSlug,
  space: z.uuid(),
  goals: z.record(z.string(), z.string()).optional(),
  requests: z.string().optional(),
  confirm: z.literal(true).optional(),
  idempotencyKey: z.uuidv7(),
});

const removeSchema = z.strictObject({
  namespace: liveSlug,
  space: liveSlug,
  member: usernameSegment,
  confirm: z.literal(true).optional(),
  idempotencyKey: z.uuidv7(),
});

export type MemberChangeAnswer =
  | ({ kind: "changed" } & SpaceMemberWrite)
  | ({ kind: "preview" } & SpaceMemberPreview);

export type MemberRemovalAnswer =
  { kind: "removed" } | ({ kind: "preview" } & SpaceMemberPreview);

export type LeaveSpaceAnswer =
  { kind: "left" } | ({ kind: "preview" } & SpaceMemberPreview);

const unavailableMessage = {
  detail: "Lorebay couldn’t get the result of this change. Try again.",
  messageKey:
    "web.spaceManage.membersAction.unavailable" as const satisfies WebMessageKey,
};

async function ensureMembersPageReleased(): Promise<void> {
  await requireViewer(await requestAddress());
  if (!isReleased("space_pages", await readReleasedSurfaces())) {
    const t = await getTranslations();
    throw new WebApiError(
      403,
      "access.denied",
      "problem",
      t("web.spaceManage.membersAction.membersUnavailable"),
    );
  }
}

function formatActionFailure(result: {
  code: string;
  detail?: string;
  messageCode?: string;
  messageKey?: WebMessageKey;
  fieldErrors?: readonly { field: string; detail: string }[];
}): ActionResult<never> {
  return {
    ok: false,
    code: result.code,
    detail: result.fieldErrors?.[0]?.detail ?? result.detail,
    ...(result.messageCode !== undefined && {
      messageCode: result.messageCode,
    }),
    messageKey: result.messageKey,
  };
}

function invalidPreviewError(): WebApiError {
  return new WebApiError(422, "server.invalid_answer", "invalid_answer");
}

function parseMemberPreview(preview: unknown): SpaceMemberPreview {
  try {
    return parseSpaceMemberPreview(preview);
  } catch {
    throw invalidPreviewError();
  }
}

function isConfirmPreviewError(error: unknown): error is WebApiError {
  return (
    error instanceof WebApiError &&
    error.kind === "problem" &&
    error.status === 422 &&
    Boolean(error.fieldErrors?.some(({ field }) => field === "confirm"))
  );
}

export async function addMemberAction(
  input: z.input<typeof addSchema>,
): Promise<ActionResult<SpaceMemberWrite>> {
  const checked = addSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...payload } = checked.data;
  const result = await answerAction(async () => {
    await ensureMembersPageReleased();
    return call(addMember, payload, { idempotencyKey });
  }, unavailableMessage);
  return result.ok ? result : formatActionFailure(result);
}

export async function changeMemberAction(
  input: z.input<typeof changeSchema>,
): Promise<ActionResult<MemberChangeAnswer>> {
  const checked = changeSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...payload } = checked.data;
  const result = await answerAction(async (): Promise<MemberChangeAnswer> => {
    await ensureMembersPageReleased();
    try {
      const answer = await call(changeMember, payload, { idempotencyKey });
      return { kind: "changed", ...answer };
    } catch (error) {
      if (payload.confirm || !isConfirmPreviewError(error)) {
        throw error;
      }
      return {
        kind: "preview",
        ...parseMemberPreview(error.preview),
      };
    }
  }, unavailableMessage);
  return result.ok ? result : formatActionFailure(result);
}

export async function leaveSpaceAction(
  input: z.input<typeof leaveSchema>,
): Promise<ActionResult<LeaveSpaceAnswer>> {
  const checked = leaveSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...payload } = checked.data;
  const result = await answerAction(async (): Promise<LeaveSpaceAnswer> => {
    await ensureMembersPageReleased();
    try {
      await call(
        leaveSpace,
        {
          namespace: payload.namespace,
          space: payload.space,
          confirm: payload.confirm ?? false,
          ...(payload.goals ? { goals: payload.goals } : {}),
          ...(payload.requests ? { requests: payload.requests } : {}),
        },
        { idempotencyKey },
      );
      return { kind: "left" };
    } catch (error) {
      if (payload.confirm || !isConfirmPreviewError(error)) {
        throw error;
      }
      return {
        kind: "preview",
        ...parseMemberPreview(error.preview),
      };
    }
  }, unavailableMessage);
  return result.ok ? result : formatActionFailure(result);
}

export async function removeMemberAction(
  input: z.input<typeof removeSchema>,
): Promise<ActionResult<MemberRemovalAnswer>> {
  const checked = removeSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...payload } = checked.data;
  const result = await answerAction(async (): Promise<MemberRemovalAnswer> => {
    await ensureMembersPageReleased();
    try {
      await call(
        removeMember,
        {
          namespace: payload.namespace,
          space: payload.space,
          member: payload.member,
          confirm: payload.confirm ?? false,
        },
        { idempotencyKey },
      );
      return { kind: "removed" };
    } catch (error) {
      if (payload.confirm || !isConfirmPreviewError(error)) {
        throw error;
      }
      return {
        kind: "preview",
        ...parseMemberPreview(error.preview),
      };
    }
  }, unavailableMessage);
  return result.ok ? result : formatActionFailure(result);
}
