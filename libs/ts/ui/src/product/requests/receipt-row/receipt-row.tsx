"use client";

import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { ChevronRight, Eye, Send } from "lucide-react";
import {
  useLayoutEffect,
  useRef,
  type FocusEventHandler,
  type MouseEventHandler,
  type ReactNode,
} from "react";
import type { Translate } from "../../../../messages";
import { Icon } from "../../../icon";
import { Button, type ButtonProps } from "../../../primitives/button";
import { Link } from "../../../primitives/link";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { partClassName } from "../../../styles/part-class-name";
import { ActorMark, type ActorIdentity } from "../../shared/actor-mark";
import { AgentMark, type AgentMarkProps } from "../../shared/agent-mark";
import { AgentQuote } from "../../shared/agent-quote";
import styles from "./receipt-row.module.css";

export type ReceiptTime = {
  label: string;
  /** A machine-readable time or duration suitable for the time element. */
  dateTime: string;
};

type ReadBack = { text?: string; time?: ReceiptTime };
type Sent = { sent: ReceiptTime };
type PickedUp = Sent & { pickedUp: ReceiptTime };

export type SuggestionReceipt =
  | { stage: "draft" }
  | (Sent & { stage: "sent" })
  | (PickedUp & { stage: "picked-up" })
  | (PickedUp & {
      stage: "read-back";
      readBack: ReadBack & { text: string };
      corrected?: boolean;
    })
  | (PickedUp & {
      stage: "addressed";
      readBack?: ReadBack;
      time: ReceiptTime;
      result: { label: string; href: string };
      note?: string;
    })
  | (PickedUp & {
      stage: "not-taken-up";
      readBack?: ReadBack;
      time: ReceiptTime;
      reason: string;
    })
  | (Sent & {
      stage: "not-picked-up";
      wait: ReceiptTime;
      lastCall: { summary: string; trail: string };
    })
  | (Sent & { stage: "withdrawn"; time: ReceiptTime });

export type ReceiptLabels = {
  send: string;
  sendHint: (recipient: string) => string;
  withdraw: string;
  correct: string;
  correctionSent: string;
  reason: string;
  suggestsTo: string;
  anchor: string;
};

export type ReceiptStatusProps = Omit<PartProps<"div">, "children"> & {
  recipient: Pick<AgentMarkProps, "name" | "letter" | "tone" | "harness">;
  receipt: SuggestionReceipt;
  variant?: "line" | "trail";
  /** Whether the trail includes an anticipated read-back from the recipient. */
  expectsReadBack?: boolean;
  onSend?: ButtonProps["onClick"];
  onWithdraw?: MouseEventHandler<HTMLButtonElement>;
  onCorrect?: MouseEventHandler<HTMLButtonElement>;
  /** An inline action after the time in the Withdrawn status line. */
  withdrawnAction?: ReactNode;
  labels?: Partial<ReceiptLabels>;
};

export type ReceiptRowProps = ReceiptStatusProps & {
  author: ActorIdentity;
  suggestion: string;
  anchor: string;
};

function Clock({ time }: { time: ReceiptTime }) {
  return (
    <time className={styles.clock} dateTime={time.dateTime}>
      {time.label}
    </time>
  );
}

function Separator() {
  return <span aria-hidden="true">·</span>;
}

function Action({
  children,
  onClick,
  staged,
  actionId,
}: {
  children: string;
  onClick?: MouseEventHandler<HTMLButtonElement>;
  staged?: boolean;
  actionId?: string;
}) {
  if (!onClick && !staged) return null;
  return (
    <Link
      className={styles.action}
      data-testid={actionId}
      render={<button type="button" onClick={onClick} disabled={!onClick} />}
    >
      {children}
    </Link>
  );
}

function ResultLink({
  result,
}: {
  result: Extract<SuggestionReceipt, { stage: "addressed" }>["result"];
}) {
  return (
    <Link className={styles.result} href={result.href}>
      {result.label}
      <Icon className={styles.glyph} icon={ChevronRight} />
    </Link>
  );
}

type RecordedReceipt = Exclude<SuggestionReceipt, { stage: "draft" }>;

type ProgressProps = {
  receipt: RecordedReceipt;
  withdraw: ReactNode;
  correction: ReactNode;
  reason: ReactNode;
  correctionSent: string;
};

