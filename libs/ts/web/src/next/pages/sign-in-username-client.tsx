"use client";

import { ServerAway } from "../../shell/offline-retry";
import { useSignOutRedirect } from "../../shell/sign-out-signal";
import { OfflineNotice } from "../../shell/state-view";
import { UsernameView } from "../../views/account/accounts/sign-in/username-view";
import type { UsernameResult } from "../actions/sign-in-username";
import { useAuthSubmission } from "../auth/use-auth-submission";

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
  const signOut = useSignOutRedirect(webBase, { reader, returnPath });
  const { result, formAction, pending, onSubmit } = useAuthSubmission(action);
  if (signOut.hidden)
    return signOut.offline ? (
      <ServerAway value={signOut.offline === "away"}>
        <OfflineNotice onRetry={signOut.retry} />
      </ServerAway>
    ) : null;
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
