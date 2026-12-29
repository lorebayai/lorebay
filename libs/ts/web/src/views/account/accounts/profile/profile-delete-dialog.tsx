import { useTranslations } from "#translator";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { useMedia } from "@lorebay/ui/goal-live-road";
import { Notice } from "@lorebay/ui/notice";
import { useRef, type MouseEvent } from "react";
import type { ConfirmationPresence } from "../../../../shell/confirm-dialog-presence";
import type { DeleteAccount, DeletionRefusalOrg } from "./model";
import {
  deletionAlwaysVisible,
  deletionConfirmation,
  deletionPhoneSummary,
  deletionSections,
  deletionSummaryRows,
} from "./deletion-content";

const PHONE_SHEET_MEDIA = "(width < 600px)";

export function ProfileDeleteDialog({
  deletion,
  includeWebhooks,
  exportHref,
  onFollow,
  webBase,
  compact,
  refusal,
  refusalOrgs,
  error,
  deleting,
  onClose,
  onDelete,
  finalFocus,
  presence,
}: {
  deletion: DeleteAccount;
  includeWebhooks: boolean;
  exportHref?: string;
  onFollow: (event: MouseEvent<HTMLAnchorElement>, href: string) => void;
  webBase: string;
  compact: boolean;
  refusal?: string;
  refusalOrgs?: readonly DeletionRefusalOrg[];
  error?: string;
  deleting?: boolean;
  onClose: () => void;
  onDelete: (action: DeleteAccount, typed: string) => void;
  finalFocus: () => HTMLElement | null;
  presence: ConfirmationPresence;
}) {
  const t = useTranslations();
  const belowPhoneSheet = useMedia(PHONE_SHEET_MEDIA);
  const useSheet = belowPhoneSheet && compact;
  const typedRef = useRef("");
  const readOnly = Boolean(refusal);
  const summaryRows = deletionSummaryRows(t, deletion, exportHref, onFollow);
  return (
    <ConfirmDialog
      {...presence}
      dismissible={!deleting}
      presentation={useSheet ? "sheet" : "dialog"}
      variant="summary"
      width="reading"
      tone="danger"
      title={t("web.account.profile.delete.title")}
      description={t("web.account.profile.delete.description")}
      phoneSummary={deletionPhoneSummary(t, deletion)}
      phoneSummaryRows={[]}
      alwaysVisible={deletionAlwaysVisible(
        t,
        deletion,
        onFollow,
        webBase,
        refusal,
        refusalOrgs,
      )}
      summaryRows={summaryRows}
      disclosureLabel={t("web.account.profile.delete.seeWhatChanges")}
      disclosureSections={deletionSections(
        t,
        deletion,
        includeWebhooks,
        exportHref,
        onFollow,
      )}
      phoneBackLabel={t("web.account.profile.delete.back")}
      confirmation={
        readOnly
          ? undefined
          : {
              ...deletionConfirmation(t, deletion),
              onValueChange: (value) => {
                typedRef.current = value;
              },
            }
      }
      confirmLabel={t(
        deleting
          ? "web.account.profile.delete.deleting"
          : deletion.freshSignInRequired
            ? "web.account.profile.delete.continueToSignIn"
            : "web.account.profile.delete.confirm",
      )}
      confirmDisabled={readOnly || deleting}
      cancelLabel={t(
        readOnly
          ? "web.account.profile.delete.close"
          : "web.account.profile.delete.cancel",
      )}
      finalFocus={finalFocus}
      onOpenChange={(open, details) => {
        if (!open && details.reason !== "action" && !deleting) onClose();
      }}
      onConfirm={() => {
        if (!readOnly && !deleting) onDelete(deletion, typedRef.current);
      }}
    >
      {error && (
        <Notice role="alert" tone="danger">
          {error}
        </Notice>
      )}
    </ConfirmDialog>
  );
}
