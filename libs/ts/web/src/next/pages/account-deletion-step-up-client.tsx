"use client";

import { useTranslations } from "#translator";
import { useRef } from "react";
import { useAccountDeletion } from "./account-deletion";
import { useDeletionPreview } from "../../shell/use-deletion-preview";
import { useAppRefresh } from "../../shell/navigation";
import { DeletionStepUpView } from "../../views/account/accounts/profile/deletion-step-up-view";
import type {
  DeleteAccount,
  DeletionRefusalOrg,
  ProfileAccount,
} from "../../views/account/accounts/profile/model";

export function AccountDeletionStepUpClient({
  viewerId,
  webBase,
  returnPath,
  deletion,
  deletionRefusal,
  deletionRefusalOrgs,
  exportHref,
  account,
  terminalName,
  deletionReadFailed,
}: {
  viewerId: string;
  webBase: string;
  returnPath: string;
  deletion?: DeleteAccount;
  deletionRefusal?: string;
  deletionRefusalOrgs?: readonly DeletionRefusalOrg[];
  exportHref?: string;
  account: Pick<ProfileAccount, "id" | "name" | "photo">;
  terminalName?: string;
  deletionReadFailed?: boolean;
}) {
  const t = useTranslations();
  const refresh = useAppRefresh();
  const preview = useDeletionPreview(
    viewerId,
    { deletion, deletionRefusal, deletionRefusalOrgs, deletionReadFailed },
    true,
    refresh,
  );
  const submittingRef = useRef(false);
  const { deleteError, deleting, onDelete } = useAccountDeletion({
    viewerId,
    webBase,
    returnPath,
    initialDeletion: preview.deletion,
    submittingRef,
  });
  const haveBlockers = Boolean(preview.deletionRefusalOrgs?.length);
  const error = deletionReadFailed
    ? t(
        haveBlockers
          ? "web.account.profile.delete.refreshFailed"
          : "web.account.profile.delete.previewFailed",
      )
    : deleteError;
  return (
    <DeletionStepUpView
      {...preview}
      account={account}
      terminalName={terminalName}
      error={error}
      onRetry={deletionReadFailed && !haveBlockers ? refresh : undefined}
      deleting={deleting}
      webBase={webBase}
      exportHref={exportHref}
      onDelete={onDelete}
    />
  );
}
