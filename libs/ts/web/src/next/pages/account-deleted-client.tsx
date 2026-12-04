"use client";

import { DeletedAccountView } from "../../views/account/accounts/sign-in/deleted-account-view";
import type { continueAfterDeletionAction } from "../actions/account-deleted";
import { refusalNotice } from "../auth/auth-forms";
import { useAuthSubmission } from "../auth/use-auth-submission";

export function AccountDeletedClient({
  action,
}: {
  action: typeof continueAfterDeletionAction;
}) {
  const { result, formAction, pending, onSubmit } = useAuthSubmission(action);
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
