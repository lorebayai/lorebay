"use client";

import { DeletedAccountView } from "../../views/account/accounts/sign-in/deleted-account-view";
import type { continueAfterDeletionAction } from "../actions/account-deleted";
import { useAuthSubmission } from "../auth/use-auth-submission";

export function AccountDeletedClient({
  action,
}: {
  action: typeof continueAfterDeletionAction;
}) {
  const { formAction, pending, onSubmit } = useAuthSubmission(action);
  return (
    <DeletedAccountView
      state="other-browser"
      busy={pending}
      controls={{ action: formAction, onSubmit }}
      onContinue={() => {}}
    />
  );
}
