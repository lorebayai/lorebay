"use client";

import { UsernameView } from "../../views/account/accounts/sign-in/username-view";
import type { UsernameResult } from "../actions/sign-in-username";
import { useAuthSubmission } from "../auth/use-auth-submission";

export function SignInUsernameClient({
  suggestion,
  webBase,
  action,
}: {
  suggestion: string;
  webBase: string;
  action: (
    previous: UsernameResult | null,
    form: FormData,
  ) => Promise<UsernameResult>;
}) {
  const { result, formAction, pending, onSubmit } = useAuthSubmission(action);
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
