"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Field, FieldLabel, FieldDescription } from "@lorebay/ui/field";
import { Input } from "@lorebay/ui/input";
import { Notice } from "@lorebay/ui/notice";
import { useId, useState } from "react";
import { AccountFocused } from "../sign-up/account-parts";
import { deletionSections, deletionConfirmation } from "./deletion-content";
import type { DeleteAccount, DeletionRefusalOrg } from "./model";
import styles from "./deletion-step-up-view.module.css";

export function DeletionStepUpView({
  deletion,
  deletionRefusal,
  deletionRefusalOrgs,
  error,
  deleting,
  webBase,
  exportHref,
  onDelete,
}: {
  deletion?: DeleteAccount;
  deletionRefusal?: string;
  deletionRefusalOrgs?: readonly DeletionRefusalOrg[];
  error?: string;
  deleting?: boolean;
  webBase: string;
  exportHref?: string;
  onDelete: (deletion: DeleteAccount, typed: string) => void;
}) {
  const t = useTranslations();
  const [typed, setTyped] = useState("");
  const formId = useId();
  const confirmation = deletion && deletionConfirmation(t, deletion);
  const canConfirm = Boolean(deletion && !deletionRefusal);
  return (
    <AccountFocused
      title={t("web.account.profile.delete.stepUpTitle")}
      description={t("web.account.profile.delete.stepUpLead")}
      titleSize="section"
      primaryAction={
        canConfirm && (
          <Button
            variant="danger"
            size="lg"
            type="submit"
            form={formId}
            disabled={deleting}
            loading={deleting}
            loadingLabel={t("web.account.profile.delete.deleting")}
          >
            {t(
              deletion?.freshSignInRequired
                ? "web.account.profile.delete.continueToSignIn"
                : "web.account.profile.delete.confirm",
            )}
          </Button>
        )
      }
    >
      <div className={styles.content}>
        {!deletion && deletionRefusal && (
          <Notice role="alert" tone="danger">
            {deletionRefusal}
          </Notice>
        )}
        {deletion &&
          deletionSections(
            t,
            deletion,
            false,
            exportHref,
            () => {},
            webBase,
            deletionRefusal,
            deletionRefusalOrgs,
          ).map(({ id, heading, content, rows }) => (
            <section key={id ?? heading} className={styles.section}>
              {heading && <h2>{heading}</h2>}
              {content}
              {rows && (
                <dl className={styles.counts}>
                  {rows.map(([label, value, key]) => (
                    <div
                      key={
                        key ?? (typeof label === "string" ? label : undefined)
                      }
                    >
                      <dt>{label}</dt>
                      <dd>{value}</dd>
                    </div>
                  ))}
                </dl>
              )}
            </section>
          ))}
        {error && (
          <Notice role="alert" tone="danger">
            {error}
          </Notice>
        )}
        {canConfirm && confirmation && (
          <form
            id={formId}
            onSubmit={(event) => {
              event.preventDefault();
              if (deleting) return;
              onDelete(deletion, typed);
            }}
          >
            <Field>
              <FieldLabel>{confirmation.confirmationLabel}</FieldLabel>
              <Input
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
