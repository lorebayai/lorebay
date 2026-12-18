"use server";

import { z } from "zod";

import {
  addMember,
  changeMember,
  removeMember,
  spaceRole,
  type SpaceMemberWrite,
} from "../../api/space-members";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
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
  role: spaceRole,
  idempotencyKey: z.uuidv7(),
});

const changeSchema = z.strictObject({
  namespace: liveSlug,
  space: liveSlug,
  member: usernameSegment,
  role: spaceRole,
  idempotencyKey: z.uuidv7(),
});

const removeSchema = z.strictObject({
  namespace: liveSlug,
  space: liveSlug,
  member: usernameSegment,
  confirm: z.literal(true).optional(),
  idempotencyKey: z.uuidv7(),
});

const previewAgentItem = z.object({
  kind: z.literal("agent"),
  agent_id: z.string(),
  agent_name: z.string(),
  tasks_canceled: z.number().int().nonnegative(),
  planned_tasks_returned: z.number().int().nonnegative(),
  requests_withdrawn: z.number().int().nonnegative(),
});

const previewRequestsItem = z.object({
  kind: z.literal("requests"),
  count: z.number().int().nonnegative(),
  recipient: z.object({
    id: z.string(),
    username: z.string(),
    name: z.string(),
  }),
});

export type RemovalPreviewAgent = Omit<
  z.infer<typeof previewAgentItem>,
  "kind"
>;

export type RemovalPreviewRequests = Omit<
  z.infer<typeof previewRequestsItem>,
  "kind"
>;

/** Structured consequences returned before removing a member from a space. */
export type RemovalPreview = {
  agents: RemovalPreviewAgent[];
  requests: RemovalPreviewRequests[];
};

/** The result of removing a member, or the server preview awaiting confirmation. */
export type MemberRemovalAnswer =
  { kind: "removed" } | ({ kind: "preview" } & RemovalPreview);

const unavailableMessage =
  "Lorebay couldn’t get the result of this change. Try again.";

async function ensureMembersPageReleased(): Promise<void> {
  await requireViewer(await requestAddress());
  if (!isReleased("space_pages", await readReleasedSurfaces())) {
    throw new WebApiError(
      403,
      "access.denied",
      "problem",
      "This space’s Members page is unavailable.",
    );
  }
}

function formatActionFailure(result: {
  code: string;
  detail?: string;
  fieldErrors?: readonly { field: string; detail: string }[];
}): ActionResult<never> {
  return {
    ok: false,
    code: result.code,
    detail: result.fieldErrors?.[0]?.detail ?? result.detail,
  };
}

function invalidPreviewError(): WebApiError {
  return new WebApiError(422, "server.invalid_answer", "invalid_answer");
}

function parseRemovalPreview(preview: unknown): RemovalPreview {
  if (!Array.isArray(preview)) throw invalidPreviewError();

  const agents: RemovalPreviewAgent[] = [];
  const requests: RemovalPreviewRequests[] = [];

  for (const item of preview) {
    if (typeof item === "string") continue;
    if (typeof item !== "object" || item === null || Array.isArray(item)) {
      throw invalidPreviewError();
    }
    const kind = (item as { kind?: unknown }).kind;
    if (typeof kind !== "string") throw invalidPreviewError();

    if (kind === "agent") {
      const parsed = previewAgentItem.safeParse(item);
      if (!parsed.success) throw invalidPreviewError();
      const {
        agent_id,
        agent_name,
        tasks_canceled,
        planned_tasks_returned,
        requests_withdrawn,
      } = parsed.data;
      agents.push({
        agent_id,
        agent_name,
        tasks_canceled,
        planned_tasks_returned,
        requests_withdrawn,
      });
      continue;
    }

    if (kind === "requests") {
      const parsed = previewRequestsItem.safeParse(item);
      if (!parsed.success) throw invalidPreviewError();
      const { count, recipient } = parsed.data;
      requests.push({ count, recipient });
    }
  }

  return { agents, requests };
}

/** Adds an organization member to a space at the given role. */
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

/** Changes a current member's role in a space. */
export async function changeMemberAction(
  input: z.input<typeof changeSchema>,
): Promise<ActionResult<SpaceMemberWrite>> {
  const checked = changeSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...payload } = checked.data;
  const result = await answerAction(async () => {
    await ensureMembersPageReleased();
    return call(changeMember, payload, { idempotencyKey });
  }, unavailableMessage);
  return result.ok ? result : formatActionFailure(result);
}

/** Previews or confirms removing a member from a space. */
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
      if (
        payload.confirm ||
        !(error instanceof WebApiError) ||
        error.kind !== "problem" ||
        error.status !== 422 ||
        !error.fieldErrors?.some(({ field }) => field === "confirm")
      ) {
        throw error;
      }
      return {
        kind: "preview",
        ...parseRemovalPreview(error.preview),
      };
    }
  }, unavailableMessage);
  return result.ok ? result : formatActionFailure(result);
}