function Line({
  receipt,
  withdraw,
  correction,
  reason,
  correctionSent,
  withdrawnAction,
}: ProgressProps & Pick<ReceiptStatusProps, "withdrawnAction">) {
  const t = useTranslations();
  switch (receipt.stage) {
    case "sent":
      return (
        <>
          <Icon className={styles.glyph} icon={Send} />
          <b>{t("ui.requests.receiptRow.sent")}</b>
          <Separator />
          <Clock time={receipt.sent} />
          {withdraw && (
            <>
              <Separator />
              {withdraw}
            </>
          )}
        </>
      );
    case "picked-up":
    case "read-back":
      return (
        <>
          <Icon className={styles.glyph} icon={Eye} />
          <b>{t("ui.requests.receiptRow.pickedUp")}</b>
          <Separator />
          <Clock time={receipt.pickedUp} />
          {receipt.stage === "read-back" && (
            <span className={styles.read}>
              <span dir="auto">
                {receipt.readBack.text}
                {receipt.corrected && (
                  <>
                    {" "}
                    <span>{correctionSent}</span>
                  </>
                )}
              </span>
              {!receipt.corrected && correction}
            </span>
          )}
        </>
      );
    case "addressed":
      return (
        <>
          <b>{t("ui.requests.receiptRow.addressed")}</b>
          <Separator />
          <Clock time={receipt.time} />
          <Separator />
          <ResultLink result={receipt.result} />
          {receipt.note && <span className={styles.read}>{receipt.note}</span>}
        </>
      );
    case "not-taken-up":
      return (
        <>
          <b>{t("ui.requests.receiptRow.notTakenUp")}</b>
          <Separator />
          <Clock time={receipt.time} />
          <div className={styles.reason}>{reason}</div>
        </>
      );
    case "withdrawn":
      return (
        <>
          <b>{t("ui.requests.receiptRow.withdrawn")}</b>
          <Separator />
          <Clock time={receipt.time} />
          {withdrawnAction && (
            <>
              <Separator />
              {withdrawnAction}
            </>
          )}
        </>
      );
    case "not-picked-up":
      return (
        <>
          <b>{t("ui.requests.receiptRow.notPickedUp")}</b>
          <Separator />
          <Clock time={receipt.wait} />
          <Separator />
          <span>{receipt.lastCall.summary}</span>
          <Separator />
          {withdraw}
        </>
      );
  }
}

function Step({
  label,
  reached = false,
  time,
  outcome,
  children,
}: {
  label: string;
  reached?: boolean;
  time?: ReceiptTime;
  outcome?: "addressed" | "waiting";
  children?: ReactNode;
}) {
  const t = useTranslations();
  return (
    <li className={styles.step} data-reached={reached} data-outcome={outcome}>
      <span>
        {label}
        {!reached && (
          <>
            {" "}
            <VisuallyHidden>
              {t("ui.requests.receiptRow.pending")}
            </VisuallyHidden>
          </>
        )}
      </span>
      {time && <Clock time={time} />}
      {children}
    </li>
  );
}

function Trail({
  receipt,
  withdraw,
  correction,
  reason,
  expectsReadBack,
}: ProgressProps & { expectsReadBack: boolean }) {
  const t = useTranslations();
  const sent = (
    <Step label={t("ui.requests.receiptRow.sent")} reached time={receipt.sent}>
      {withdraw}
    </Step>
  );

  if (receipt.stage === "withdrawn") {
    return (
      <>
        {sent}
        <Step
          label={t("ui.requests.receiptRow.withdrawn")}
          reached
          time={receipt.time}
        />
      </>
    );
  }

  const pickedUp = "pickedUp" in receipt ? receipt.pickedUp : undefined;
  const readBack = "readBack" in receipt ? receipt.readBack : undefined;

  return (
    <>
      {sent}
      <Step
        label={t("ui.requests.receiptRow.pickedUp")}
        reached={Boolean(pickedUp)}
        time={pickedUp}
      />
      {(expectsReadBack || readBack) && (
        <Step
          label={t("ui.requests.receiptRow.readBack")}
          reached={Boolean(readBack)}
          time={readBack?.time}
        >
          {readBack?.text && (
            <span className={styles.read} dir="auto">
              {readBack.text}
            </span>
          )}
          {correction}
        </Step>
      )}
      {receipt.stage === "not-picked-up" ? (
        <Step
          label={t("ui.requests.receiptRow.notPickedUp")}
          reached
          time={receipt.wait}
          outcome="waiting"
        >
          <span className={styles.read}>{receipt.lastCall.trail}</span>
        </Step>
      ) : receipt.stage === "not-taken-up" ? (
        <Step
          label={t("ui.requests.receiptRow.notTakenUp")}
          reached
          time={receipt.time}
        >
          <div className={styles.reason}>{reason}</div>
        </Step>
      ) : receipt.stage === "addressed" ? (
        <Step
          label={t("ui.requests.receiptRow.addressed")}
          reached
          time={receipt.time}
          outcome="addressed"
        >
          <span className={styles.read}>
            <ResultLink result={receipt.result} />
          </span>
          {receipt.note && <span className={styles.read}>{receipt.note}</span>}
        </Step>
      ) : (
        <Step label={t("ui.requests.receiptRow.addressed")} />
      )}
    </>
  );
}

