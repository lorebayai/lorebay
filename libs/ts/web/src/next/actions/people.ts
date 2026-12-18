"use server";

import { host } from "@host";
import { redirect, RedirectType } from "next/navigation";
import { z } from "zod";

import { getNamespace } from "../../api/namespaces";
import { changePerson, removePerson } from "../../api/people";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { readNamespaces } from "../../server/namespace";
import { requireViewer } from "../../server/session";
import type { ActionResult } from "../../shell/action-result";
import { answerAction } from "./answer-action";

const unavailableMessage =
  "Lorebay couldn’t get the result of this change. Try again.";

const roleSchema = z.strictObject({
  namespace: liveSlug,
  person: z.string().trim().min(1),
  role: z.enum(["admin", "member"]),
  idempotencyKey: z.uuidv7(),
});

const removeSchema = z.strictObject({
  namespace: liveSlug,
  person: z.string().trim().min(1),
  idempotencyKey: z.uuidv7(),
});

function missingInOrg(organization?: string) {
  return `This person is no longer in ${organization ?? "this org"}.`;
}

async function resolveOrganizationName(namespace: string) {
  return call(getNamespace, { namespace }).then(
    ({ name }) => name,
    () => undefined,
  );
}

export async function changeRoleAction(
  input: z.input<typeof roleSchema>,
): Promise<ActionResult<{ id: string; role: "admin" | "member" }>> {
  const checked = roleSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...body } = checked.data;
  const result = await answerAction(async () => {
    await requireViewer(await requestAddress());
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
  }, unavailableMessage);
  if (result.ok) return result;
  if (result.code === "not_found.generic") {
    return {
      ok: false,
      code: result.code,
      detail: missingInOrg(await resolveOrganizationName(body.namespace)),
    };
  }
  return {
    ok: false,
    code: result.code,
    detail: result.fieldErrors?.[0]?.detail ?? result.detail,
  };
}

export async function removePersonAction(
  input: z.input<typeof removeSchema>,
): Promise<ActionResult<{ self: boolean }> | undefined> {
  const checked = removeSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...body } = checked.data;
  let organization: string | undefined;
  const result = await answerAction(async () => {
    await requireViewer(await requestAddress());
    if (!isReleased("members", await readReleasedSurfaces())) {
      throw new WebApiError(
        403,
        "access.denied",
        "problem",
        "This page is unavailable.",
      );
    }
    const current = await call(getNamespace, { namespace: body.namespace });
    organization = current.name;
    const self = current.person_id === body.person;
    await call(removePerson, body, { idempotencyKey });
    return { self };
  }, unavailableMessage);

  if (!result.ok) {
    if (result.code === "not_found.generic") {
      return {
        ok: false,
        code: result.code,
        detail: missingInOrg(
          organization ?? (await resolveOrganizationName(body.namespace)),
        ),
      };
    }
    return {
      ok: false,
      code: result.code,
      detail: result.fieldErrors?.[0]?.detail ?? result.detail,
    };
  }

  if (result.value.self) {
    const personal = (await readNamespaces()).find(
      ({ kind }) => kind === "personal",
    );
    if (personal) {
      const start = webAddress(host.bases, routePath("start"));
      start.searchParams.set("namespace", personal.slug);
      redirect(start.href, RedirectType.replace);
    }
    redirect(
      webAddress(host.bases, routePath("sign_in")).href,
      RedirectType.replace,
    );
  }

  return result;
}
