"use server";

import { z } from "zod";

import { acceptUsername } from "../../api/accounts";
import { requestAddress } from "../../server/address";
import { call, newIdempotencyKey } from "../../server/caller";
import { endSessionOnRefusal } from "../../server/session";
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
  previous: UsernameResult | null,
  form: FormData,
): Promise<UsernameResult> {
  const username = formText(form, "username");
  const suggestion = suggestionInput.safeParse({
    suggestion: formText(form, "suggestion"),
  });
  if (!(await readAuthPreamble(() => authAccess("sign_in_username", true))))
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
      detail: "Enter a username.",
      draft,
    };
  try {
    await call(acceptUsername, input.data, {
      idempotencyKey: newIdempotencyKey(),
    });
  } catch (error) {
    endSessionOnRefusal(error, await requestAddress());
    return { ...refused(error), draft };
  }
  redirectAfterAuth(next);
}
