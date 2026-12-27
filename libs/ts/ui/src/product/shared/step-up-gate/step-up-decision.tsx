"use client";

import { useTranslations } from "#translator";
import { X } from "lucide-react";
import { useEffect, useRef, type ReactNode } from "react";
import { Seal } from "../../../brand/seal";
import { FocusedPage } from "../../../patterns/focused-page";
import { FullScreenView } from "../../../patterns/full-screen-view";
import { Button } from "../../../primitives/button";
import { DialogFooter } from "../../../primitives/dialog";
import { IconButton } from "../../../primitives/icon-button";
import {
  isTextRead,
  ReadFirstButton,
  readFirstKey,
  TextEnd,
} from "../read-first";
import { useStepUpPhone } from "./use-step-up-phone";
import styles from "./step-up-gate.module.css";

export interface StepUpDecisionLabels {
  close: string;
  decline: string;
  /** Shown once the decision is made. */
  closeTab: string;
}

export type StepUpDecisionProps = {
  brand: ReactNode;
  title: string;
  phoneTitle: string;
  source: string;
  facts: readonly { label: string; value: ReactNode }[];
  approval: { label: string; phoneLabel: string; outcome: string };
  approved: boolean;
  onApprove: () => void;
  onDecline: () => void;
  onClose: () => void;
  labels?: Partial<StepUpDecisionLabels>;
};

export function StepUpDecision({
  brand,
  title,
  phoneTitle,
  source,
  facts,
  approval,
  approved,
  onApprove,
  onDecline,
  onClose,
  labels: customLabels,
}: StepUpDecisionProps) {
  const t = useTranslations();
  const labels: StepUpDecisionLabels = {
    close: t("ui.shared.stepUpDecision.close"),
    decline: t("ui.shared.stepUpDecision.decline"),
    closeTab: t("ui.shared.stepUpDecision.closeTab"),
    ...customLabels,
  };
  const phone = useStepUpPhone();
  const outcomeTitle = useRef<HTMLHeadingElement>(null);
  const wasApproved = useRef(approved);

  useEffect(() => {
    if (approved && !wasApproved.current) outcomeTitle.current?.focus();
    wasApproved.current = approved;
  }, [approved]);

  const close = <IconButton icon={X} label={labels.close} onClick={onClose} />;
  const readKey = readFirstKey(
    "step-up-decision",
    title,
    source,
    approval.label,
    facts.map((fact) => fact.label).join("\0"),
  );
  const actions = !approved && (
    <>
      <ReadFirstButton
        textKey={readKey}
        variant="primary"
        onClick={() => {
          if (isTextRead(readKey)) onApprove();
        }}
      >
        {phone ? approval.phoneLabel : approval.label}
      </ReadFirstButton>
      <Button onClick={onDecline}>{labels.decline}</Button>
    </>
  );
  const body = approved ? (
    <div className={styles.outcome}>
      <Seal pose="approved" size="moment" />
      {phone ? (
        <h2 ref={outcomeTitle} tabIndex={-1}>
          {approval.outcome}
        </h2>
      ) : null}
      <p>{labels.closeTab}</p>
    </div>
  ) : (
    <>
      <dl className={styles.facts}>
        {facts.map(({ label, value }) => (
          <div key={label} className={styles.fact}>
            <dt>{label}</dt>
            <dd>{value}</dd>
          </div>
        ))}
      </dl>
      <TextEnd textKey={readKey} />
    </>
  );

  if (phone) {
    return (
      <FullScreenView
        className={styles.phonePage}
        title={phoneTitle}
        closeAction={close}
        actions={actions}
        actionLayout="stack"
      >
        {body}
      </FullScreenView>
    );
  }

  return (
    <FocusedPage
      className={styles.widePage}
      brand={brand}
      variant={approved ? "centered" : "leading"}
      trust={approved ? <Seal pose="approved" size="moment" /> : undefined}
      title={
        approved ? (
          <h1 ref={outcomeTitle} tabIndex={-1}>
            {approval.outcome}
          </h1>
        ) : (
          <div className={styles.decisionHeader}>
            <h1>{title}</h1>
            {close}
          </div>
        )
      }
    >
      {approved ? (
        <p className={styles.outcomeNote}>{labels.closeTab}</p>
      ) : (
        <div className={styles.decisionBody}>
          <p className={styles.source}>{source}</p>
          {body}
          <DialogFooter
            className={styles.decisionActions}
            data-ends-as-dialog=""
          >
            {actions}
          </DialogFooter>
        </div>
      )}
    </FocusedPage>
  );
}