function announcement(
  t: Translate,
  receipt: SuggestionReceipt,
  recipient: string,
) {
  switch (receipt.stage) {
    case "draft":
      return "";
    case "sent":
      return t("ui.requests.receiptRow.announcedSent", {
        time: receipt.sent.label,
      });
    case "picked-up":
      return t("ui.requests.receiptRow.announcedPickedUp", {
        recipient,
        time: receipt.pickedUp.label,
      });
    case "read-back":
      return receipt.corrected
        ? t("ui.requests.receiptRow.announcedCorrected", { recipient })
        : t("ui.requests.receiptRow.announcedReadBack", {
            text: receipt.readBack.text,
          });
    case "addressed":
      return t("ui.requests.receiptRow.announcedAddressed");
    case "not-taken-up":
      return t("ui.requests.receiptRow.announcedNotTakenUp");
    case "not-picked-up":
      return t("ui.requests.receiptRow.announcedNotPickedUp");
    case "withdrawn":
      return t("ui.requests.receiptRow.announcedWithdrawn");
  }
}

export function ReceiptStatus({
  recipient,
  receipt,
  variant = "line",
  expectsReadBack = true,
  onSend,
  onWithdraw,
  onCorrect,
  withdrawnAction,
  labels: labelOverrides,
  className,
  render,
  ...props
}: ReceiptStatusProps) {
  const t = useTranslations();
  const labels: ReceiptLabels = {
    send: t("ui.requests.receiptRow.send"),
    sendHint: (recipient) =>
      t("ui.requests.receiptRow.sendHint", { recipient }),
    withdraw: t("ui.requests.receiptRow.withdraw"),
    correct: t("ui.requests.receiptRow.correct"),
    correctionSent: t("ui.requests.receiptRow.correctionSent"),
    reason: t("ui.requests.receiptRow.reason"),
    suggestsTo: t("ui.requests.receiptRow.suggestsTo"),
    anchor: t("ui.requests.receiptRow.anchor"),
    ...labelOverrides,
  };
  const progress = useRef<HTMLDivElement>(null);
  const draft = useRef<HTMLButtonElement>(null);
  const focused = useRef<HTMLElement | null>(null);
  const corrected = receipt.stage === "read-back" && receipt.corrected;

  useLayoutEffect(() => {
    const previous = focused.current;
    if (!previous || previous.isConnected) return;
    focused.current = null;
    const { activeElement, body } = previous.ownerDocument;
    if (activeElement !== body) return;

    const next =
      draft.current ??
      progress.current?.querySelector<HTMLElement>(
        "button:not(:disabled), a[href], summary",
      ) ??
      progress.current;
    next?.focus({ preventScroll: true });
  });

  const trackFocus: FocusEventHandler<HTMLDivElement> = (event) => {
    if (event.target instanceof HTMLElement) {
      focused.current = event.target;
    }
  };

  const releaseFocus: FocusEventHandler<HTMLDivElement> = (event) => {
    const target = event.target;
    if (focused.current !== target) return;
    if (event.relatedTarget) {
      focused.current = null;
      return;
    }

    // A blur from DOM removal may fire before the focused node is detached.
    queueMicrotask(() => {
      if (focused.current === target && target.isConnected) {
        focused.current = null;
      }
    });
  };

  const canShowWithdraw =
    receipt.stage === "not-picked-up" ||
    (receipt.stage === "sent" && onWithdraw);
  const withdraw = canShowWithdraw && (
    <Action onClick={onWithdraw} staged={receipt.stage === "not-picked-up"}>
      {labels.withdraw}
    </Action>
  );
  const correction =
    receipt.stage === "read-back" &&
    (corrected ? (
      <span className={styles.read}>{labels.correctionSent}</span>
    ) : (
      <Action onClick={onCorrect} actionId="receipt-correct">
        {labels.correct}
      </Action>
    ));
  const reason = receipt.stage === "not-taken-up" && (
    <AgentQuote
      agent={recipient}
      text={receipt.reason}
      label={labels.reason}
      variant="reason"
    />
  );

  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.status, className),
        "data-variant": variant,
        "data-state": receipt.stage,
        children: (
          <>
            {receipt.stage === "draft" ? (
              <div
                className={styles.draft}
                onFocusCapture={trackFocus}
                onBlurCapture={releaseFocus}
              >
                <Button
                  ref={draft}
                  variant="primary"
                  leadingIcon={Send}
                  onClick={onSend}
                  disabled={!onSend}
                >
                  {labels.send}
                </Button>
                <span className={styles.hint}>
                  {labels.sendHint(recipient.name)}
                </span>
              </div>
            ) : (
              <div
                ref={progress}
                key={receipt.stage}
                className={styles.progress}
                onFocusCapture={trackFocus}
                onBlurCapture={releaseFocus}
                tabIndex={-1}
              >
                {variant === "line" ? (
                  <div className={styles.line}>
                    <Line
                      receipt={receipt}
                      withdraw={withdraw}
                      correction={correction}
                      reason={reason}
                      correctionSent={labels.correctionSent}
                      withdrawnAction={withdrawnAction}
                    />
                  </div>
                ) : (
                  <ol
                    className={styles.trail}
                    role="list"
                    aria-label={t("ui.requests.receiptRow.trailLabel")}
                  >
                    <Trail
                      receipt={receipt}
                      withdraw={withdraw}
                      correction={correction}
                      reason={reason}
                      correctionSent={labels.correctionSent}
                      expectsReadBack={expectsReadBack}
                    />
                  </ol>
                )}
              </div>
            )}
            <VisuallyHidden role="status">
              {announcement(t, receipt, recipient.name)}
            </VisuallyHidden>
          </>
        ),
      },
      props,
    ),
    render,
  );
}

