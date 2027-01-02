"use server";

import { host } from "@host";
import { cookies } from "next/headers";
import { redirect, RedirectType } from "next/navigation";
import { z } from "zod";
import { getLocale } from "next-intl/server";

import messages from "../../../messages/en/people.json";
import {
  changePerson,
  parsePersonRemovalPreview,
  removePerson,
  type PersonRemovalPreview,
} from "../../api/people";
import { isReleased } from "../../capabilities";
import { releasedRoles, type RoleChange } from "../../host";
import { liveSlug } from "../../live/scope";
import { routePath } from "../../routes";
import { withPageQuery } from "../../routes/web-address";
import { requestAddress, webAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { freshChallengeCookie } from "../../server/fresh-challenge";
import { readNamespaces } from "../../server/namespace";
import { endSessionOnRefusal, requireViewer } from "../../server/session";
import type { ActionResult } from "../../shell/action-result";
import { answerAction } from "./answer-action";
import {
  isConfirmPreviewError,
  isPreviewChangedError,
  parseConfirmPreview,
  previewConfirmation,
} from "./confirm-preview";

const unavailableMessage = {
  detail: "Lorebay couldn’t get the result of this change. Try again.",
  messageKey: "web.people.action.unavailable" as const,
};
const localRefusals = {
  viewerChanged: {
    ok: false,
    code: "viewer.changed",
    detail: messages.action.viewerChanged,
    messageKey: "web.people.action.viewerChanged",
  },
  pageUnavailable: {
    ok: false,
    code: "access.denied",
    detail: messages.action.pageUnavailable,
    messageKey: "web.people.action.pageUnavailable",
  },
  roleUnavailable: {
    ok: false,
    code: "validation.failed",
    detail: messages.action.roleUnavailable,
    messageKey: "web.people.action.roleUnavailable",
  },
} as const satisfies Record<
  string,
  Extract<ActionResult<never>, { ok: false }>
>;

type LocalRefusal = (typeof localRefusals)[keyof typeof localRefusals];
type RoleAnswer<T> = { done: T } | { local: LocalRefusal };
type CoreRoleReceipt = { id: string; role: "admin" | "member" };

const freshSignIn = "session.fresh_sign_in_required";

export type RoleActionResult<T> = ActionResult<T> & {
  held?: { key: string; person: string };
};

const roleSchema = z.strictObject({
  namespace: liveSlug,
  viewerId: z.string().trim().min(1),
  person: z.string().trim().min(1),
  role: z.enum(["admin", "member"]),
  idempotencyKey: z.uuidv7(),
});

const hostRoleSchema = z.strictObject({
  namespace: liveSlug,
  viewerId: z.string().trim().min(1),
  person: z.string().trim().min(1),
  role: z.string().trim().min(1),
  confirm: z.boolean(),
  confirmation: z.string().optional(),
  idempotencyKey: z.uuidv7(),
});

const removeSchema = z.strictObject({
  namespace: liveSlug,
  viewerId: z.string().trim().min(1),
  person: z.string().trim().min(1),
  confirm: z.literal(true).optional(),
  addedAt: z.iso.datetime({ offset: true }).optional(),
  confirmation: z.string().optional(),
  idempotencyKey: z.uuidv7(),
});

export type PersonRemovalAnswer =
  | { kind: "removed" }
  | { kind: "left"; href: string }
  | ({ kind: "preview" } & PersonRemovalPreview);

async function answerResumable<T>(
  { viewerId, idempotencyKey }: { viewerId: string; idempotencyKey: string },
  run: () => Promise<RoleAnswer<T>>,
): Promise<RoleActionResult<T>> {
  const result = await answerAction(
    async (): Promise<RoleAnswer<T> | { refused: WebApiError }> => {
      const viewer = await requireViewer(await requestAddress());
      if (viewer.userId !== viewerId) {
        return { local: localRefusals.viewerChanged };
      }
      try {
        return await run();
      } catch (error) {
        if (!(error instanceof WebApiError) || error.code !== freshSignIn) {
          throw error;
        }
        return { refused: error };
      }
    },
    unavailableMessage,
  );
  if (!result.ok) {
    return {
      ok: false,
      code: result.code,
      detail: result.fieldErrors?.[0]?.detail ?? result.detail,
      messageKey: result.messageKey,
    };
  }
  if ("done" in result.value) return { ok: true, value: result.value.done };
  if ("local" in result.value) return result.value.local;
  const { refused } = result.value;
  const challenge = freshChallengeCookie(refused);
  if (challenge) (await cookies()).set(challenge);
  return {
    ok: false,
    code: freshSignIn,
    detail: refused.detail,
    held: { key: idempotencyKey, person: viewerId },
  };
}

export async function changeRoleAction(
  input: z.input<typeof roleSchema>,
): Promise<RoleActionResult<CoreRoleReceipt>> {
  const checked = roleSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, viewerId, ...body } = checked.data;
  return answerResumable<CoreRoleReceipt>(
    { viewerId, idempotencyKey },
    async () => {
      if (!isReleased("members", await readReleasedSurfaces())) {
        return { local: localRefusals.pageUnavailable };
      }
      const answer = await call(changePerson, body, { idempotencyKey });
      if (answer.person.role !== "admin" && answer.person.role !== "member") {
        throw new WebApiError(422, "server.invalid_answer", "invalid_answer");
      }
      return { done: { id: answer.person.id, role: answer.person.role } };
    },
  );
}

