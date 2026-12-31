"use client";

import { useTranslations } from "#translator";
import { Check } from "lucide-react";
import { useCallback, useRef, type CSSProperties, type ReactNode } from "react";
import { useFormats } from "../../../format";
import { Icon } from "../../../icon";
import {
  ConfirmDialog,
  type ConfirmDialogProps,
} from "../../../patterns/confirm-dialog";
import { Button } from "../../../primitives/button";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { cx } from "../../../styles/cx";
import { RequestRow, type RequestRowData } from "../../requests/request-row";
import { StatusLabel } from "../status-label";
import styles from "./not-me-action.module.css";
import {
  previewRemaining,
  undoDuration,
  useNotMeAction,
  type NotMeInitialState,
} from "./use-not-me-action";

export type NotMeEffects = {
  goal: string;
  previousDueDate: string;
  removedCheck: { key: string; title: string };
};

type NotMeContext =
  | {
      variant?: "inbox";
      answer: ReactNode;
      relay: ReactNode;
      request: RequestRowData;
      actions?: ReactNode;
      effects?: NotMeEffects;
    }
  | {
      variant: "history";
      decision: ReactNode;
      reopeningDate: string;
    };

export interface NotMeActionLabels {
  notMe: string;
  /** The history variant's trigger. */
  notMeHistory: string;
  takenBack: string;
  undo: string;
  /** The undo countdown, given whole seconds left. */
  seconds: (seconds: number) => string;
  /** Announced after the taken-back state. */
  undoHint: string;
  /** Announced when the request returns to the inbox. */
  reopened: string;
  decision: string;
  /** The history record, given its date. */
  takenBackOn: (date: string) => string;
  /** The inbox record under the reopened request. */
  takenBackRecord: string;
  confirmTitle: string;
  /** Describes the effects being reversed. */
  confirmDescription: (effects: NotMeEffects) => string;
  cancel: string;
  confirm: string;
  /** Shown in the confirmation when taking back fails. */
  confirmFailed: string;
  takeBackFailed: string;
  undoFailed: string;
}

export type NotMeActionProps = NotMeContext & {
  /** A new ID starts a fresh view and invalidates any pending response. */
  decisionId: string;
  initialState?: NotMeInitialState;
  presentation?: ConfirmDialogProps["presentation"];
  /** For a controlled preview of the effects confirmation on first render. */
  defaultConfirmOpen?: boolean;
  className?: string;
  disabled?: boolean;
  onTakeBack: () => void | Promise<void>;
  onUndo: () => void | Promise<void>;
  labels?: Partial<NotMeActionLabels>;
};

function Mark() {
  return (
    <span className={styles.mark}>
      <Icon icon={Check} size="sm" />
    </span>
  );
}

function UndoClock({
  deadline,
  remaining,
  seconds,
}: {
  deadline: number | undefined;
  remaining: number;
  seconds: NotMeActionLabels["seconds"];
}) {
  const preview = deadline === undefined;
  const alignProgress = useCallback(
    (element: HTMLSpanElement | null) => {
      if (element && deadline !== undefined) {
        const elapsed = Math.max(
          0,
          undoDuration - (deadline - performance.now()),
        );
        element.style.animationDelay = `-${String(elapsed)}ms`;
      }
    },
    [deadline],
  );

  return (
    <>
      <span className={styles.numeral} aria-hidden="true">
        {seconds(Math.ceil(remaining / 1_000))}
      </span>
      <span className={styles.track} aria-hidden="true">
        <span
          data-preview={preview || undefined}
          ref={alignProgress}
          style={
            {
              "--not-me-undo-duration": `${String(undoDuration)}ms`,
              "--not-me-preview-scale": previewRemaining / undoDuration,
            } as CSSProperties
          }
        />
      </span>
    </>
  );
}

export function NotMeAction(props: NotMeActionProps) {
  return <NotMeActionView key={props.decisionId} {...props} />;
}

