"use client";

import { AgentMark } from "@lorebay/ui/agent-mark";
import { Button } from "@lorebay/ui/button";
import { Field, FieldDescription, FieldLabel } from "@lorebay/ui/field";
import { Icon } from "@lorebay/ui/icon";
import { isolateValues, LtrValue } from "@lorebay/ui/ltr-value";
import { Notice } from "@lorebay/ui/notice";
import { RequestChip } from "@lorebay/ui/request-chip";
import { RequestPane } from "@lorebay/ui/request-pane";
import { Textarea } from "@lorebay/ui/textarea";
import { Check } from "lucide-react";
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { ActionDialog } from "../../../../shell/dialog-parts";
import {
  OverlayPresence,
  type OverlayLifecycle,
} from "../../../../shell/overlay-presence";
import { ownAgentApprovalSettled, type OwnAgentApproval } from "./model";
import css from "./own-agent-approval.module.css";

export type OwnAgentApprovalViewProps = {
  approval: OwnAgentApproval;
  presentation: "inbox" | "step-up";
  phone: boolean;
  /** Takes the place of the actions while the approval itself is open. */
  resolution?: ReactNode;
  disabled?: boolean;
  /** A decision is being sent: both actions ignore presses and keep keyboard focus. */
  deciding?: boolean;
  error?: string;
  /** Redraws the error, so a repeated one is announced again. */
  errorKey?: number;
  approveLabel?: string;
  contextLabel?: string;
  approveAccessibleName?: string;
  approveBlocked?: string;
  back?: ReactNode;
  afterActions?: ReactNode;
  details?: ReactNode;
  onApprove?: () => void;
  onDecline?: (reason?: string) => void;
};

function Heading({
  approval,
  presentation,
}: Pick<OwnAgentApprovalViewProps, "approval" | "presentation">) {
  const Tag = presentation === "step-up" ? "h1" : "h2";
  return (
    <Tag className={css.title} tabIndex={-1} data-pane-heading dir="auto">
      {isolateValues(approval.title)}
    </Tag>
  );
}

function Block({
  approval,
  presentation,
  contextLabel = "Personal namespace",
  details,
}: Pick<
  OwnAgentApprovalViewProps,
  "approval" | "presentation" | "contextLabel" | "details"
>) {
  const { asker } = approval;
  return (
    <div className={css.block}>
      <p className={css.context}>{contextLabel}</p>
      <Heading approval={approval} presentation={presentation} />
      <p className={css.byline}>
        <AgentMark
          name={asker.name}
          harness={asker.harness}
          tone={asker.tone}
        />
        <span dir="auto">for {asker.sponsor}</span>
        <span>
          · Approval · <bdi>{approval.age}</bdi> ·{" "}
          <LtrValue>{approval.requestKey}</LtrValue>
        </span>
      </p>
      {approval.facts.length > 0 && (
        <dl className={css.facts}>
          {approval.facts.map(({ label, value }) => (
            <div key={label}>
              <dt>{label}</dt>
              <dd dir="auto">{isolateValues(value)}</dd>
            </div>
          ))}
        </dl>
      )}
      {details}
    </div>
  );
}

function Receipt({ approval }: { approval: OwnAgentApproval }) {
  const { receipt, asker } = approval;
  if (approval.state === "withdrawn")
    return (
      <p className={css.receipt} role="status">
        Withdrawn · {receipt?.words ?? "This request is no longer open."}{" "}
        {asker.name} was told.
      </p>
    );
  if (!receipt)
    return (
      <p className={css.receipt} role="status">
        {approval.state === "declined" ? "Declined" : "Already decided"}
      </p>
    );
  const { words, actor } = receipt;
  return (
    <p className={css.receipt} role="status">
      <Icon icon={Check} />
      <span>
        {approval.state === "declined"
          ? `Declined by ${actor} · ${words} · ${asker.name} told`
          : [
              words,
              `Approved by ${[actor, receipt.channel].filter(Boolean).join(" ")}`,
              receipt.time,
            ]
              .filter(Boolean)
              .join(" · ")}
      </span>
    </p>
  );
}