export async function changeHostRoleAction(
  input: z.input<typeof hostRoleSchema>,
): Promise<RoleActionResult<RoleChange>> {
  const checked = hostRoleSchema.safeParse(input);
  const adapter = host.roleAdapter;
  if (!checked.success || !adapter) return { ok: false, code: "rejected" };
  const { namespace, viewerId, person, role, ...change } = checked.data;
  const { confirm, confirmation, idempotencyKey } = change;
  return answerResumable<RoleChange>({ viewerId, idempotencyKey }, async () => {
    const released = await readReleasedSurfaces();
    if (!isReleased("members", released)) {
      return { local: localRefusals.pageUnavailable };
    }
    if (
      !releasedRoles(host.roles(await getLocale()), released).some(
        ({ id }) => id === role,
      )
    ) {
      return { local: localRefusals.roleUnavailable };
    }
    return {
      done: await adapter.changeRole(
        namespace,
        person,
        role,
        confirm,
        idempotencyKey,
        confirmation,
      ),
    };
  });
}

export async function removePersonAction(
  input: z.input<typeof removeSchema>,
): Promise<RoleActionResult<PersonRemovalAnswer> | undefined> {
  const checked = removeSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, viewerId, ...body } = checked.data;
  const address = await requestAddress();
  const result = await answerResumable<PersonRemovalAnswer>(
    { viewerId, idempotencyKey },
    async () => {
      if (!isReleased("members", await readReleasedSurfaces())) {
        return { local: localRefusals.pageUnavailable };
      }
      try {
        const { addedAt, confirmation, ...rest } = body;
        await call(
          removePerson,
          {
            ...rest,
            confirm: rest.confirm ?? false,
            ...(addedAt !== undefined && { added_at: addedAt }),
            ...(rest.confirm && confirmation !== undefined && { confirmation }),
          },
          { idempotencyKey },
        );
        return { done: { kind: "removed" } };
      } catch (error) {
        if (
          !isPreviewChangedError(error) &&
          !(
            (!body.confirm || body.confirmation === undefined) &&
            isConfirmPreviewError(error)
          )
        ) {
          throw error;
        }
        return {
          done: {
            kind: "preview",
            ...parseConfirmPreview(error.preview, parsePersonRemovalPreview),
            confirmation: previewConfirmation(error),
          },
        };
      }
    },
  );

  if (!result.ok || result.value.kind === "preview") {
    return result;
  }

  let namespaces: Awaited<ReturnType<typeof readNamespaces>> | undefined;
  try {
    namespaces = await readNamespaces();
  } catch (error) {
    endSessionOnRefusal(error, address);
  }
  if (namespaces && !namespaces.some(({ id }) => id === body.namespace)) {
    const personal = namespaces.find(({ kind }) => kind === "personal");
    if (personal) {
      const start = webAddress(host.bases, routePath("start"));
      start.searchParams.set("namespace", personal.slug);
      const query = new URL(address, host.bases.web).searchParams;
      const consumed = query.getAll("notice").includes("lost")
        ? ["notice", "org", "lost", "person", "resume"]
        : ["person", "resume"];
      const href = withPageQuery(host.bases.web, start.href, query, consumed);
      return { ok: true, value: { kind: "left", href } };
    }
    redirect(
      webAddress(host.bases, routePath("sign_in")).href,
      RedirectType.replace,
    );
  }

  return { ok: true, value: { kind: "removed" } };
}
