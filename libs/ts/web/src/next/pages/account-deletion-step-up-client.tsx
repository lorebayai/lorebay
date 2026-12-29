"use client";

import { useRef } from "react";
import { useAccountDeletion } from "./account-deletion";
import { DeletionStepUpView } from "../../views/account/accounts/profile/deletion-step-up-view";
import type {
  DeleteAccount,
  DeletionRefusalOrg,
} from "../../views/account/accounts/profile/model";

export function AccountDeletionStepUpClient({
  viewerId,
  webBase,
  returnPath,
  deletion,
  deletionRefusal,
  deletionRefusalOrgs,
  exportHref,
}: {
  viewerId: string;
  webBase: string;
  returnPath: string;
  deletion?: DeleteAccount;
  deletionRefusal?: string;
  deletionRefusalOrgs?: readonly DeletionRefusalOrg[];
  exportHref?: string;
}) {
  const submittingRef = useRef(false);
  const { deleteError, deleting, onDelete } = useAccountDeletion({
    viewerId,
    webBase,
    returnPath,
    initialDeletion: deletion,
    submittingRef,
  });
  return (
    <DeletionStepUpView
      deletion={deletion}
      deletionRefusal={deletionRefusal}
      deletionRefusalOrgs={deletionRefusalOrgs}
      error={deleteError}
      deleting={deleting}
      webBase={webBase}
      exportHref={exportHref}
      cancelHref={returnPath}
      onDelete={onDelete}
    />
  );
}