function DeclineDialog({
  lifecycle,
  approval,
  phone,
  onDecline,
  onClose,
  finalFocus,
}: {
  lifecycle: OverlayLifecycle;
  approval: OwnAgentApproval;
  phone: boolean;
  onDecline: (reason?: string) => void;
  onClose: () => void;
  finalFocus: () => HTMLElement | null;
}) {
  const [reason, setReason] = useState("");
  const keep = (
    <Button size="page-action" variant="ghost" onClick={onClose}>
      Keep request open
    </Button>
  );
  const decline = (
    <Button
      size="page-action"
      variant="primary"
      onClick={() => {
        onDecline(reason.trim() || undefined);
      }}
    >
      Decline request
    </Button>
  );
  return (
    <ActionDialog
      {...lifecycle}
      backLabel="Keep request open"
      title="Why decline?"
      phone={phone}
      onClose={onClose}
      finalFocus={finalFocus}
      actions={
        <>
          {phone ? decline : keep}
          {phone ? keep : decline}
        </>
      }
    >
      <Field className={css.reason}>
        <FieldLabel>
          Reason <span className={css.muted}>Optional</span>
        </FieldLabel>
        <Textarea rows={3} value={reason} onValueChange={setReason} />
        <FieldDescription>
          <bdi>{approval.asker.name}</bdi> gets your words.
        </FieldDescription>
      </Field>
    </ActionDialog>
  );
}

export function OwnAgentApprovalView({
  approval,
  presentation,
  phone,
  resolution,
  disabled = false,
  deciding = false,
  error,
  errorKey,
  approveLabel,
  contextLabel,
  approveAccessibleName,
  approveBlocked,
  back,
  afterActions,
  details,
  onApprove,
  onDecline,
}: OwnAgentApprovalViewProps) {
  const [declining, setDeclining] = useState(false);
  const decided = useRef(false);
  const pane = useRef<HTMLElement>(null);
  const declineButton = useRef<HTMLButtonElement>(null);
  const settled = ownAgentApprovalSettled(approval);
  const closed = settled || Boolean(resolution);

  useLayoutEffect(() => {
    if (!closed || !decided.current) return;
    const frame = requestAnimationFrame(() => {
      pane.current?.querySelector<HTMLElement>("[data-pane-heading]")?.focus();
    });
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [closed]);

  return (
    <RequestPane
      ref={pane}
      className={presentation === "step-up" ? css.stepUp : undefined}
      data-phone={phone || undefined}
      footer={
        <>
          {!settled && error && (
            <Notice key={errorKey} tone="danger" role="alert">
              {error}
            </Notice>
          )}
          {settled ? (
            <Receipt approval={approval} />
          ) : (
            (resolution ??
            ((onApprove || onDecline) && (
              <div className={css.actions} data-phone={phone || undefined}>
                {onApprove && (
                  <Button
                    size="page-action"
                    variant="primary"
                    disabled={disabled || deciding || !!approveBlocked}
                    focusableWhenDisabled={deciding}
                    aria-label={approveAccessibleName}
                    onClick={() => {
                      decided.current = true;
                      onApprove();
                    }}
                  >
                    {approveLabel ??
                      approval.verb.charAt(0).toUpperCase() +
                        approval.verb.slice(1)}
                  </Button>
                )}
                {onDecline && (
                  <Button
                    ref={declineButton}
                    size="page-action"
                    variant="ghost"
                    disabled={disabled || deciding}
                    focusableWhenDisabled={deciding}
                    onClick={() => {
                      setDeclining(true);
                    }}
                  >
                    Decline…
                  </Button>
                )}
              </div>
            )))
          )}
          <OverlayPresence
            selection={
              declining && !closed && onDecline
                ? { approval, onDecline }
                : undefined
            }
          >
            {(shown, lifecycle) => (
              <DeclineDialog
                lifecycle={lifecycle}
                approval={shown.approval}
                phone={phone}
                finalFocus={() =>
                  declineButton.current?.isConnected
                    ? declineButton.current
                    : (pane.current?.querySelector<HTMLElement>(
                        "[data-pane-heading]",
                      ) ?? null)
                }
                onClose={() => {
                  setDeclining(false);
                }}
                onDecline={(reason) => {
                  if (!lifecycle.open) return;
                  decided.current = true;
                  setDeclining(false);
                  shown.onDecline(reason);
                }}
              />
            )}
          </OverlayPresence>
          {afterActions}
        </>
      }
    >
      {back}
      {presentation === "inbox" && <RequestChip kind="Approval" />}
      <Block
        approval={approval}
        presentation={presentation}
        contextLabel={contextLabel}
        details={details}
      />
      {!closed && approveBlocked && (
        <Notice tone="danger" role="alert">
          {approveBlocked}
        </Notice>
      )}
    </RequestPane>
  );
}
