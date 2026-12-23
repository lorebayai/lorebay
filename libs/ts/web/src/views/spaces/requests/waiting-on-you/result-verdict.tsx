"use client";

import { useTranslations } from "#translator";
import { Button, type ButtonProps } from "@lorebay/ui/button";
import { useRef, useState, type ReactNode } from "react";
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
  fill?: boolean;
  actionSize?: ButtonProps["size"];
  actionDensity?: ButtonProps["density"];
  stickyFooter?: boolean;
  confirmation?: boolean;
  compactTaskKey?: string;
  currentTaskKey?: string;
  alternate?: boolean;
  disabled?: boolean;
  focused?: FocusedReason;
  canAccept?: boolean;
  /** Takes Accept’s place when accepting needs a fresh sign-in. */
  handoff?: ReactNode;
  acceptLabel?: string;
  canRequestChanges?: boolean;
  canDecline?: boolean;
  editorKeys?: { changes?: string; decline?: string };
  mode?: ResultVerdictForm | null;
  onModeChange?: (mode: ResultVerdictForm | null) => void;
  initialMode?: ResultVerdictForm;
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
  fill,
  actionSize,
  actionDensity,
  stickyFooter,
  confirmation,
  compactTaskKey,
  currentTaskKey,
  alternate,
  disabled,
  focused,
  canAccept = true,
  handoff,
  acceptLabel = "Accept result",
  canRequestChanges = true,
  canDecline = true,
  editorKeys,
  mode: modeProp,
  onModeChange,
  initialMode,
  dialog,
  dialogShell,
  dialogCancel,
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
          label: compactTaskKey
            ? "Why are you requesting changes?"
            : "What should change?",
          variant: "required",
          options: changeTags(t),
          placeholder: "Say it in your own words",
          hint: `${asker} gets your words at its next call.`,
          submit: compactTaskKey ? "Request changes" : "Send changes",
          written: true,
        }}
        phone={phone}
        stacked={focused || actionSize ? stacked : undefined}
        fill={fill}
        disabled={disabled}
        focused={focused}
        compactTaskKey={compactTaskKey}
        actionSize={size}
        actionDensity={actionDensity}
        stickyFooter={stickyFooter}
        confirmation={
          confirmation && !compactTaskKey
            ? { blockedLabel: "Write what should change" }
            : undefined
        }
        dialog={dialog}
        dialogShell={dialogShell}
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
          label: compactTaskKey
            ? "Why are you declining this result?"
            : "Why decline?",
          variant: "required",
          options: declineResult(t),
          choiceRequired: boundDecline,
          placeholder: boundDecline ? undefined : "Say it in your own words",
          duplicatePlaceholder: "Which task? Enter its task key",
          duplicateKind: "task",
          submit: "Decline result",
        }}
        phone={phone}
        stacked={focused || actionSize ? stacked : undefined}
        fill={fill}
        disabled={disabled}
        focused={focused}
        compactTaskKey={compactTaskKey}
        currentTaskKey={currentTaskKey}
        actionSize={size}
        actionDensity={actionDensity}
        stickyFooter={stickyFooter}
        confirmation={
          confirmation && !compactTaskKey
            ? { blockedLabel: "Add a reason to decline", tone: "danger" }
            : undefined
        }
        dialog={dialog}
        dialogShell={dialogShell}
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
      dialog={dialog}
      dialogShell={dialogShell}
      dialogCancel={dialogCancel}
      data-stacked={stacked || undefined}
      data-fill={fill || undefined}
    >
      {handoff}
      {canAccept && (
        <Button
          variant={alternate ? "secondary" : "primary"}
          size={size}
          density={actionDensity}
          disabled={actionsDisabled}
          onClick={(event) => {
            onDecide("accepted", undefined, event.detail > 0);
          }}
        >
          {acceptLabel}
        </Button>
      )}
      {canRequestChanges && (
        <Button
          data-verdict="changes"
          size={size}
          density={actionDensity}
          variant={focused ? "ghost" : undefined}
          disabled={actionsDisabled}
          onClick={() => {
            setMode("changes");
          }}
        >
          Request changes…
        </Button>
      )}
      {canDecline && (
        <Button
          data-verdict="decline"
          size={size}
          density={actionDensity}
          variant={focused ? "ghost" : undefined}
          disabled={actionsDisabled}
          onClick={() => {
            setMode("decline");
          }}
        >
          Decline…
        </Button>
      )}
    </ActionRow>
  );
  return children ? children({ actions: row }) : row;
}
