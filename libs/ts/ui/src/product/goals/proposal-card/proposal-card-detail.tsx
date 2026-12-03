"use client";

import { Eye } from "lucide-react";
import { useId, useState } from "react";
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
  return (
    <>
      <dl className={styles.requestFacts}>
        <div>
          <dt>Deadline</dt>
          <dd>
            <del>{change.deadline.before}</del>{" "}
            <strong>{change.deadline.after}</strong>
          </dd>
        </div>
        <div>
          <dt>Checks</dt>
          <dd>
            <Tag>Adds</Tag>{" "}
            <span className={styles.mono}>{change.check.key}</span>{" "}
            {change.check.text}
          </dd>
        </div>
      </dl>
      <AgentQuote
        agent={{ name, letter, tone }}
        text={rationale}
        variant="reason"
        label="says why"
      />
    </>
  );
}

function FieldImpact({ impact }: { impact: "easier" | "harder" }) {
  return (
    <Tag
      className={styles.impact}
      data-impact={impact}
      role="cell"
    >{`makes it ${impact}`}</Tag>
  );
}

export function ProposalFieldTable({ change }: { change: ProposalChange }) {
  return (
    <div role="table" aria-label="Changed fields">
      <div className={styles.row} role="row">
        <span className={styles.fieldName} role="rowheader">
          Deadline
        </span>
        <span className={styles.fieldValue} role="cell">
          <del>
            <VisuallyHidden>From </VisuallyHidden>
            {change.deadline.before}
          </del>{" "}
          <ins>
            <VisuallyHidden>to </VisuallyHidden>
            {change.deadline.after}
          </ins>
        </span>
        <FieldImpact impact={change.deadline.impact} />
      </div>
      <div className={styles.row} role="row">
        <span className={styles.fieldName} role="rowheader">
          New check
        </span>
        <span className={styles.fieldValue} role="cell">
          <ins>
            <span className={styles.mono}>{change.check.key}</span>{" "}
            {change.check.text}
          </ins>
        </span>
        <FieldImpact impact={change.check.impact} />
      </div>
    </div>
  );
}

function tally({ passed, total }: ProposalCheckCount) {
  return `${String(passed)} of ${String(total)}`;
}

export function checkEffect(key: string, current: ProposalCheckCount) {
  const next = { ...current, total: current.total + 1 };
  return `Adds ${key}, so checks go from ${tally(current)} to ${tally(next)}`;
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
  return (
    <Meter
      className={styles.checkLine}
      value={count.passed}
      max={Math.max(1, count.total)}
      getValueLabel={() => `${tally(count)} checks passed`}
      data-enter={animate || undefined}
    >
      <MeterLabel className={styles.checkLabel}>{label}</MeterLabel>
      <MeterTrack className={styles.track}>
        <MeterIndicator className={styles.indicator} />
      </MeterTrack>
      <span className={styles.tally} aria-hidden="true">
        {tally(count)}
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
  const [open, setOpen] = useState(defaultOpen);
  const previewId = useId();

  return (
    <div className={styles.effect}>
      <p>{checkEffect(checkKey, checks)}</p>
      <div className={styles.checks}>
        <CheckLine label="Now" count={checks} />
        <div hidden={!open} id={previewId}>
          {open && (
            <CheckLine
              label="If approved"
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
          {open ? "Hide preview" : "Preview as approved"}
        </Button>
      </div>
    </div>
  );
}
