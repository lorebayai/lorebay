"use client";

import { useTranslations } from "#translator";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { diffLines } from "@lorebay/ui/diff-view";
import { Notice } from "@lorebay/ui/notice";
import type { ReactNode } from "react";
import css from "./goal-change-review-dialog.module.css";

export interface GoalChangeRow {
  id: string;
  label: string;
  before: string;
  after: string;
  emphasis?: "large" | "words" | "added" | "removed";
}

export interface GoalChangeReviewDialogProps {
  goalTitle: string;
  rows: readonly GoalChangeRow[];
  pending?: boolean;
  error?: string;
  phone: boolean;
  onBack: () => void;
  onConfirm: () => void;
}

const minSharedRatio = 0.2;

function countNonSpace(text: string): number {
  let count = 0;
  for (const ch of text) {
    if (!/\s/u.test(ch)) count++;
  }
  return count;
}

function splitOuterSpace(text: string): [string, string, string] {
  const lead = /^\s*/u.exec(text)?.[0] ?? "";
  const trail = /\s*$/u.exec(text)?.[0] ?? "";
  const start = lead.length;
  const end = text.length - trail.length;
  if (start >= end) return [text, "", ""];
  return [lead, text.slice(start, end), trail];
}

function renderWordDiff(before: string, after: string): ReactNode {
  const lines = diffLines(before, after);
  let sameChars = 0;
  let beforeChars = 0;
  let afterChars = 0;
  for (const line of lines) {
    if (line.kind === "changed") {
      for (const span of line.spans) {
        if ("same" in span) {
          const n = countNonSpace(span.same);
          sameChars += n;
          beforeChars += n;
          afterChars += n;
        } else {
          beforeChars += countNonSpace(span.removed);
          afterChars += countNonSpace(span.added);
        }
      }
    } else if (line.kind === "unchanged") {
      const n = countNonSpace(line.text);
      sameChars += n;
      beforeChars += n;
      afterChars += n;
    } else if (line.kind === "removed") {
      beforeChars += countNonSpace(line.text);
    } else {
      afterChars += countNonSpace(line.text);
    }
  }
  const sharedRatio = sameChars / Math.max(beforeChars, afterChars, 1);
  if (sharedRatio < minSharedRatio) {
    return (
      <dd className={css.diff}>
        <span className={css.diffOld}>{before}</span>
        <span className={css.diffNew}>{after}</span>
      </dd>
    );
  }
  const oldParts: ReactNode[] = [];
  const newParts: ReactNode[] = [];
  lines.forEach((line, lineIndex) => {
    const onOld = line.kind !== "added";
    const onNew = line.kind !== "removed";
    if (onOld && oldParts.length > 0) oldParts.push("\n");
    if (onNew && newParts.length > 0) newParts.push("\n");
    if (line.kind === "changed") {
      line.spans.forEach((span, spanIndex) => {
        const key = `${String(lineIndex)}-${String(spanIndex)}`;
        if ("same" in span) {
          oldParts.push(span.same);
          newParts.push(span.same);
        } else {
          if (span.removed) {
            const [lead, core, trail] = splitOuterSpace(span.removed);
            oldParts.push(
              lead,
              core ? (
                <del key={`r-${key}`} className={css.removedWord}>
                  {core}
                </del>
              ) : null,
              trail,
            );
          }
          if (span.added) {
            const [lead, core, trail] = splitOuterSpace(span.added);
            newParts.push(
              lead,
              core ? (
                <ins key={`a-${key}`} className={css.addedWord}>
                  {core}
                </ins>
              ) : null,
              trail,
            );
          }
        }
      });
    } else if (line.kind === "unchanged") {
      oldParts.push(line.text);
      newParts.push(line.text);
    } else if (line.kind === "removed") {
      const [lead, core, trail] = splitOuterSpace(line.text);
      oldParts.push(
        lead,
        core ? (
          <del key={`r-${String(lineIndex)}`} className={css.removedWord}>
            {core}
          </del>
        ) : null,
        trail,
      );
    } else {
      const [lead, core, trail] = splitOuterSpace(line.text);
      newParts.push(
        lead,
        core ? (
          <ins key={`a-${String(lineIndex)}`} className={css.addedWord}>
            {core}
          </ins>
        ) : null,
        trail,
      );
    }
  });
  return (
    <dd className={css.diff}>
      <span className={css.diffOld}>{oldParts}</span>
      <span className={css.diffNew}>{newParts}</span>
    </dd>
  );
}

export function GoalChangeReviewDialog({
  goalTitle,
  rows,
  pending = false,
  error,
  phone,
  onBack,
  onConfirm,
}: GoalChangeReviewDialogProps) {
  const t = useTranslations();
  const consequences = (
    <dl className={css.list}>
      {rows.map((row) => (
        <div key={row.id} className={css.row}>
          <dt className={css.label}>{row.label}</dt>
          {row.emphasis === "words" ? (
            renderWordDiff(row.before, row.after)
          ) : row.emphasis === "added" ? (
            <dd className={css.valueWords}>{row.after}</dd>
          ) : row.emphasis === "removed" ? (
            <dd className={css.valueRemoved}>
              <del className={css.removedWord}>{row.before}</del>
            </dd>
          ) : row.emphasis === "large" ? (
            <dd className={css.valueLarge}>
              {t.rich("web.goalPages.page.fieldArrow", {
                before: row.before,
                after: row.after,
                old: (chunks) => (
                  <span className={css.largeBefore}>{chunks}</span>
                ),
                arrow: (chunks) => (
                  <span className={css.largeArrow}>{chunks}</span>
                ),
                next: (chunks) => (
                  <span className={css.largeAfter}>{chunks}</span>
                ),
              })}
            </dd>
          ) : (
            <dd className={css.value}>
              {t.rich("web.goalPages.page.fieldArrow", {
                before: row.before,
                after: row.after,
                old: (chunks) => (
                  <span className={css.valueBefore}>{chunks}</span>
                ),
                arrow: (chunks) => (
                  <span className={css.valueArrow}>{chunks}</span>
                ),
                next: (chunks) => <span>{chunks}</span>,
              })}
            </dd>
          )}
        </div>
      ))}
    </dl>
  );
  return (
    <ConfirmDialog
      open
      presentation={phone ? "sheet" : "dialog"}
      variant="with-consequences"
      layout="impact"
      width="reading"
      title={t("web.goalPages.page.changeReviewTitle", {
        goal: `\u2068${goalTitle}\u2069`,
      })}
      consequences={consequences}
      notice={error ? <Notice role="alert">{error}</Notice> : undefined}
      cancelLabel={t("web.goalPages.page.backToEdit")}
      confirmLabel={t("web.goalPages.page.saveChanges")}
      confirmLoading={pending}
      confirmDisabled={pending || rows.length === 0}
      keepOnOutsidePress
      onOpenChange={(open, details) => {
        if (open) return;
        if (pending) {
          details.cancel();
          return;
        }
        if (details.returnValue !== "confirm") {
          onBack();
          return;
        }
        details.cancel();
        onConfirm();
      }}
    />
  );
}
