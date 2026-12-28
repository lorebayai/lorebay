"use server";

import { host } from "@host";
import { cookies } from "next/headers";
import { redirect, RedirectType, unstable_rethrow } from "next/navigation";
import { getLocale } from "next-intl/server";
import { z } from "zod";

import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import type { RecoveryForm } from "../../server/auth";
import { WebApiError } from "../../server/caller";
import { startDevice } from "../../server/device";
import { readAccountDiscovery, readDiscovery } from "../../server/discovery";
import { clearFreshChallenge } from "../../server/fresh-challenge";
import {
  gateConfirmation,
  getAcceptedViewer,
  isDeletedSignIn,
} from "../../server/gate";
import { heldRecovery, holdRecovery } from "../../server/held-recovery";
import {
  passwordRefusalAddress,
  sessionRefusalAddress,
} from "../../server/session";
import {
  cookieChange,
  recoveryCookie,
  type CookieChange,
} from "../../server/session-cookie";
import { signInLanguages } from "../../server/sign-in-languages";
import {
  hostedPassword,
  newPasswordInput,
  validation,
} from "../../views/account/accounts/sign-up/account-validation";
import {
  authAccess,
  endReplacedSession,
  formText,
  localAuthAction,
  mergeCookieChanges,
  opaqueCode,
  readAuthPreamble,
  readCookies,
  refused,
  validationFailure,
  type AuthFlow,
  type AuthState,
} from "../auth/auth-action";
import { deadLink, endedRecovery } from "../auth/recovery-refusals";
import { submissionKey } from "../auth/setup-link-submission";

/** A save's answer, with the key to send again while its outcome is unknown. */
export type NewPasswordResult = AuthState<AuthFlow> & {
  key?: string;
  outcomeUnconfirmed?: true;
  /** True when other open tabs should drop the previous sign-in. */
  sessionEnded?: true;
};

export async function newPasswordAction(
  reader: string,
  previous: NewPasswordResult | null,
  form: FormData,
): Promise<NewPasswordResult> {
  const key = submissionKey(form);
  const pendingKey = previous?.key === key ? key : undefined;
  const mode = await readAuthPreamble(async () => {
    const viewer = await getAcceptedViewer();
    if (!viewer) {
      if (await isDeletedSignIn())
        redirect(webAddress(host.bases, routePath("account_deleted")).href);
      return "ended" as const;
    }
    if (viewer.userId !== reader) return "changed" as const;
    if (await authAccess("new_password", true))
      return (await readDiscovery()).capabilities.flow_modes.recovery;
  });
  if (mode === "ended") return leaveForPasswordRefusal(pendingKey);
  if (mode === "changed") return recoveryEnded("auth.unauthorized", pendingKey);
  if (!mode) return recoveryUnavailable(pendingKey);
  const input = await passwordPair(form, mode);
  if (!input.success)
    return { ...validationFailure(input.error), key: previous?.key };
  const result = await savePassword(
    form,
    input.data.password,
    await requestAddress(),
    pendingKey,
    mode === "run" ? input.data.password : undefined,
  );
  if (
    !result.ok &&
    (result.code === "session.ended" || result.code === "auth.unauthorized")
  )
    return leaveForPasswordRefusal(pendingKey);
  return result.ok ? { ...result, sessionEnded: true } : result;
}

/** Saves a password from a hosted recovery link's page, using the link only then. */
export async function recoveryLinkAction(
  code: string,
  previous: NewPasswordResult | null,
  form: FormData,
): Promise<NewPasswordResult> {
  const link = opaqueCode.safeParse(code);
  if (!link.success) return { ok: false, code: "link.invalid" };
  const pendingKey =
    previous?.key === submissionKey(form) ? previous.key : undefined;
  const mode = await readAuthPreamble(async () => {
    const access = await gateConfirmation("recovery");
    if (access.kind === "open")
      return (await readAccountDiscovery()).capabilities.flow_modes.recovery;
  });
  if (mode !== "hosted") return recoveryUnavailable(pendingKey);
  const input = await passwordPair(form, mode);
  if (!input.success)
    return { ...validationFailure(input.error), key: previous?.key };

  // A refused password leaves the link used, so an earlier press's session serves again.
  let opened: readonly CookieChange[] | undefined = heldRecovery(
    await readCookies(),
    link.data,
  );
  if (!opened) {
    const used = await openRecoveryLink(link.data);
    if ("failure" in used) {
      const { failure } = used;
      if (!failure.ok && deadLink.has(failure.code))
        return { ...failure, ...recoveryEnded(failure.code, pendingKey) };
      if (
        pendingKey &&
        !failure.ok &&
        (retryablePassword(failure.code) || failure.code === "rate.limited")
      )
        return passwordUnconfirmed(failure, pendingKey);
      return failure;
    }
    opened = used.opened;
  }
  // Dated before the save: dating it afterwards would outlast the proof's own end.
  const held = holdRecovery(link.data, opened);
  const store = await cookies();
  // A held session sits under names no sign-out reads, so only another sign-in ends here.
  const replaced = await endReplacedSession(await readCookies());
  for (const cookie of mergeCookieChanges(
    replaced,
    { cookies: opened, headers: {} },
    null,
  ))
    store.set(cookie);
  store.set(clearFreshChallenge());

  let result: NewPasswordResult;
  try {
    result = await savePassword(
      form,
      input.data.password,
      // A second step goes on to the page that saves with the session it has.
      routePath("new_password"),
      pendingKey,
    );
  } catch (error) {
    // A redirect has already settled which session stays.
    unstable_rethrow(error);
    await leaveSignedOut(opened);
    throw error;
  }
  // Until the password is saved, the link leaves nobody signed in.
  if (!result.ok) {
    const spent = endedRecovery.has(result.code) || deadLink.has(result.code);
    await leaveSignedOut(opened, spent ? [] : held);
  }
  return { ...result, sessionEnded: true };
}

