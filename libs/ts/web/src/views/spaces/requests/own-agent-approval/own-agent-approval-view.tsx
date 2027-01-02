"use client";

import { useTranslations } from "#translator";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { Button } from "@lorebay/ui/button";
import { isTextRead, ReadFirstButton, TextEnd } from "@lorebay/ui/read-first";
import { FactList } from "@lorebay/ui/fact-list";
import { Field, FieldDescription, FieldLabel } from "@lorebay/ui/field";
import { Icon } from "@lorebay/ui/icon";
import { DotValues, isolateValues, LtrValue } from "@lorebay/ui/ltr-value";
import { Notice } from "@lorebay/ui/notice";
import {
  PhoneSheet,
  PhoneSheetAction,
  PhoneSheetContent,
} from "@lorebay/ui/phone-sheet";
import { RequestChip } from "@lorebay/ui/request-chip";
import { RequestPane } from "@lorebay/ui/request-pane";
import { Textarea } from "@lorebay/ui/textarea";
import { Check, ChevronDown } from "lucide-react";
import {
  useCallback,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import { ActionDialog } from "../../../../shell/dialog-parts";
import {
  OverlayPresence,
  type OverlayLifecycle,
} from "../../../../shell/overlay-presence";
import { ownAgentReadKey } from "../read-first-keys";
import { SheetActions } from "../step-up/step-up-shell";
import { usePressHold } from "../use-press-hold";
import { ActionRow } from "../waiting-on-you/action-row";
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
  /** The step-up sheet's own heading, where focus lands once it's decided. */
  headingRef?: RefObject<HTMLElement | null>;
  onApprove?: () => void;
  onDecline?: (reason?: string) => void;
};

export function OwnAgentByline({
  approval,
  showMeta = true,
}: {
  approval: OwnAgentApproval;
  showMeta?: boolean;
}) {
  const t = useTranslations();
  const { asker } = approval;
  return (
    <p className={css.byline}>
      <AgentMark
        name={asker.name}
        harness={asker.harness}
        tone={asker.tone}
        badge="corner"
      />
      <span dir="auto">
        {t.rich("web.requests.ownAgent.forSponsor", {
          sponsor: asker.sponsor,
          bdi: (chunks) => <bdi>{chunks}</bdi>,
        })}
      </span>
      {showMeta && (
        <span>
          {t.rich("web.requests.ownAgent.meta", {
            age: () => <bdi>{approval.age}</bdi>,
            key: () => <LtrValue>{approval.requestKey}</LtrValue>,
          })}
        </span>
      )}
    </p>
  );
}

function Facts({ approval }: { approval: OwnAgentApproval }) {
  if (!approval.facts.length) return null;
  return (
    <FactList
      variant="sheet"
      facts={approval.facts.map(({ label, value }) => ({
        id: label,
        label,
        value: <span dir="auto">{isolateValues(value)}</span>,
      }))}
    />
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
  headingRef,
  onApprove,
  onDecline,
}: OwnAgentApprovalViewProps) {
  const t = useTranslations();
  const [declining, setDeclining] = useState(false);
  const [detailsOpen, setDetailsOpen] = useState(false);
  const decided = useRef(false);
  const tooSoon = usePressHold(approval.id);
  const pane = useRef<HTMLElement>(null);
  const declineButton = useRef<HTMLButtonElement>(null);
  const detailsTriggerRef = useRef<HTMLButtonElement>(null);
  const settled = ownAgentApprovalSettled(approval);
  const closed = settled || Boolean(resolution);
  const stepUp = presentation === "step-up";
  const foldPhoneMeta = presentation === "inbox" && phone && !closed;
  const heading = useCallback(
    () =>
      headingRef?.current ??
      pane.current?.querySelector<HTMLElement>("[data-pane-heading]") ??
      null,
    [headingRef],
  );

  useLayoutEffect(() => {
    if (!closed || !decided.current) return;
    const frame = requestAnimationFrame(() => {
      heading()?.focus();
    });
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [closed, heading]);

  const Actions = stepUp ? SheetActions : ActionRow;
  const readKey = ownAgentReadKey(approval);
  const actions = (onApprove || onDecline) && (
    <Actions>
      {onApprove && (
        <ReadFirstButton
          textKey={readKey}
          size="page-action"
          variant="primary"
          disabled={disabled || deciding || !!approveBlocked}
          focusableWhenDisabled={deciding}
          aria-label={approveAccessibleName}
          onClick={(event) => {
            if (!isTextRead(readKey) || tooSoon(event.detail > 0)) return;
            decided.current = true;
            onApprove();
          }}
        >
          {approveLabel ??
            approval.verb.charAt(0).toUpperCase() + approval.verb.slice(1)}
        </ReadFirstButton>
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
    </Actions>
  );
  const footer = (
    <>
      {!settled && error && (
        <Notice key={errorKey} tone="danger" role="alert">
          {error}
        </Notice>
      )}
      {settled ? <Receipt approval={approval} /> : (resolution ?? actions)}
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
                : heading()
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
    </>
  );
  const blocked = !closed && approveBlocked && (
    <Notice tone="danger" role="alert">
      {approveBlocked}
    </Notice>
  );

  if (stepUp)
    return (
      <>
        <Facts approval={approval} />
        {details}
        <TextEnd textKey={readKey} />
        {blocked}
        <div className={css.foot} data-phone={phone || undefined}>
          {footer}
        </div>
        {afterActions}
      </>
    );

  return (
    <RequestPane
      ref={pane}
      data-phone={phone || undefined}
      data-request-resolved={settled || undefined}
      unified={!phone && settled}
      flow={phone && settled}
      footer={
        <>
          {footer}
          {afterActions}
        </>
      }
    >
      {back}
      {!foldPhoneMeta && <RequestChip kind="Approval" />}
      <div className={css.block}>
        {!foldPhoneMeta && contextLabel && (
          <p className={css.context}>{contextLabel}</p>
        )}
        <h2 className={css.title} tabIndex={-1} data-pane-heading dir="auto">
          {isolateValues(approval.title)}
        </h2>
        <OwnAgentByline approval={approval} showMeta={!foldPhoneMeta} />
        <Facts approval={approval} />
        {details}
        {foldPhoneMeta && (
          <>
            <div className={css.phoneDetailsRow}>
              <Button
                ref={detailsTriggerRef}
                type="button"
                variant="ghost"
                size="sm"
                className={css.detailsPhoneButton}
                trailingIcon={ChevronDown}
                onClick={() => {
                  setDetailsOpen(true);
                }}
              >
                {t("web.requests.requestDetail.seeDetails")}
              </Button>
            </div>
            <PhoneSheet open={detailsOpen} onOpenChange={setDetailsOpen}>
              <PhoneSheetContent
                variant="question"
                title={t("web.requests.requestDetail.seeDetails")}
                finalFocus={() => detailsTriggerRef.current}
                detail={
                  <div className={css.detailsSheet} data-drawer-no-drag="">
                    <RequestChip kind="Approval" />
                    {contextLabel && (
                      <p className={css.context}>{contextLabel}</p>
                    )}
                    <p className={css.muted}>
                      <DotValues
                        values={[
                          approval.age,
                          <LtrValue key="key">{approval.requestKey}</LtrValue>,
                        ]}
                      />
                    </p>
                  </div>
                }
              >
                <PhoneSheetAction variant="secondary">
                  {t("web.requests.reasonForm.back")}
                </PhoneSheetAction>
              </PhoneSheetContent>
            </PhoneSheet>
          </>
        )}
        <TextEnd textKey={readKey} />
      </div>
      {blocked}
    </RequestPane>
  );
}
