"use client";

import { useTranslations } from "#translator";
import { Button, type ButtonProps } from "@lorebay/ui/button";
import { isTextRead, ReadFirstButton } from "@lorebay/ui/read-first";
import { useRef, useState, type ComponentType, type ReactNode } from "react";
import {
  ActionRow,
  type DialogPlacement,
  type SplitDecisionLayout,
} from "./action-row";
import {
  changeTags,
  declineResult,
  ReasonForm,
  type FocusedReason,
} from "./decision-reason";
import type { DecisionDetails } from "../request";

export type ResultVerdict = "accepted" | "changes" | "declined";
export type ResultVerdictForm = "changes" | "decline";

interface ResultVerdictProps extends DialogPlacement {
  asker: string;
  phone: boolean;
  stacked?: boolean;
  actionSize?: ButtonProps["size"];
  actionDensity?: ButtonProps["density"];
  stickyFooter?: boolean;
  /** A short landscape bar, whose buttons share one row. */
  compact?: boolean;
  confirmation?: boolean;
  compactTaskKey?: string;
  currentTaskKey?: string;
  alternate?: boolean;
  disabled?: boolean;
  focused?: FocusedReason;
  canAccept?: boolean;
  /** Key of the text marker that must be shown before Accept unlocks. */
  textKey?: string;
  onShowRest?: () => void;
  /** Takes Accept’s place when accepting needs a fresh sign-in. */
  handoff?: ReactNode;
  acceptLabel?: string;
  canRequestChanges?: boolean;
  canDecline?: boolean;
  editorKeys?: { changes?: string; decline?: string };
  mode?: ResultVerdictForm | null;
  onModeChange?: (mode: ResultVerdictForm | null) => void;
  initialMode?: ResultVerdictForm;
  /** Draws every action row, the reason forms' included. */
  footer?: ComponentType<{ children: ReactNode }>;
  overlayReasons?: boolean;
  onCancel?: () => void;
  error?: string;
  onClearError?: () => void;
  children?: SplitDecisionLayout;
  onDecide: (
    verdict: ResultVerdict,
    reason?: string,
    pointer?: boolean,
    details?: DecisionDetails,
  ) => void;
}

