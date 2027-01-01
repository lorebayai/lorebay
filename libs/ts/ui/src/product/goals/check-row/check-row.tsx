"use client";

import { useTranslations } from "#translator";
import {
  Collapsible,
  CollapsiblePanel,
  CollapsibleTrigger,
} from "@ui-sdk/react/collapsible";
import { ChevronRight, Link as LinkIcon } from "lucide-react";
import { type ComponentProps, type ReactNode, useId } from "react";
import type { Translate } from "../../../../messages";
import { Icon } from "../../../icon";
import { Button } from "../../../primitives/button";
import { Link } from "../../../primitives/link";
import { cx } from "../../../styles/cx";
import { AgentQuote, type CompactQuoteProps } from "../../shared/agent-quote";
import { CheckPip, type CheckPipState } from "../check-pips";
import { TargetReadings, type TargetReadingsProps } from "../target-readings";
import styles from "./check-row.module.css";

export type CheckRowFinding =
  | {
      kind: "agent";
      agent: CompactQuoteProps["agent"];
      text: string;
      label: string;
    }
  | {
      kind: "note";
      text: string;
      evidence?: { label: string; href: string };
    };

/** A check's kind; a pass/fail check has none and no badge. */
export type CheckRowKind =
  | { type: "target"; readings: TargetReadingsProps }
  | {
      type: "judgment";
      /** The person who decides it now, such as "Priya". */
      decider: string;
      /** The named decider this person stands in for, and why, such as "Priya left Crew launch". */
      inPlaceOf?: { name: string; reason: string };
    };

function deciderWords(
  t: Translate,
  { decider, inPlaceOf }: Extract<CheckRowKind, { type: "judgment" }>,
) {
  const bdi = (chunks: ReactNode) => <bdi>{chunks}</bdi>;
  return inPlaceOf
    ? t.rich("ui.goalChecks.checkRow.deciderInPlace", {
        decider,
        name: inPlaceOf.name,
        reason: inPlaceOf.reason,
        v: bdi,
      })
    : t.rich("ui.goalChecks.checkRow.decider", { decider, v: bdi });
}

export type CheckRowProps = Omit<
  ComponentProps<typeof Collapsible>,
  "children" | "className"
> & {
  className?: string;
  checkKey: string;
  wording: string;
  state: CheckPipState;
  status: string;
  metadata: string;
  proof: string;
  /** The latest finding, dated and selected by the caller. */
  finding?: CheckRowFinding;
  kind?: CheckRowKind;
  /** Lines shown beside the state: a target check's newer readings, or a judgment check's evidence. */
  beside?: readonly string[];
  demoCopy?: boolean;
  viewerNote?: string;
  onCheck?: ComponentProps<typeof Button>["onClick"];
  /** Focus target when closing an inline form remounts the check action. */
  checkButtonRef?: ComponentProps<typeof Button>["ref"];
  checkLabel?: string;
  /** Caller-controlled form beside the disclosure, independent of its open state. */
  findingForm?: ReactNode;
};

export function CheckRow({
  className,
  checkKey,
  wording,
  state,
  status,
  metadata,
  proof,
  finding,
  kind,
  beside = [],
  demoCopy,
  viewerNote,
  onCheck,
  checkButtonRef,
  checkLabel,
  findingForm,
  ...props
}: CheckRowProps) {
  const t = useTranslations();
  const statusId = useId();
  const wordingId = useId();
  const formId = useId();
  const evidence = finding?.kind === "note" ? finding.evidence : undefined;

  return (
    <Collapsible className={cx(styles.root, className)} {...props}>
      <div className={styles.row} data-kind={kind?.type}>
        <CollapsibleTrigger
          className={styles.trigger}
          aria-describedby={statusId}
        >
          <span className={styles.summary}>
            <span className={styles.key}>{checkKey}</span>
            <span id={wordingId} className={styles.wording} dir="auto">
              {wording}
            </span>
            <Icon icon={ChevronRight} className={styles.chevron} />
          </span>
          <span className={styles.metadata}>
            {demoCopy && (
              <span className={styles.tag}>
                {t("ui.goalChecks.checkRow.demoCopy")}
              </span>
            )}
            {kind?.type === "target" && (
              <span className={styles.tag}>
                {t("ui.goalChecks.checkRow.target")}
              </span>
            )}
            {kind?.type === "judgment" && (
              <>
                <span className={styles.decider}>{deciderWords(t, kind)}</span>
                {metadata && " · "}
              </>
            )}
            {metadata}
            {evidence && (
              <>
                {" · "}
                <span className={styles.preview}>
                  <span>{evidence.label}</span>
                  <Icon icon={ChevronRight} className={styles.previewMark} />
                </span>
              </>
            )}
          </span>
        </CollapsibleTrigger>

        <div className={styles.side}>
          <span id={statusId} className={styles.status}>
            <CheckPip state={state} size="md" aria-hidden="true" />
            <span>{status}</span>
          </span>
          {beside.length > 0 && (
            <ul className={styles.beside}>
              {beside.map((line, index) => (
                <li key={`${String(index)}-${line}`}>{line}</li>
              ))}
            </ul>
          )}
          {viewerNote ? (
            <span className={styles.viewerNote}>{viewerNote}</span>
          ) : (
            onCheck && (
              <Button
                ref={checkButtonRef}
                size="sm"
                type="button"
                aria-describedby={wordingId}
                aria-controls={findingForm ? formId : undefined}
                onClick={onCheck}
              >
                {checkLabel ?? t("ui.goalChecks.checkRow.checkThis")}
              </Button>
            )
          )}
        </div>

        {kind?.type === "target" && (
          <TargetReadings {...kind.readings} className={styles.readings} />
        )}

        <CollapsiblePanel className={styles.panel} keepMounted>
          <div className={styles.details}>
            <p className={styles.proof}>
              {t.rich("ui.goalChecks.checkRow.proof", {
                proof,
                strong: (chunks) => <strong>{chunks}</strong>,
                v: (chunks) => <bdi>{chunks}</bdi>,
              })}
            </p>
            {finding?.kind === "agent" ? (
              <AgentQuote
                agent={finding.agent}
                text={finding.text}
                label={finding.label}
                variant="reason"
              />
            ) : (
              <div className={styles.well}>
                <p>{finding?.text ?? t("ui.goalChecks.checkRow.noFinding")}</p>
                {evidence && (
                  <Link className={styles.evidence} href={evidence.href}>
                    <Icon icon={LinkIcon} className={styles.evidenceMark} />
                    <span>{evidence.label}</span>
                  </Link>
                )}
              </div>
            )}
          </div>
        </CollapsiblePanel>
        {findingForm && (
          <div id={formId} className={styles.findingForm}>
            {findingForm}
          </div>
        )}
      </div>
    </Collapsible>
  );
}