function NotMeActionView(props: NotMeActionProps) {
  const t = useTranslations();
  const formats = useFormats();
  const {
    className,
    defaultConfirmOpen,
    disabled,
    initialState = "recorded",
    onTakeBack,
    onUndo,
    presentation,
  } = props;
  const labels: NotMeActionLabels = {
    notMe: t("ui.compositions.notMeAction.notMe"),
    notMeHistory: t("ui.compositions.notMeAction.notMeHistory"),
    takenBack: t("ui.compositions.notMeAction.takenBack"),
    undo: t("ui.compositions.notMeAction.undo"),
    seconds: (seconds) =>
      t("ui.compositions.notMeAction.seconds", {
        seconds: formats.number(seconds),
      }),
    undoHint: t("ui.compositions.notMeAction.undoHint"),
    reopened: t("ui.compositions.notMeAction.reopened"),
    decision: t("ui.compositions.notMeAction.decision"),
    takenBackOn: (date) =>
      t("ui.compositions.notMeAction.takenBackOn", { date }),
    takenBackRecord: t("ui.compositions.notMeAction.takenBackRecord"),
    confirmTitle: t("ui.compositions.notMeAction.confirmTitle"),
    confirmDescription: ({ goal, previousDueDate, removedCheck }) =>
      t("ui.compositions.notMeAction.confirmDescription", {
        goal,
        previousDueDate,
        checkKey: removedCheck.key,
        checkTitle: removedCheck.title,
      }),
    cancel: t("ui.compositions.notMeAction.cancel"),
    confirm: t("ui.compositions.notMeAction.confirm"),
    confirmFailed: t("ui.compositions.notMeAction.confirmFailed"),
    takeBackFailed: t("ui.compositions.notMeAction.takeBackFailed"),
    undoFailed: t("ui.compositions.notMeAction.undoFailed"),
    ...props.labels,
  };
  const {
    state,
    remaining,
    deadline,
    pending,
    error,
    trigger: triggerRef,
    undoButton,
    reopened,
    run,
    takeBack,
    showUndo,
    undo,
  } = useNotMeAction(initialState, onTakeBack, onUndo);
  const confirmed = useRef(false);
  const history = props.variant === "history";
  const effects = history ? undefined : props.effects;
  const trigger = (
    <Button
      ref={triggerRef}
      size="sm"
      variant="ghost"
      disabled={disabled}
      loading={!effects && pending === "take-back"}
      className={history ? styles.textAction : styles.trigger}
      onClick={effects ? undefined : () => void takeBack()}
    >
      {history ? labels.notMeHistory : labels.notMe}
    </Button>
  );

  return (
    <div
      className={cx(styles.root, className)}
      data-variant={history ? "history" : "inbox"}
      data-state={state}
    >
      <div role="status" className={styles.status}>
        {state === "taken-back" && deadline !== undefined && (
          <VisuallyHidden>
            <StatusLabel object="request" state="taken-back" />.{" "}
            {labels.undoHint}
          </VisuallyHidden>
        )}
        {state === "reopened" && (
          <VisuallyHidden>{labels.reopened}</VisuallyHidden>
        )}
      </div>
      <div className={styles.state} key={state}>
        {state === "taken-back" ? (
          <div className={styles.taken}>
            <Mark />
            <strong>{labels.takenBack}</strong>
            <Button
              className={styles.textAction}
              ref={undoButton}
              size="sm"
              variant="ghost"
              loading={pending === "undo"}
              disabled={disabled}
              onClick={() => void undo()}
            >
              {labels.undo}
            </Button>
            <UndoClock
              deadline={deadline}
              remaining={remaining}
              seconds={labels.seconds}
            />
          </div>
        ) : state === "reopened" ? (
          <div ref={reopened} tabIndex={-1}>
            {history ? (
              <div className={styles.history}>
                <span>{labels.decision}</span>
                <span>{labels.takenBackOn(props.reopeningDate)}</span>
              </div>
            ) : (
              <>
                <RequestRow request={props.request} actions={props.actions} />
                <p className={styles.record}>{labels.takenBackRecord}</p>
              </>
            )}
          </div>
        ) : history ? (
          <div className={styles.history}>
            <span>{labels.decision}</span>
            <span>{props.decision}</span>
            {trigger}
          </div>
        ) : (
          <div className={styles.update}>
            <Mark />
            <div className={styles.body}>
              <p className={styles.answer}>{props.answer}</p>
              <p className={styles.relay}>{props.relay}</p>
            </div>
            {effects ? (
              <ConfirmDialog
                title={labels.confirmTitle}
                description={labels.confirmDescription(effects)}
                trigger={trigger}
                presentation={presentation}
                defaultOpen={defaultConfirmOpen}
                cancelLabel={labels.cancel}
                confirmLabel={labels.confirm}
                onConfirm={async () => {
                  if (await run("take-back")) {
                    confirmed.current = true;
                  } else {
                    throw new Error("The approval could not be taken back.");
                  }
                }}
                onOpenChangeComplete={(open) => {
                  if (!open && confirmed.current) {
                    confirmed.current = false;
                    showUndo();
                  }
                }}
              >
                {error === "take-back" && (
                  <p className={styles.error} role="alert">
                    {labels.confirmFailed}
                  </p>
                )}
              </ConfirmDialog>
            ) : (
              trigger
            )}
          </div>
        )}
      </div>
      {error && (!effects || error === "undo") && (
        <p className={styles.error} role="alert">
          {error === "undo" ? labels.undoFailed : labels.takeBackFailed}
        </p>
      )}
    </div>
  );
}
