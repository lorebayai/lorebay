"use client";

import { useTranslations } from "#translator";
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
import { usePressHold } from "../use-press-hold";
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
  contextLabel,
  details,
}: Pick<
  OwnAgentApprovalViewProps,
  "approval" | "presentation" | "contextLabel" | "details"
>) {
  const t = useTranslations();
  const { asker } = approval;
  return (
    <div className={css.block}>
      {contextLabel && <p className={css.context}>{contextLabel}</p>}
      <Heading approval={approval} presentation={presentation} />
      <p className={css.byline}>
        <AgentMark
          name={asker.name}
          harness={asker.harness}
          tone={asker.tone}
        />
        <span dir="auto">
          {t.rich("web.requests.ownAgent.forSponsor", {
            sponsor: asker.sponsor,
            bdi: (chunks) => <bdi>{chunks}</bdi>,
          })}
        </span>
        <span>
          {t.rich("web.requests.ownAgent.meta", {
            age: () => <bdi>{approval.age}</bdi>,
            key: () => <LtrValue>{approval.requestKey}</LtrValue>,
          })}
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
  const t = useTranslations();
  const { receipt, asker } = approval;
  if (approval.state === "withdrawn")
    return (
      <p className={css.receipt} role="status">
        {t.rich("web.requests.ownAgent.withdrawnReceipt", {
          words: receipt?.words ?? t("web.requests.ownAgent.noLongerOpen"),
          agent: asker.name,
          bdi: (chunks) => <bdi>{chunks}</bdi>,
        })}
      </p>
    );
  if (!receipt)
    return (
      <p className={css.receipt} role="status">
        {approval.state === "declined"
          ? t("web.requests.ownAgent.declined")
          : t("web.requests.ownAgent.alreadyDecided")}
      </p>
    );
  const { words, actor } = receipt;
  return (
    <p className={css.receipt} role="status">
      <Icon icon={Check} />
      <span>
        {approval.state === "declined"
          ? t.rich("web.requests.ownAgent.declinedReceipt", {
              actor,
              words,
              agent: asker.name,
              bdi: (chunks) => <bdi>{chunks}</bdi>,
            })
          : t.rich("web.requests.ownAgent.approvedReceipt", {
              hasWords: words ? "yes" : "no",
              words,
              actor,
              hasChannel: receipt.channel ? "yes" : "no",
              channel: receipt.channel,
              hasTime: receipt.time ? "yes" : "no",
              time: receipt.time,
              bdi: (chunks) => <bdi>{chunks}</bdi>,
            })}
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
  const t = useTranslations();
  const [reason, setReason] = useState("");
  const keepLabel = t("web.requests.ownAgent.keepRequestOpen");
  const keep = (
    <Button size="page-action" variant="ghost" onClick={onClose}>
      {keepLabel}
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
      {t("web.requests.ownAgent.declineRequest")}
    </Button>
  );
  return (
    <ActionDialog
      {...lifecycle}
      backLabel={keepLabel}
      title={t("web.requests.ownAgent.whyDecline")}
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
          {t.rich("web.requests.ownAgent.reasonOptional", {
            muted: (chunks) => <span className={css.muted}>{chunks}</span>,
          })}
        </FieldLabel>
        <Textarea rows={3} value={reason} onValueChange={setReason} />
        <FieldDescription>
          {t.rich("web.requests.ownAgent.getsYourWords", {
            agent: approval.asker.name,
            bdi: (chunks) => <bdi>{chunks}</bdi>,
          })}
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
  const t = useTranslations();
  const [declining, setDeclining] = useState(false);
  const decided = useRef(false);
  const tooSoon = usePressHold(approval.id);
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
                    onClick={(event) => {
                      if (tooSoon(event.detail > 0)) return;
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
                    {t("web.requests.ownAgent.declineEllipsis")}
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
