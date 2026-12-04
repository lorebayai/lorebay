"use server";

import { z } from "zod";

import { decideDeviceRequest } from "../../api/accounts";
import { call, newIdempotencyKey } from "../../server/caller";
import { endSessionOnRefusal } from "../../server/session";
import {
  authAccess,
  formFields,
  nonempty,
  opaqueCode,
  refused,
  type AuthState,
} from "../auth/auth-action";

export type CliCodeResult = AuthState<"confirm" | "decline">;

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
  if (!(await authAccess("cli_code", true)))
    return { ok: false, code: "unavailable" };
  const input = decision.safeParse({
    user_code: code,
    ...formFields(form, ["decision", "namespace"]),
  });
  if (!input.success) return { ok: false, code: "validation.failed" };
  const { namespace, decision: answer } = input.data;
  if (
    (namespace !== undefined && !namespaces.includes(namespace)) ||
    (answer === "confirm" && !namespace && namespaces.length > 1)
  )
    return {
      ok: false,
      code: "validation.failed",
      detail: "Choose a namespace.",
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
    endSessionOnRefusal(error, address);
    return refused(error);
  }
}
