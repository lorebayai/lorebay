"use server";

import { host } from "@host";
import { z } from "zod";

import type { ConfirmationKind } from "../../server/auth";
import { gateConfirmation } from "../../server/gate";
import {
  confirmationKind,
  localAuthAction,
  opaqueCode,
  readAuthPreamble,
  type AuthFlow,
  type AuthState,
} from "../auth/auth-action";

const confirmation = z.object({ code: opaqueCode, kind: confirmationKind });

export async function confirmAuthAction(
  code: string,
  kind: ConfirmationKind,
): Promise<AuthState<AuthFlow>> {
  const input = confirmation.safeParse({ code, kind });
  if (!input.success) return { ok: false, code: "link.invalid" };
  const access = await readAuthPreamble(() =>
    gateConfirmation(input.data.kind),
  );
  if (!access || access.kind === "notice")
    return { ok: false, code: "unavailable" };
  return localAuthAction(
    () => host.auth.recover({ step: "confirm_link", ...input.data }),
    { device: true },
  );
}