export function ReceiptRow({
  author,
  recipient,
  suggestion,
  anchor,
  receipt,
  variant = "line",
  expectsReadBack,
  onSend,
  onWithdraw,
  onCorrect,
  withdrawnAction,
  labels,
  className,
  render,
  ...props
}: ReceiptRowProps) {
  const t = useTranslations();
  const anchorLabel = labels?.anchor ?? t("ui.requests.receiptRow.anchor");
  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.receipt, className),
        "data-variant": variant,
        children: (
          <>
            <div className={styles.identities}>
              {labels?.suggestsTo ? (
                <>
                  <ActorMark actor={author} />
                  <span>{labels.suggestsTo}</span>
                  <AgentMark {...recipient} />
                </>
              ) : (
                t.rich("ui.requests.receiptRow.suggestsToLine", {
                  author: () => <ActorMark actor={author} />,
                  span: (chunks) => <span>{chunks}</span>,
                  recipient: () => <AgentMark {...recipient} />,
                })
              )}
            </div>
            <p className={styles.suggestion} dir="auto">
              “<bdi>{suggestion}</bdi>”
            </p>
            <p className={styles.anchor}>
              {anchorLabel} <bdi>{anchor}</bdi>
            </p>
            <ReceiptStatus
              recipient={recipient}
              receipt={receipt}
              variant={variant}
              expectsReadBack={expectsReadBack}
              onSend={onSend}
              onWithdraw={onWithdraw}
              onCorrect={onCorrect}
              withdrawnAction={withdrawnAction}
              labels={labels}
            />
          </>
        ),
      },
      props,
    ),
    render,
  );
}
