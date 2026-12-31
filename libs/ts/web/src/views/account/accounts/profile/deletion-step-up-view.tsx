"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Field, FieldDescription, FieldLabel } from "@lorebay/ui/field";
import { Input } from "@lorebay/ui/input";
import { Notice } from "@lorebay/ui/notice";
import { useId, useState } from "react";
import { basedRouteHref } from "../../../../shell/route-navigation";
import { routePath } from "../../../../routes";
import { AccountFocused } from "../sign-up/account-parts";
import {
  deletionAlwaysVisible,
  deletionConfirmation,
  deletionSummaryLine,
} from "./deletion-content";
import type { DeleteAccount, DeletionRefusalOrg } from "./model";
import styles from "./deletion-step-up-view.module.css";

function safeCancelHref(webBase: string, cancelHref?: string): string {
  if (
    cancelHref &&
    cancelHref.startsWith("/") &&
    !cancelHref.startsWith("//") &&
    !cancelHref.includes("\\") &&
    !cancelHref.startsWith("/u/")
  ) {
    return cancelHref;
  }
  return (
    basedRouteHref(webBase, "settings_profile", {}) ??
    routePath("settings_profile", {})
  );
}

export function DeletionStepUpView({
  deletion,
  deletionRefusal,
  deletionRefusalOrgs,
  error,
  deleting,
  webBase,
  exportHref,
  cancelHref,
  onDelete,
}: {
  deletion?: DeleteAccount;
  deletionRefusal?: string;
  deletionRefusalOrgs?: readonly DeletionRefusalOrg[];
  error?: string;
  deleting?: boolean;
  webBase: string;
  exportHref?: string;
  cancelHref?: string;
  onDelete: (deletion: DeleteAccount, typed: string) => void;
}) {
  const t = useTranslations();
  const [typed, setTyped] = useState("");
  const formId = useId();
  const confirmation = deletion && deletionConfirmation(t, deletion);
  const canConfirm = Boolean(deletion && !deletionRefusal);
  const resolvedCancel = safeCancelHref(webBase, cancelHref);
  const emptyPrompt =
    canConfirm &&
    confirmation &&
    !deletion.freshSignInRequired &&
    typed.trim().length === 0;
  const confirmButtonLabel = emptyPrompt
    ? confirmation.blockedLabel
    : t(
        deletion?.freshSignInRequired
          ? "web.account.profile.delete.continueToSignIn"
          : "web.account.profile.delete.confirm",
      );

  return (
    <AccountFocused
      title={t("web.account.profile.delete.stepUpTitle")}
      description={
        deletion
          ? deletionSummaryLine(t, deletion)
          : t("web.account.profile.delete.timingSentence")
      }
      width="reading"
      variant="leading"
      titleSize="section"
      primaryAction={
        <div className={styles.actions}>
          <Button
            variant="secondary"
            size="lg"
            render={<a href={resolvedCancel} />}
          >
            {t("web.account.profile.delete.cancel")}
          </Button>
          {canConfirm && (
            <Button
              variant={emptyPrompt ? "secondary" : "danger"}
              size="lg"
              type="submit"
              form={formId}
              disabled={emptyPrompt || deleting}
              focusableWhenDisabled
              loading={deleting}
              loadingLabel={t("web.account.profile.delete.deleting")}
            >
              {confirmButtonLabel}
            </Button>
          )}
        </div>
      }
    >
      <div className={styles.content}>
        {!deletion && deletionRefusal && (
          <Notice role="alert" tone="danger">
            {deletionRefusal}
          </Notice>
        )}
        {deletion &&
          deletionAlwaysVisible(
            t,
            deletion,
            false,
            exportHref,
            () => {},
            webBase,
            deletionRefusal,
            deletionRefusalOrgs,
            "h2",
          )}
        {error && (
          <Notice role="alert" tone="danger">
            {error}
          </Notice>
        )}
        {canConfirm && confirmation && (
          <form
            id={formId}
            noValidate
            onSubmit={(event) => {
              event.preventDefault();
              if (emptyPrompt || deleting) return;
              onDelete(deletion, typed);
            }}
          >
            <Field>
              <FieldLabel>{confirmation.confirmationLabel}</FieldLabel>
              <Input
                dir="auto"
                value={typed}
                onValueChange={setTyped}
                inputMode={confirmation.inputMode}
                required
                autoComplete="off"
                disabled={deleting}
              />
              <FieldDescription>
                {confirmation.confirmationDescription}
              </FieldDescription>
            </Field>
          </form>
        )}
      </div>
    </AccountFocused>
  );
}
