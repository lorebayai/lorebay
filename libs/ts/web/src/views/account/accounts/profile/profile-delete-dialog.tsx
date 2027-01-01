import { useTranslations } from "#translator";
import { ImpactFace, ImpactSummary } from "@lorebay/ui/change-summary";
import { useFormats } from "@lorebay/ui/format";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { useMedia } from "@lorebay/ui/goal-live-road";
import { Notice } from "@lorebay/ui/notice";
import { useRef } from "react";
import type { ConfirmationPresence } from "../../../../shell/confirm-dialog-presence";
import type {
  DeleteAccount,
  DeletionRefusalOrg,
  ProfileAccount,
} from "./model";
import {
  deletionConfirmation,
  deletionImpact,
  deletionWaiting,
} from "./deletion-content";
import styles from "./deletion-content.module.css";

const PHONE_SHEET_MEDIA = "(width < 600px)";

export function ProfileDeleteDialog({
  deletion,
  account,
  exportHref,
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
  deletion?: DeleteAccount;
  account: ProfileAccount;
  exportHref?: string;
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
  const format = useFormats();
  const belowPhoneSheet = useMedia(PHONE_SHEET_MEDIA);
  const typed = useRef("");
  const waiting = refusal
    ? deletionWaiting(t, refusal, refusalOrgs ?? [], webBase)
    : undefined;
  const action = waiting ? undefined : deletion;
  const variantProps = action
    ? {
        variant: "type-to-confirm" as const,
        ...deletionConfirmation(t, action),
        onValueChange: (value: string) => {
          typed.current = value;
        },
      }
    : { variant: "with-consequences" as const };

  return (
    <ConfirmDialog
      {...presence}
      {...variantProps}
      layout="impact"
      width={waiting ? "question" : "reading"}
      dismissible={!deleting}
      presentation={belowPhoneSheet && compact ? "sheet" : "dialog"}
      tone="danger"
      focusTitleOnChange
      title={waiting?.title ?? t("web.account.profile.delete.title")}
      face={action && <ImpactFace {...account} />}
      description={waiting?.detail}
      primaryAction={waiting?.primaryAction}
      notice={
        error || deletion?.lines?.length ? (
          <div className={styles.deletionNotice}>
            {deletion?.lines?.map((line, index) => (
              <p key={index}>{line}</p>
            ))}
            {error && (
              <Notice role="alert" tone="danger">
                {error}
              </Notice>
            )}
          </div>
        ) : undefined
      }
      confirmLoading={action ? Boolean(deleting) : undefined}
      confirmLabel={
        action &&
        t(
          action.freshSignInRequired
            ? "web.account.profile.delete.continueToSignIn"
            : "web.account.profile.delete.confirm",
        )
      }
      confirmLoadingLabel={t("web.account.profile.delete.deleting")}
      cancelLabel={t(
        waiting
          ? "web.account.profile.delete.close"
          : "web.account.profile.delete.cancel",
      )}
      finalFocus={finalFocus}
      onOpenChange={(open, details) => {
        if (!open && details.reason !== "action" && !deleting) onClose();
      }}
      onConfirm={() => {
        if (action && !deleting) onDelete(action, typed.current);
        return false;
      }}
    >
      {waiting?.rows}
      {action && (
        <>
          <ImpactSummary
            {...deletionImpact(t, format, action, {
              webBase,
              exportHref,
              account,
              viewerId: account.id,
            })}
          />
          <p className={styles.stays}>
            {t("web.account.profile.delete.impactStays")}
          </p>
        </>
      )}
    </ConfirmDialog>
  );
}
