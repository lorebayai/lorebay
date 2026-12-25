"use client";

import { isRedirectError } from "next/dist/client/components/redirect-error";

import { announceSignOut, signOutTarget } from "../../shell/sign-out-signal";
import { DeletedAccountView } from "../../views/account/accounts/sign-in/deleted-account-view";
import type { continueAfterDeletionAction } from "../actions/account-deleted";
import { refusalNotice, useHydrated } from "../auth/auth-forms";
import { useAuthSubmission } from "../auth/use-auth-submission";

export function AccountDeletedClient({
  webBase,
  action,
}: {
  webBase: string;
  action: typeof continueAfterDeletionAction;
}) {
  const hydrated = useHydrated();
  const { basePath } = signOutTarget(webBase);
  const { result, formAction, pending, onSubmit } = useAuthSubmission(
    hydrated
      ? async () => {
          try {
            return await action();
          } catch (error) {
            if (isRedirectError(error)) announceSignOut(basePath);
            throw error;
          }
        }
      : action,
  );
  return (
    <DeletedAccountView
      state="other-browser"
      busy={pending}
      notice={refusalNotice(result)}
      controls={{ action: formAction, onSubmit }}
      onContinue={() => {}}
    />
  );
}