export function ResultVerdictActions({
  asker,
  phone,
  stacked,
  actionSize,
  actionDensity,
  stickyFooter,
  compact,
  confirmation,
  compactTaskKey,
  currentTaskKey,
  alternate,
  disabled,
  focused,
  canAccept = true,
  textKey,
  onShowRest,
  handoff,
  acceptLabel,
  canRequestChanges = true,
  canDecline = true,
  editorKeys,
  mode: modeProp,
  onModeChange,
  initialMode,
  dialog,
  dialogShell,
  dialogCancel,
  footer: Footer,
  overlayReasons,
  onCancel,
  error,
  onClearError,
  children,
  onDecide,
}: ResultVerdictProps) {
  const t = useTranslations();
  const [draft, setDraft] = useState<ResultVerdictForm | null>(
    initialMode ?? null,
  );
  const mode = modeProp === undefined ? draft : modeProp;
  const setMode = onModeChange ?? setDraft;
  const actions = useRef<HTMLElement>(null);
  const size = actionSize ?? (phone ? "touch" : "lg");
  const actionsDisabled = Boolean(disabled || focused?.disabled);
  const boundDecline = editorKeys?.decline !== undefined;

  function cancel(form: ResultVerdictForm) {
    if (onCancel) {
      onCancel();
      return;
    }
    setMode(null);
    requestAnimationFrame(() =>
      actions.current
        ?.querySelector<HTMLElement>(`[data-verdict="${form}"]`)
        ?.focus(),
    );
  }

  if (mode === "changes" && canRequestChanges)
    return (
      <ReasonForm
        key={editorKeys?.changes ?? "changes"}
        form={{
          label: t(
            compactTaskKey
              ? "web.requests.resultVerdict.whyRequestChanges"
              : "web.requests.resultVerdict.whatShouldChange",
          ),
          variant: "required",
          options: changeTags(t),
          placeholder: t("web.requests.resultVerdict.ownWordsPlaceholder"),
          hint: t("web.requests.decisionView.askerNextCall", {
            asker: `\u2068${asker}\u2069`,
          }),
          submit: t(
            compactTaskKey
              ? "web.requests.resultVerdict.requestChanges"
              : "web.requests.resultVerdict.sendChanges",
          ),
          written: true,
        }}
        phone={phone}
        stacked={focused || actionSize ? stacked : undefined}
        disabled={disabled}
        focused={focused}
        compactTaskKey={compactTaskKey}
        actionSize={size}
        actionDensity={actionDensity}
        stickyFooter={stickyFooter}
        compact={compact}
        confirmation={
          confirmation && !compactTaskKey
            ? {
                blockedLabel: t(
                  "web.requests.resultVerdict.writeWhatShouldChange",
                ),
              }
            : undefined
        }
        dialog={dialog}
        dialogShell={dialogShell}
        footer={Footer}
        overlay={overlayReasons}
        error={error}
        onClearError={onClearError}
        send={(reason, choice) => {
          onDecide("changes", reason, undefined, {
            reasonChoice: choice.selectedId,
            reasonText: choice.text,
          });
        }}
        cancel={() => {
          cancel("changes");
        }}
      >
        {children}
      </ReasonForm>
    );

  if (mode === "decline" && canDecline)
    return (
      <ReasonForm
        key={editorKeys?.decline ?? "decline"}
        form={{
          label: t(
            compactTaskKey
              ? "web.requests.resultVerdict.whyDeclineResult"
              : "web.requests.resultVerdict.whyDecline",
          ),
          variant: "required",
          options: declineResult(t),
          choiceRequired: boundDecline,
          placeholder: boundDecline
            ? undefined
            : t("web.requests.resultVerdict.ownWordsPlaceholder"),
          duplicatePlaceholder: t(
            "web.requests.resultVerdict.duplicateTaskPlaceholder",
          ),
          duplicateKind: "task",
          submit: t("web.requests.resultVerdict.declineResult"),
        }}
        phone={phone}
        stacked={focused || actionSize ? stacked : undefined}
        disabled={disabled}
        focused={focused}
        compactTaskKey={compactTaskKey}
        currentTaskKey={currentTaskKey}
        actionSize={size}
        actionDensity={actionDensity}
        stickyFooter={stickyFooter}
        compact={compact}
        confirmation={
          confirmation && !compactTaskKey
            ? {
                blockedLabel: t(
                  "web.requests.resultVerdict.addReasonToDecline",
                ),
                tone: "danger",
              }
            : undefined
        }
        dialog={dialog}
        dialogShell={dialogShell}
        footer={Footer}
        overlay={overlayReasons}
        error={error}
        onClearError={onClearError}
        send={(reason, choice) => {
          onDecide("declined", reason, undefined, {
            reasonChoice: choice.selectedId,
            reasonText:
              !boundDecline || choice.selectedId === "duplicate"
                ? choice.text
                : undefined,
          });
        }}
        cancel={() => {
          cancel("decline");
        }}
      >
        {children}
      </ReasonForm>
    );

  const row = (
    <ActionRow
      ref={actions}
      dialog={Footer ? true : dialog}
      dialogShell={Footer ? true : dialogShell}
      dialogCancel={dialogCancel}
      compact={compact}
    >
      {handoff}
      {canAccept && (
        <ReadFirstButton
          textKey={textKey}
          onShowRest={onShowRest}
          variant={alternate ? "secondary" : "primary"}
          size={size}
          density={actionDensity}
          disabled={actionsDisabled}
          onClick={(event) => {
            if (!isTextRead(textKey)) return;
            onDecide("accepted", undefined, event.detail > 0);
          }}
        >
          {acceptLabel ?? t("web.requests.resultVerdict.acceptResult")}
        </ReadFirstButton>
      )}
      {canRequestChanges && (
        <Button
          data-verdict="changes"
          size={size}
          density={actionDensity}
          variant={focused && !Footer ? "ghost" : undefined}
          disabled={actionsDisabled}
          onClick={() => {
            setMode("changes");
          }}
        >
          {t("web.requests.resultVerdict.requestChangesEllipsis")}
        </Button>
      )}
      {canDecline && (
        <Button
          data-verdict="decline"
          size={size}
          density={actionDensity}
          variant={focused && !Footer ? "ghost" : undefined}
          disabled={actionsDisabled}
          onClick={() => {
            setMode("decline");
          }}
        >
          {t("web.requests.resultVerdict.declineEllipsis")}
        </Button>
      )}
    </ActionRow>
  );
  if (Footer) return <Footer>{row}</Footer>;
  return children ? children({ actions: row }) : row;
}
