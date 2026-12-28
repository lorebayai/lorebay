"use server";

import { z } from "zod";

import { acceptUsername, changeProfile } from "../../api/accounts";
import { requestAddress } from "../../server/address";
import { call, newIdempotencyKey, WebApiError } from "../../server/caller";
import { endSessionOnRefusal, getViewer } from "../../server/session";
import { validation } from "../../views/account/accounts/sign-up/account-validation";
import {
  authAccess,
  formText,
  nonempty,
  readAuthPreamble,
  redirectAfterAuth,
  refused,
  type AuthState,
} from "../auth/auth-action";

export type UsernameResult = AuthState<undefined, { username: string }>;

const usernameInput = acceptUsername.input.extend({ username: nonempty });
const suggestionInput = z.object({ suggestion: nonempty });

export async function acceptUsernameAction(
  next: string | undefined,
  reader: string,
  previous: UsernameResult | null,
  form: FormData,
): Promise<UsernameResult> {
  const username = formText(form, "username");
  const suggestion = suggestionInput.safeParse({
    suggestion: formText(form, "suggestion"),
  });
  if (
    !(await readAuthPreamble(
      async () =>
        (await getViewer())?.userId === reader &&
        authAccess("sign_in_username", true),
    ))
  )
    return {
      ok: false,
      code: "unavailable",
      draft: {
        username:
          username ??
          suggestion.data?.suggestion ??
          previous?.draft?.username ??
          "",
      },
    };
  if (suggestion.success)
    return {
      ok: true,
      value: undefined,
      draft: { username: suggestion.data.suggestion },
    };
  const draft = { username: username ?? "" };
  const input = usernameInput.safeParse(draft);
  if (!input.success)
    return {
      ok: false,
      code: "validation.failed",
      messageKey: validation.usernameMissing,
      draft,
    };
  let accepted;
  try {
    accepted = await call(acceptUsername, input.data, {
      idempotencyKey: newIdempotencyKey(),
    });
  } catch (error) {
    endSessionOnRefusal(error, await requestAddress());
    return { ...refused(error), draft };
  }
  const zone = formText(form, "timeZone");
  // `UTC` is the server's default for an account made from an issuer's token, not a choice.
  if (zone && accepted.account.time_zone === "UTC") {
    try {
      await call(
        changeProfile,
        { time_zone: zone },
        { idempotencyKey: newIdempotencyKey() },
      );
    } catch (error) {
      // The zone is a convenience that the Profile page can set.
      if (!(error instanceof WebApiError)) throw error;
    }
  }
  redirectAfterAuth(next);
}
