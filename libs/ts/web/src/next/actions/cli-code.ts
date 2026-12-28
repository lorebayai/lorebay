"use server";

import { cookies } from "next/headers";
import { z } from "zod";

import { decideDeviceRequest } from "../../api/accounts";
import { call, newIdempotencyKey } from "../../server/caller";
import { freshChallengeCookie } from "../../server/fresh-challenge";
import { endSessionOnRefusal } from "../../server/session";
import {
  authAccess,
  formFields,
  nonempty,
  opaqueCode,
  readAuthPreamble,
  refused,
  type AuthState,
} from "../auth/auth-action";

export type CliCodeResult = AuthState<
  "confirm" | "decline",
  { namespace?: string }
>;

const decision = decideDeviceRequest.input.extend({
  user_code: opaqueCode,
  namespace: nonempty
    .or(z.literal(""))
    .optional()
    .transform((value) => value || undefined),
});

export async function decideCliCodeAction(
  code: string,
  address: string,
  namespaces: readonly string[],
  _previous: CliCodeResult | null,
  form: FormData,
): Promise<CliCodeResult> {
  const input = decision.safeParse({
    user_code: code,
    ...formFields(form, ["decision", "namespace"]),
  });
  if (!(await readAuthPreamble(() => authAccess("cli_code", true)))) {
    const namespace = input.data?.namespace;
    return {
      ok: false,
      code: "unavailable",
      draft: {
        namespace:
          namespace && namespaces.includes(namespace) ? namespace : undefined,
      },
    };
  }
  if (!input.success) return { ok: false, code: "validation.failed" };
  const { namespace, decision: answer } = input.data;
  if (
    (namespace !== undefined && !namespaces.includes(namespace)) ||
    (answer === "confirm" && !namespace && namespaces.length > 1)
  )
    return {
      ok: false,
      code: "validation.failed",
      messageKey: "web.accountAccess.cliCode.chooseNamespace",
    };

  try {
    const result = await call(
      decideDeviceRequest,
      {
        user_code: code,
        decision: answer,
        namespace:
          namespace ?? (answer === "confirm" ? namespaces[0] : undefined),
      },
      { idempotencyKey: newIdempotencyKey() },
    );
    return { ok: true, value: result.decision };
  } catch (error) {
    const challenge = freshChallengeCookie(error);
    if (challenge) (await cookies()).set(challenge);
    endSessionOnRefusal(error, address);
    return { ...refused(error), draft: { namespace } };
  }
}
