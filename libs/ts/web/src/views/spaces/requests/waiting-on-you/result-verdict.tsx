"use client";

import { useTranslations } from "#translator";
import { Button, type ButtonProps } from "@lorebay/ui/button";
import { isTextRead, ReadFirstButton } from "@lorebay/ui/read-first";
import type { ReasonFieldValue } from "@lorebay/ui/reason-field";
import {
  useEffect,
  useEffectEvent,
  useRef,
  useState,
  type ComponentType,
  type ReactNode,
} from "react";
import { useKeptDraft } from "../../../../shell/kept-draft";
import {
  ActionRow,
  type DialogPlacement,
  type SplitDecisionLayout,
} from "./action-row";
import {
  changeTags,
  declineResult,
  emptyReason,
  ReasonForm,
  type FocusedReason,
} from "./decision-reason";
import type { DecisionDetails } from "../request";

export type ResultVerdict = "accepted" | "changes" | "declined";
export type ResultVerdictForm = "changes" | "decline";

interface ResultVerdictProps extends DialogPlacement {
  asker: string;
  agentGone?: boolean;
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
  needsRest?: boolean;
  restLabel?: string;
  onShowRest?: () => void;
  /** The ID a typed reason is kept by across a reload. */
  keptAs?: string;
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
  agentGone,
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
  needsRest,
  restLabel,
  onShowRest,
  keptAs,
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
  const [picked, setPicked] = useState<ResultVerdictForm | null | undefined>(
    initialMode,
  );
  const [changes, setChanges, changesKept] = useKeptDraft(
    keptAs,
    "changes",
    emptyReason,
  );
  const [decline, setDecline, declineKept] = useKeptDraft(
    keptAs,
    "result-decline",
    emptyReason,
  );
  const reopened = changesKept
    ? "changes"
    : declineKept
      ? "decline"
      : undefined;
  const mode =
    modeProp === undefined
      ? picked === undefined
        ? (reopened ?? null)
        : picked
      : modeProp;
  // A page that holds the open form hears of a reason kept from before a reload.
  const reopen = useEffectEvent((form: ResultVerdictForm) => {
    onModeChange?.(form);
  });
  useEffect(() => {
    if (reopened) reopen(reopened);
  }, [reopened]);
  const setMode = (form: ResultVerdictForm | null) => {
    setPicked(form);
    onModeChange?.(form);
  };
  const keptDraft = (
    value: ReasonFieldValue,
    onValueChange: (value: ReasonFieldValue) => void,
  ) =>
    keptAs
      ? {
          value,
          onValueChange,
          focus:
            (Boolean(picked) || !reopened) && (focused?.focusOnOpen ?? true),
        }
      : undefined;
  const actions = useRef<HTMLElement>(null);
  const size = actionSize ?? (phone ? "touch" : "lg");
  const actionsDisabled = Boolean(disabled || focused?.disabled);
  const boundDecline = editorKeys?.decline !== undefined;

  function cancel(form: ResultVerdictForm) {
    (form === "changes" ? setChanges : setDecline)(emptyReason);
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
        draft={keptDraft(changes, setChanges)}
        form={{
          label: t(
            compactTaskKey
              ? "web.requests.resultVerdict.whyRequestChanges"
              : "web.requests.resultVerdict.whatShouldChange",
          ),
          variant: "required",
          options: changeTags(t),
          tagDisclosure: agentGone
            ? t("web.requests.reasonForm.optionalLabel", {
                label: t("web.requests.reasonForm.tag"),
              })
            : undefined,
          placeholder: t("web.requests.resultVerdict.ownWordsPlaceholder"),
          hint:
            agentGone || !focused || compactTaskKey
              ? t(
                  agentGone
                    ? "web.requests.decisionView.askerGone"
                    : "web.requests.decisionView.askerNextCall",
                  {
                    asker: `\u2068${asker}\u2069`,
                  },
                )
              : undefined,
          submit: t(
            compactTaskKey || agentGone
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
        draft={keptDraft(decline, setDecline)}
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
          needsRest={needsRest}
          restLabel={restLabel}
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
