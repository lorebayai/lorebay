"use server";

import { host } from "@host";
import { getLocale } from "next-intl/server";
import { z } from "zod";

import type { ConfirmationKind, RecoveryForm } from "../../server/auth";
import { readAccountDiscovery } from "../../server/discovery";
import { gateConfirmation } from "../../server/gate";
import { signInLanguages } from "../../server/sign-in-languages";
import {
  emailInput,
  newAccountInput,
} from "../../views/account/accounts/sign-up/account-validation";
import { hostedSignUpLink } from "../auth/account-entry";
import {
  confirmationKind,
  expectedAccountSchema,
  formText,
  localAuthAction,
  matchesExpectedAccount,
  opaqueCode,
  readAuthPreamble,
  validationFailure,
  type AuthFlow,
  type AuthState,
  type ExpectedAccount,
} from "../auth/auth-action";

const confirmation = z.object({ code: opaqueCode, kind: confirmationKind });

export type ConfirmResult = AuthState<AuthFlow, { name?: string }> & {
  signedIn?: boolean;
};

export async function confirmAuthAction(
  link: {
    code: string;
    kind: ConfirmationKind;
    email?: string;
    expected?: ExpectedAccount;
  },
  _previous: ConfirmResult | null,
  form: FormData,
): Promise<ConfirmResult> {
  const input = confirmation.safeParse(link);
  if (!input.success) return { ok: false, code: "link.invalid" };
  const parsedExpected =
    link.expected === undefined
      ? undefined
      : expectedAccountSchema.safeParse(link.expected);
  if (parsedExpected && !parsedExpected.success)
    return { ok: false, code: "link.invalid" };
  const name = formText(form, "name");
  const draft = name === undefined ? undefined : { name };
  const read = await readAuthPreamble(async () => ({
    access: await gateConfirmation(input.data.kind),
    discovery: await readAccountDiscovery(),
  }));
  if (!read || read.access.kind === "notice")
    return { ok: false, code: "unavailable", draft };
  const confirm = { step: "confirm_link", ...input.data } as const;
  if (!hostedSignUpLink(input.data.kind, read.discovery)) {
    const languages =
      input.data.kind === "email_change" ? undefined : await signInLanguages();
    const expected =
      input.data.kind === "recovery" && parsedExpected?.success
        ? parsedExpected.data
        : undefined;
    const result = await localAuthAction(
      () => host.auth.recover({ ...confirm, ...(languages && { languages }) }),
      {
        device: true,
        ...(expected && {
          verifySession: (opened) => matchesExpectedAccount(opened, expected),
        }),
      },
    );
    return input.data.kind === "email_change"
      ? { ...result, signedIn: Boolean(read.access.viewer) }
      : result;
  }

  const email = emailInput.safeParse(link.email);
  if (!email.success) return { ok: false, code: "link.invalid" };
  const locale = await getLocale();
  const account = newAccountInput(host.passwordRule?.(locale)).safeParse({
    name: name ?? "",
    password: formText(form, "password") ?? "",
  });
  if (!account.success) return { ...validationFailure(account.error), draft };
  const languages = await signInLanguages();
  const result = await localAuthAction(
    () =>
      recoverAccount({
        ...confirm,
        email: email.data,
        ...account.data,
        ...(languages && { languages }),
      }),
    { device: true },
  );
  return result.ok
    ? result
    : { ...result, draft, signedIn: Boolean(read.access.viewer) };
}

/** Only an answer may end the form, and a thrown API problem would read as one. */
async function recoverAccount(form: RecoveryForm) {
  try {
    return await host.auth.recover(form);
  } catch {
    throw new Error("recover failed");
  }
}
