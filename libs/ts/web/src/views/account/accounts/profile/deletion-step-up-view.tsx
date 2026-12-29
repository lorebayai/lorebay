"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { Field, FieldLabel, FieldDescription } from "@lorebay/ui/field";
import { Input } from "@lorebay/ui/input";
import { Notice } from "@lorebay/ui/notice";
import { useId, useState } from "react";
import { basedRouteHref } from "../../../../shell/route-navigation";
import { routePath } from "../../../../routes";
import { AccountFocused } from "../sign-up/account-parts";
import {
  deletionAlwaysVisible,
  deletionConfirmation,
  deletionSections,
  deletionSummaryRows,
} from "./deletion-content";
import type { DeleteAccount, DeletionRefusalOrg } from "./model";
import styles from "./deletion-step-up-view.module.css";

function safeCancelHref(webBase: string, cancelHref?: string): string {
  if (
    cancelHref &&
    cancelHref.startsWith("/") &&
    !cancelHref.startsWith("//") &&
    !cancelHref.includes("\\")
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
  const summaryRows = deletion ? deletionSummaryRows(t, deletion) : [];
  const sections = deletion
    ? deletionSections(t, deletion, false, exportHref, () => {})
    : [];
  const resolvedCancel = safeCancelHref(webBase, cancelHref);
  return (
    <AccountFocused
      title={t("web.account.profile.delete.stepUpTitle")}
      description={t("web.account.profile.delete.stepUpLead")}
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
            () => {},
            webBase,
            deletionRefusal,
            deletionRefusalOrgs,
          )}
        {summaryRows.length > 0 && (
          <dl className={styles.summaryList}>
            {summaryRows.map((row, index) => (
              <div
                key={
                  row.id ?? (typeof row.label === "string" ? row.label : index)
                }
              >
                <dt>{row.label}</dt>
                <dd>{row.value}</dd>
              </div>
            ))}
          </dl>
        )}
        {sections.length > 0 && (
          <Disclosure className={styles.disclosure}>
            <DisclosureTrigger variant="detail">
              {t("web.account.profile.delete.seeWhatChanges")}
            </DisclosureTrigger>
            <DisclosurePanel>
              <div className={styles.disclosureBody}>
                {sections.map(({ id, heading, content, rows }) => (
                  <section key={id ?? heading} className={styles.section}>
                    {heading && <h2>{heading}</h2>}
                    {content}
                    {rows && (
                      <dl className={styles.counts}>
                        {rows.map(([label, value, key]) => (
                          <div
                            key={
                              key ??
                              (typeof label === "string" ? label : undefined)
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
              </div>
            </DisclosurePanel>
          </Disclosure>
        )}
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
