"use server";

import { host } from "@host";
import { z } from "zod";

import type { ConfirmationKind } from "../../server/auth";
import {
  authAccess,
  confirmationKind,
  localAuthAction,
  opaqueCode,
  type AuthFlow,
  type AuthState,
} from "../auth/auth-action";

const confirmation = z.object({ code: opaqueCode, kind: confirmationKind });

export async function confirmAuthAction(
  code: string,
  kind: ConfirmationKind,
): Promise<AuthState<AuthFlow>> {
  if (!(await authAccess("auth_confirm")))
    return { ok: false, code: "unavailable" };
  const input = confirmation.safeParse({ code, kind });
  if (!input.success) return { ok: false, code: "link.invalid" };
  return localAuthAction(
    () => host.auth.recover({ step: "confirm_link", ...input.data }),
    { device: true },
  );
}
