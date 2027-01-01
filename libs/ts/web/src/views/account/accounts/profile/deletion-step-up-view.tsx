"use client";

import { useTranslations } from "#translator";
import { ImpactFace, ImpactSummary } from "@lorebay/ui/change-summary";
import { useFormats } from "@lorebay/ui/format";
import { Button } from "@lorebay/ui/button";
import { Field, FieldLabel } from "@lorebay/ui/field";
import { useMedia } from "@lorebay/ui/goal-live-road";
import { Input } from "@lorebay/ui/input";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { observeBlockScrollEdges } from "@lorebay/ui/scroll-edges";
import { useEffect, useId, useRef, useState } from "react";
import { basedRouteHref } from "../../../../shell/route-navigation";
import { routePath } from "../../../../routes";
import { AccountFocused } from "../sign-up/account-parts";
import {
  deletionConfirmation,
  deletionImpact,
  deletionWaiting,
} from "./deletion-content";
import {
  normalizeConfirmationValue,
  type DeleteAccount,
  type DeletionRefusalOrg,
  type ProfileAccount,
} from "./model";
import impactStyles from "./deletion-content.module.css";
import styles from "./deletion-step-up-view.module.css";

const PHONE_SHEET_MEDIA = "(width < 600px)";

function observeChanges(node: HTMLDivElement | null) {
  return node ? observeBlockScrollEdges(node) : undefined;
}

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
  account,
  terminalName,
  onRetry,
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
  account?: Pick<ProfileAccount, "id" | "name" | "photo">;
  terminalName?: string;
  onRetry?: () => void;
  onDelete: (deletion: DeleteAccount, typed: string) => void;
}) {
  const t = useTranslations();
  const format = useFormats();
  const phone = useMedia(PHONE_SHEET_MEDIA);
  const [draft, setDraft] = useState({
    typed: "",
    target: deletion?.confirmation,
    refusal: deletionRefusal,
  });
  if (
    draft.target !== deletion?.confirmation ||
    draft.refusal !== deletionRefusal
  ) {
    setDraft({
      typed: "",
      target: deletion?.confirmation,
      refusal: deletionRefusal,
    });
  }
  const { typed } = draft;
  const formId = useId();
  const titleRef = useRef<HTMLSpanElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const previousTitle = useRef<string | undefined>(undefined);
  const waiting = deletionRefusal
    ? deletionWaiting(t, deletionRefusal, deletionRefusalOrgs ?? [], webBase)
    : undefined;
  const title = waiting?.title ?? t("web.account.profile.delete.stepUpTitle");
  const action = waiting ? undefined : deletion;
  const canConfirm = action != null;
  useEffect(() => {
    if (
      previousTitle.current !== undefined &&
      previousTitle.current !== title
    ) {
      titleRef.current?.focus({ preventScroll: true });
    } else if (canConfirm) {
      inputRef.current?.focus({ preventScroll: true });
    }
    previousTitle.current = title;
  }, [canConfirm, title]);
  const confirmation = action && deletionConfirmation(t, action);
  const effectsNote = action && (
    <p className={impactStyles.stays}>
      {t("web.account.profile.delete.impactStays")}
    </p>
  );
  const expected =
    action && normalizeConfirmationValue(action.confirmation, action.by);
  const blocked = Boolean(
    action &&
    !action.freshSignInRequired &&
    (!expected || normalizeConfirmationValue(typed, action.by) !== expected),
  );
  const resolvedCancel = safeCancelHref(webBase, cancelHref);
  return (
    <AccountFocused
      title={
        <span
          className={styles.question}
          data-confirming={action != null || undefined}
          tabIndex={-1}
          ref={titleRef}
        >
          {action && account && <ImpactFace {...account} />}
          <span>{title}</span>
        </span>
      }
      trust={
        <span className={styles.terminal}>
          {terminalName
            ? t.rich("web.account.profile.delete.terminalNamed", {
                name: terminalName,
                terminal: (name) => <bdi title={terminalName}>{name}</bdi>,
              })
            : t("web.account.profile.delete.terminalUnnamed")}
        </span>
      }
      description={waiting?.detail}
      className={styles.page}
      width={waiting || onRetry ? "question" : "reading"}
      variant="leading"
      titleSize="section"
      status={false}
      primaryAction={
        <div className={styles.actions}>
          <Button
            variant="secondary"
            size={waiting ? "answer" : "lg"}
            disabled={deleting}
            render={<a href={resolvedCancel} />}
          >
            {t(
              waiting
                ? "web.account.profile.delete.close"
                : "web.account.profile.delete.cancel",
            )}
          </Button>
          {waiting?.primaryAction}
          {action && (
            <Button
              variant={blocked ? "secondary" : "danger"}
              size="lg"
              type="submit"
              form={formId}
              disabled={blocked || deleting}
              focusableWhenDisabled
              loading={deleting}
              loadingLabel={t("web.account.profile.delete.deleting")}
            >
              {blocked
                ? confirmation?.blockedLabel
                : t(
                    action.freshSignInRequired
                      ? "web.account.profile.delete.continueToSignIn"
                      : "web.account.profile.delete.confirm",
                  )}
            </Button>
          )}
        </div>
      }
    >
      <div className={styles.content} ref={observeChanges}>
        {waiting?.rows}
        {action && (
          <>
            <ImpactSummary
              sectionHeadingLevel={2}
              {...deletionImpact(t, format, action, {
                webBase,
                exportHref,
                account,
                viewerId: account?.id ?? action.accountId,
              })}
            />
            {phone && effectsNote}
          </>
        )}
      </div>
      {!phone && effectsNote}
      {action && confirmation && (
        <form
          id={formId}
          noValidate
          onSubmit={(event) => {
            event.preventDefault();
            if (!blocked && !deleting) onDelete(action, typed);
          }}
        >
          <Field>
            <FieldLabel>{confirmation.confirmationLabel}</FieldLabel>
            <Input
              ref={inputRef}
              dir={confirmation.inputMode === "email" ? "ltr" : "auto"}
              value={typed}
              onValueChange={(typed) => {
                setDraft({ ...draft, typed });
              }}
              inputMode={confirmation.inputMode}
              required
              autoComplete="off"
              disabled={deleting}
            />
          </Field>
        </form>
      )}
      {deletion?.lines?.map((line, index) => (
        <p key={index}>{line}</p>
      ))}
      {error &&
        (onRetry ? (
          <OutcomeLine
            outcome={{ kind: "failed", message: error }}
            onRetry={onRetry}
          />
        ) : (
          <Notice role="alert" tone="danger">
            {error}
          </Notice>
        ))}
    </AccountFocused>
  );
}