/** Takes back what a link signed in, keeping `held` for its next press. */
async function leaveSignedOut(
  opened: readonly CookieChange[],
  held: readonly CookieChange[] = [],
) {
  const store = await cookies();
  for (const cookie of [
    ...host.session.clear(await readCookies()).cookies,
    ...opened.map(({ name }) => cookieChange(name, "", 0)),
    ...held,
  ])
    store.set(cookie);
}

/** Uses the link, giving the cookies it wrote or the answer the form shows. */
async function openRecoveryLink(
  code: string,
): Promise<
  { opened: readonly CookieChange[] } | { failure: NewPasswordResult }
> {
  const languages = await signInLanguages();
  const confirm: RecoveryForm = {
    step: "confirm_link",
    code,
    kind: "recovery",
    ...(languages && { languages }),
  };
  try {
    const { result, change } = await startDevice(() =>
      host.auth.recover(confirm),
    );
    if (result.kind !== "signed_in")
      return {
        failure:
          result.kind === "refused"
            ? { ok: false, code: result.code, detail: result.sentence }
            : { ok: false, code: "unavailable" },
      };
    if (change) (await cookies()).set(change);
    return { opened: result.changes.cookies };
  } catch (error) {
    if (
      error instanceof WebApiError &&
      error.status >= 500 &&
      error.code !== "server.feature_unsupported"
    )
      return { failure: recoveryUnavailable(undefined) };
    return { failure: refused(error) };
  }
}

async function passwordPair(form: FormData, mode: "run" | "hosted") {
  const password =
    mode === "run"
      ? newPasswordInput
      : hostedPassword(host.passwordRule?.(await getLocale()));
  return z
    .object({
      password,
      confirm: z.string(),
    })
    .refine(({ password, confirm }) => password === confirm, {
      path: ["confirm"],
      error: validation.passwordMismatch,
    })
    .safeParse({
      password: formText(form, "password") ?? "",
      confirm: formText(form, "confirm") ?? "",
    });
}

/** Saves through the sign-in the request holds, with the proof its recovery link left. */
async function savePassword(
  form: FormData,
  password: string,
  returnTo: string,
  pendingKey?: string,
  builtInPassword?: string,
): Promise<NewPasswordResult> {
  const recoveryReference = await host.auth.readRecoveryReference(
    await readCookies(),
  );
  if (!recoveryReference)
    return recoveryEnded("session.fresh_sign_in_required", pendingKey);
  // Only the client knows whether the state's key went with this password.
  const key = submissionKey(form);
  const result = await localAuthAction(
    () =>
      host.auth.recover({
        step: "new_password",
        password,
        recoveryReference,
        key,
      }),
    { device: true, builtInPassword },
  );
  if (result.ok) return result;
  // The change may still happen, so the client gets the key to repeat it unchanged.
  if (retryablePassword(result.code)) return passwordUnconfirmed(result, key);
  if (endedRecovery.has(result.code)) {
    if (result.code !== "session.ended" && result.code !== "auth.unauthorized")
      await expireRecovery();
    return { ...result, ...recoveryEnded(result.code, pendingKey) };
  }
  const address = sessionRefusalAddress(
    host.bases,
    new WebApiError(401, result.code, "problem"),
    returnTo,
  );
  if (!address) return result;
  // The second step comes back here, with the same session and reference.
  if (result.code !== "session.second_step_required") {
    const store = await cookies();
    for (const change of host.session.clear(await readCookies()).cookies)
      store.set(change);
  }
  redirect(address.href, RedirectType.replace);
}

function recoveryEnded(code: string, pendingKey: string | undefined) {
  return {
    ok: false as const,
    code,
    ...(pendingKey && { outcomeUnconfirmed: true as const }),
  };
}

function retryablePassword(code: string) {
  return code === "unavailable" || code === "idempotency.in_progress";
}

function recoveryUnavailable(
  pendingKey: string | undefined,
): NewPasswordResult {
  const result = { ok: false as const, code: "unavailable" };
  return pendingKey ? passwordUnconfirmed(result, pendingKey) : result;
}

function passwordUnconfirmed(
  result: Extract<NewPasswordResult, { ok: false }>,
  key: string,
): NewPasswordResult {
  return {
    ...result,
    detail: undefined,
    messageKey: "web.account.newPassword.unconfirmed",
    key,
  };
}

async function leaveForPasswordRefusal(
  pendingKey: string | undefined,
): Promise<never> {
  redirect(
    passwordRefusalAddress(
      host.bases,
      await requestAddress(),
      pendingKey !== undefined,
    ).href,
    RedirectType.replace,
  );
}

async function expireRecovery() {
  (await cookies()).set(cookieChange(recoveryCookie, "", 0));
}
