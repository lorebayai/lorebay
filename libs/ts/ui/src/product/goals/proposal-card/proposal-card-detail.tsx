"use client";

import { useTranslations } from "#translator";
import { Eye } from "lucide-react";
import { useId, useState } from "react";
import type { Translate } from "../../../../messages";
import { useFormats, type Formats } from "../../../format";
import { Button } from "../../../primitives/button";
import {
  Meter,
  MeterIndicator,
  MeterLabel,
  MeterTrack,
} from "../../../primitives/meter";
import { Tag } from "../../../primitives/tag";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { AgentQuote } from "../../shared/agent-quote";
import type { AgentMarkProps } from "../../shared/agent-mark";
import styles from "./proposal-card.module.css";

export interface ProposalChange {
  deadline: { before: string; after: string; impact: "easier" | "harder" };
  check: { key: string; text: string; impact: "easier" | "harder" };
}

export interface ProposalCheckCount {
  passed: number;
  total: number;
}

export type ProposalCardDetailProps = {
  change: ProposalChange;
  agent: Pick<AgentMarkProps, "name" | "letter" | "tone">;
  rationale: string;
};

export function ProposalCardDetail({
  change,
  agent: { name, letter, tone },
  rationale,
}: ProposalCardDetailProps) {
  const t = useTranslations();
  return (
    <>
      <dl className={styles.requestFacts}>
        <div>
          <dt>{t("ui.goalCards.proposalCard.deadline")}</dt>
          <dd>
            <del>
              <bdi>{change.deadline.before}</bdi>
            </del>{" "}
            <strong>
              <bdi>{change.deadline.after}</bdi>
            </strong>
          </dd>
        </div>
        <div>
          <dt>{t("ui.goalCards.proposalCard.detailChecks")}</dt>
          <dd>
            <Tag>{t("ui.goalCards.proposalCard.detailAdds")}</Tag>{" "}
            <span className={styles.mono}>
              <bdi>{change.check.key}</bdi>
            </span>{" "}
            <bdi>{change.check.text}</bdi>
          </dd>
        </div>
      </dl>
      <AgentQuote
        agent={{ name, letter, tone }}
        text={rationale}
        variant="reason"
        label={t("ui.goalCards.proposalCard.detailSaysWhy")}
      />
    </>
  );
}

function FieldImpact({ impact }: { impact: "easier" | "harder" }) {
  const t = useTranslations();
  return (
    <Tag className={styles.impact} data-impact={impact} role="cell">
      {t("ui.goalCards.proposalCard.impact", { impact })}
    </Tag>
  );
}

export function ProposalFieldTable({ change }: { change: ProposalChange }) {
  const t = useTranslations();
  return (
    <div
      role="table"
      aria-label={t("ui.goalCards.proposalCard.changedFieldsLabel")}
    >
      <div className={styles.row} role="row">
        <span className={styles.fieldName} role="rowheader">
          {t("ui.goalCards.proposalCard.deadline")}
        </span>
        <span className={styles.fieldValue} role="cell">
          {t.rich("ui.goalCards.proposalCard.deadlineChange", {
            before: change.deadline.before,
            after: change.deadline.after,
            del: (chunks) => <del>{chunks}</del>,
            ins: (chunks) => <ins>{chunks}</ins>,
            sr: (chunks) => <VisuallyHidden>{chunks}</VisuallyHidden>,
            v: (chunks) => <bdi>{chunks}</bdi>,
          })}
        </span>
        <FieldImpact impact={change.deadline.impact} />
      </div>
      <div className={styles.row} role="row">
        <span className={styles.fieldName} role="rowheader">
          {t("ui.goalCards.proposalCard.newCheck")}
        </span>
        <span className={styles.fieldValue} role="cell">
          <ins>
            <span className={styles.mono}>
              <bdi>{change.check.key}</bdi>
            </span>{" "}
            <bdi>{change.check.text}</bdi>
          </ins>
        </span>
        <FieldImpact impact={change.check.impact} />
      </div>
    </div>
  );
}

function tally(
  t: Translate,
  formats: Formats,
  { passed, total }: ProposalCheckCount,
) {
  return t("ui.goalCards.proposalCard.tally", {
    passed: formats.number(passed),
    total: formats.number(total),
  });
}

export function checkEffect(
  t: Translate,
  formats: Formats,
  key: string,
  current: ProposalCheckCount,
  sentence = false,
) {
  return t.rich(
    sentence
      ? "ui.goalCards.proposalCard.checkEffectSentence"
      : "ui.goalCards.proposalCard.checkEffect",
    {
      key,
      passed: formats.number(current.passed),
      total: formats.number(current.total),
      nextTotal: formats.number(current.total + 1),
      v: (chunks) => <bdi>{chunks}</bdi>,
    },
  );
}

function CheckLine({
  label,
  count,
  animate,
}: {
  label: string;
  count: ProposalCheckCount;
  animate?: boolean;
}) {
  const t = useTranslations();
  const formats = useFormats();
  const passed = formats.number(count.passed);
  const total = formats.number(count.total);
  return (
    <Meter
      className={styles.checkLine}
      value={count.passed}
      max={Math.max(1, count.total)}
      getValueLabel={() =>
        t("ui.goalCards.proposalCard.checksPassedLabel", {
          passed,
          total,
          totalNumber: count.total,
        })
      }
      data-enter={animate || undefined}
    >
      <MeterLabel className={styles.checkLabel}>{label}</MeterLabel>
      <MeterTrack className={styles.track}>
        <MeterIndicator className={styles.indicator} />
      </MeterTrack>
      <span className={styles.tally} aria-hidden="true">
        {tally(t, formats, count)}
      </span>
    </Meter>
  );
}

export function ProposalCheckPreview({
  checkKey,
  checks,
  defaultOpen = false,
}: {
  checkKey: string;
  checks: ProposalCheckCount;
  defaultOpen?: boolean;
}) {
  const t = useTranslations();
  const formats = useFormats();
  const [open, setOpen] = useState(defaultOpen);
  const previewId = useId();

  return (
    <div className={styles.effect}>
      <p>{checkEffect(t, formats, checkKey, checks)}</p>
      <div className={styles.checks}>
        <CheckLine label={t("ui.goalCards.proposalCard.now")} count={checks} />
        <div hidden={!open} id={previewId}>
          {open && (
            <CheckLine
              label={t("ui.goalCards.proposalCard.ifApproved")}
              count={{ ...checks, total: checks.total + 1 }}
              animate
            />
          )}
        </div>
      </div>
      <div>
        <Button
          className={styles.smallButton}
          data-proposal-focus="preview"
          size="sm"
          leadingIcon={Eye}
          aria-pressed={open}
          aria-controls={previewId}
          onClick={() => {
            setOpen(!open);
          }}
        >
          {open
            ? t("ui.goalCards.proposalCard.hidePreview")
            : t("ui.goalCards.proposalCard.previewAsApproved")}
        </Button>
      </div>
    </div>
  );
}
