import { useTranslations } from "#translator";
import { ChangeSummary } from "@lorebay/ui/change-summary";
import { useFormats } from "@lorebay/ui/format";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { useMedia } from "@lorebay/ui/goal-live-road";
import { Notice } from "@lorebay/ui/notice";
import { useRef, type MouseEvent } from "react";
import type { ConfirmationPresence } from "../../../../shell/confirm-dialog-presence";
import type { DeleteAccount, DeletionRefusalOrg } from "./model";
import {
  deletionChangeSummary,
  deletionRequiredContent,
  deletionConfirmation,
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
  const { summary, warning, loses, accessLine } = deletionChangeSummary(
    t,
    useFormats(),
    deletion,
    { includeWebhooks, exportHref, onFollow },
  );
  const belowPhoneSheet = useMedia(PHONE_SHEET_MEDIA);
  const useSheet = belowPhoneSheet && compact;
  const typedRef = useRef("");
  const readOnly = Boolean(refusal);
  const variantProps = readOnly
    ? { variant: "with-consequences" as const }
    : {
        variant: "type-to-confirm" as const,
        ...deletionConfirmation(t, deletion),
        onValueChange: (value: string) => {
          typedRef.current = value;
        },
      };
  return (
    <ConfirmDialog
      {...presence}
      {...variantProps}
      dismissible={!deleting}
      presentation={useSheet ? "sheet" : "dialog"}
      width="reading"
      tone="danger"
      title={t("web.account.profile.delete.title")}
      description={t("web.account.profile.delete.timingSentence")}
      facts={
        useSheet || readOnly
          ? undefined
          : [
              ...(warning
                ? [
                    [
                      t("web.account.profile.delete.privateAccess"),
                      warning,
                    ] as const,
                  ]
                : []),
              ...(loses
                ? [[t("web.account.profile.delete.effects"), loses] as const]
                : []),
              ...(accessLine
                ? [
                    [
                      t("web.account.profile.delete.access"),
                      accessLine,
                    ] as const,
                  ]
                : []),
            ]
      }
      consequences={
        <>
          {deletionRequiredContent(
            t,
            deletion,
            onFollow,
            webBase,
            refusal,
            refusalOrgs,
          )}
          {useSheet && !readOnly && (warning || loses || accessLine) && (
            <p>
              {warning} {loses} {accessLine}
            </p>
          )}
        </>
      }
      changes={
        readOnly ? undefined : <ChangeSummary {...summary} phone={useSheet} />
      }
      notice={
        error && (
          <Notice role="alert" tone="danger">
            {error}
          </Notice>
        )
      }
      confirmLoading={readOnly ? undefined : deleting}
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
    />
  );
}
