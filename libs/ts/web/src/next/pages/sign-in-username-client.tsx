"use client";

import { useTranslations } from "#translator";

import { refusalText } from "../../shell/action-result";
import { SignOutGuard } from "../../shell/sign-out-guard";
import { useSignOutRedirect } from "../../shell/sign-out-signal";
import { UsernameView } from "../../views/account/accounts/sign-in/username-view";
import type { UsernameResult } from "../actions/sign-in-username";
import { useHydrated } from "../auth/auth-forms";
import { useAuthSubmission } from "../auth/use-auth-submission";
import { networkResult } from "./network-result";

export function SignInUsernameClient({
  suggestion,
  webBase,
  reader,
  returnPath,
  action,
}: {
  suggestion: string;
  webBase: string;
  reader?: string;
  returnPath: string;
  action: (
    previous: UsernameResult | null,
    form: FormData,
  ) => Promise<UsernameResult>;
}) {
  const t = useTranslations();
  const signOut = useSignOutRedirect(webBase, {
    reader,
    returnPath,
    keepDraft: true,
  });
  const hydrated = useHydrated();
  async function submit(
    previous: UsernameResult | null,
    form: FormData,
  ): Promise<UsernameResult> {
    const result = await networkResult(() => action(previous, form));
    const username = form.get("username");
    return !result.ok && !("draft" in result) && typeof username === "string"
      ? { ...result, draft: { username } }
      : result;
  }
  const { result, formAction, pending, onSubmit } = useAuthSubmission(
    hydrated ? submit : action,
  );
  return (
    <SignOutGuard state={signOut}>
      <UsernameView
        suggestion={result?.draft?.username ?? suggestion}
        webBase={webBase}
        busy={pending}
        offline={false}
        focusKey={result}
        refusal={
          result?.ok === false
            ? {
                sentence:
                  refusalText(t, result) ??
                  t("web.account.username.saveFailed"),
                suggestion: result.suggestion,
              }
            : undefined
        }
        controls={{ action: formAction, onSubmit }}
        onSubmit={() => {}}
      />
    </SignOutGuard>
  );
}
