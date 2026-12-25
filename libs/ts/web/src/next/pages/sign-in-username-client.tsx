"use client";

import { useSignOutRedirect } from "../../shell/sign-out-signal";
import { UsernameView } from "../../views/account/accounts/sign-in/username-view";
import type { UsernameResult } from "../actions/sign-in-username";
import { useAuthSubmission } from "../auth/use-auth-submission";

export function SignInUsernameClient({
  suggestion,
  webBase,
  reader,
  action,
}: {
  suggestion: string;
  webBase: string;
  reader?: string;
  action: (
    previous: UsernameResult | null,
    form: FormData,
  ) => Promise<UsernameResult>;
}) {
  const hidden = useSignOutRedirect(webBase, { reader });
  const { result, formAction, pending, onSubmit } = useAuthSubmission(action);
  if (hidden) return null;
  return (
    <UsernameView
      suggestion={result?.draft?.username ?? suggestion}
      webBase={webBase}
      busy={pending}
      offline={false}
      refusal={
        result?.ok === false
          ? {
              sentence:
                result.detail ?? "We couldn’t save your username. Try again.",
              suggestion: result.suggestion,
            }
          : undefined
      }
      controls={{ action: formAction, onSubmit }}
      onSubmit={() => {}}
    />
  );
}
