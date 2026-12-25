"use server";

import { host } from "@host";
import { cookies } from "next/headers";
import { redirect, RedirectType } from "next/navigation";
import { z } from "zod";
import { getLocale } from "next-intl/server";

import { getNamespace } from "../../api/namespaces";
import { changePerson, removePerson } from "../../api/people";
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

const unavailableMessage =
  "Lorebay couldn’t get the result of this change. Try again.";
const freshSignIn = "session.fresh_sign_in_required";

export type RoleActionResult<T> = ActionResult<T> & {
  held?: { key: string; person: string };
};

const roleSchema = z.strictObject({
  namespace: liveSlug,
  namespaceId: z.string().trim().min(1),
  viewerId: z.string().trim().min(1),
  person: z.string().trim().min(1),
  role: z.enum(["admin", "member"]),
  idempotencyKey: z.uuidv7(),
});

const hostRoleSchema = z.strictObject({
  namespace: liveSlug,
  namespaceId: z.string().trim().min(1),
  viewerId: z.string().trim().min(1),
  person: z.string().trim().min(1),
  role: z.string().trim().min(1),
  confirm: z.boolean(),
  idempotencyKey: z.uuidv7(),
});

const removeSchema = z.strictObject({
  namespace: liveSlug,
  person: z.string().trim().min(1),
  idempotencyKey: z.uuidv7(),
});

async function answerResumable<T>(
  {
    viewerId,
    namespace,
    namespaceId,
    idempotencyKey,
  }: {
    viewerId: string;
    namespace: string;
    namespaceId: string;
    idempotencyKey: string;
  },
  run: () => Promise<T>,
): Promise<RoleActionResult<T>> {
  const result = await answerAction(
    async (): Promise<{ done: T } | { refused: WebApiError }> => {
      const viewer = await requireViewer(await requestAddress());
      if (viewer.userId !== viewerId) {
        throw new WebApiError(
          409,
          "viewer.changed",
          "problem",
          "Your signed-in account changed. Reload the page to continue.",
        );
      }
      const currentNamespace = await call(getNamespace, { namespace });
      if (currentNamespace.id !== namespaceId) {
        throw new WebApiError(
          409,
          "namespace.changed",
          "problem",
          "This organization changed. Reload the page to continue.",
        );
      }
      try {
        return { done: await run() };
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
): Promise<RoleActionResult<{ id: string; role: "admin" | "member" }>> {
  const checked = roleSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, namespaceId, viewerId, ...body } = checked.data;
  return answerResumable(
    { viewerId, namespace: body.namespace, namespaceId, idempotencyKey },
    async () => {
      if (!isReleased("members", await readReleasedSurfaces())) {
        throw new WebApiError(
          403,
          "access.denied",
          "problem",
          "This page is unavailable.",
        );
      }
      const answer = await call(changePerson, body, { idempotencyKey });
      if (answer.person.role !== "admin" && answer.person.role !== "member") {
        throw new WebApiError(422, "server.invalid_answer", "invalid_answer");
      }
      return { id: answer.person.id, role: answer.person.role };
    },
  );
}

export async function changeHostRoleAction(
  input: z.input<typeof hostRoleSchema>,
): Promise<RoleActionResult<RoleChange>> {
  const checked = hostRoleSchema.safeParse(input);
  const adapter = host.roleAdapter;
  if (!checked.success || !adapter) return { ok: false, code: "rejected" };
  const {
    namespace,
    namespaceId,
    viewerId,
    person,
    role,
    confirm,
    idempotencyKey,
  } = checked.data;
  return answerResumable(
    { viewerId, namespace, namespaceId, idempotencyKey },
    async () => {
      const released = await readReleasedSurfaces();
      if (!isReleased("members", released)) {
        throw new WebApiError(
          403,
          "access.denied",
          "problem",
          "This page is unavailable.",
        );
      }
      if (
        !releasedRoles(host.roles(await getLocale()), released).some(
          ({ id }) => id === role,
        )
      ) {
        throw new WebApiError(
          422,
          "validation.failed",
          "problem",
          "This role isn’t available.",
        );
      }
      return adapter.changeRole(
        namespace,
        person,
        role,
        confirm,
        idempotencyKey,
      );
    },
  );
}

export async function removePersonAction(
  input: z.input<typeof removeSchema>,
): Promise<ActionResult<null> | undefined> {
  const checked = removeSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...body } = checked.data;
  const address = await requestAddress();
  const result = await answerAction(async () => {
    await requireViewer(address);
    if (!isReleased("members", await readReleasedSurfaces())) {
      throw new WebApiError(
        403,
        "access.denied",
        "problem",
        "This page is unavailable.",
      );
    }
    await call(removePerson, { ...body, confirm: true }, { idempotencyKey });
    return null;
  }, unavailableMessage);

  if (!result.ok) {
    return {
      ok: false,
      code: result.code,
      detail: result.fieldErrors?.[0]?.detail ?? result.detail,
      messageKey: result.messageKey,
    };
  }

  let namespaces: Awaited<ReturnType<typeof readNamespaces>> | undefined;
  try {
    namespaces = await readNamespaces();
  } catch (error) {
    endSessionOnRefusal(error, address);
  }
  if (namespaces && !namespaces.some(({ slug }) => slug === body.namespace)) {
    const personal = namespaces.find(({ kind }) => kind === "personal");
    if (personal) {
      const start = webAddress(host.bases, routePath("start"));
      start.searchParams.set("namespace", personal.slug);
      const query = new URL(address, host.bases.web).searchParams;
      const consumed = query.getAll("notice").includes("lost")
        ? ["notice", "org"]
        : undefined;
      const href = withPageQuery(host.bases.web, start.href, query, consumed);
      redirect(href, RedirectType.replace);
    }
    redirect(
      webAddress(host.bases, routePath("sign_in")).href,
      RedirectType.replace,
    );
  }

  return { ok: true, value: null };
}
