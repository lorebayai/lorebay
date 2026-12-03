"use client";

import { Icon } from "../../../icon";
import { CheckPip } from "../../../product/goals/check-pips";
import { Check, ChevronRight, Circle, Layers3 } from "lucide-react";
import { useLayoutEffect, useRef, useState, type CSSProperties } from "react";
import { RecordMark, type RoadActor } from "./record-mark";
import { chapterSymbol, Pier, StationGlyph } from "./station-art";
import {
  count,
  type Chapter,
  type CheckState,
  type GoalRoad,
  type Step,
  type Thing,
} from "./records";
import type { NowCanvasLayout } from "./now-chapter-card";
import css from "./road.module.css";

export function ChapterStation({
  chapter,
  open,
  newest,
  small,
  dim,
  offset = 0,
  active,
  arrival,
  portrait,
  enlarged,
  narrow,
  compactCaption,
  hideCaption,
  chapters,
  period,
  task,
}: {
  chapter: Chapter;
  open: () => void;
  newest?: boolean;
  small?: boolean;
  dim?: boolean;
  offset?: number;
  active?: boolean;
  arrival?: number;
  portrait?: boolean;
  enlarged?: boolean;
  narrow?: boolean;
  compactCaption?: boolean;
  hideCaption?: boolean;
  chapters?: boolean;
  period?: boolean;
  task?: {
    kind: "checkpoint" | "dense-checkpoint" | "current" | "closed" | "earlier";
    incoming?: boolean;
    count?: string;
  };
}) {
  const label =
    task && chapter.name.length > 70
      ? chapter.name.slice(0, compactCaption ? 22 : 52).replace(/\s+\S*$/, "") +
        "…"
      : chapter.name;
  return (
    <button
      type="button"
      className={css.station}
      data-story-chapter={chapter.id}
      data-task-station={task?.kind}
      data-new-checkpoint={task?.incoming || undefined}
      data-newest={newest || undefined}
      data-small={small || undefined}
      data-phone={portrait || undefined}
      data-enlarged={enlarged || undefined}
      data-narrow={narrow || undefined}
      data-compact-caption={compactCaption || undefined}
      data-caption-hidden={hideCaption || undefined}
      data-chapters={chapters || undefined}
      data-unlinked={dim || undefined}
      data-label-above={offset < -12 || undefined}
      data-detail-active={active || undefined}
      data-station-arrival={arrival}
      style={{ "--station-y": String(offset) + "px" } as CSSProperties}
      title={chapter.name}
      aria-label={
        task?.kind === "earlier"
          ? chapter.name + ". Open Outline."
          : task
            ? [task.incoming && "New", label, chapter.dates]
                .filter(Boolean)
                .join(" ")
            : active || hideCaption
              ? chapter.name
              : undefined
      }
      aria-description={
        task
          ? label === chapter.name
            ? task.count
            : [chapter.name, task.count].filter(Boolean).join(". ")
          : period
            ? active || hideCaption
              ? `${count(chapter.tasksDone, "task")} ended. ${chapter.spend ?? "Spend not reported"}`
              : undefined
            : count(chapter.tasksDone, "task") + " done"
      }
      onClick={open}
    >
      <span className={css.disc} data-station-picture="">
        {task?.kind === "earlier" ? (
          <Icon icon={Layers3} />
        ) : task?.kind === "current" ? (
          <Icon icon={Circle} />
        ) : task?.kind === "closed" ? (
          <Icon icon={Check} />
        ) : task?.kind === "dense-checkpoint" ? null : task ? (
          <StationGlyph kind="document" />
        ) : (
          <ChapterMark chapter={chapter} />
        )}
      </span>
      {task?.incoming && <span className={css.taskNew}>New</span>}
      {!active && (
        <>
          {task && " "}
          <span className={css.stationCaption} data-station-caption="">
            <strong className={css.stationName} data-station-name="">
              {label}
            </strong>
            {task && " "}
            <span className={css.date}>{chapter.dates}</span>
            {period && (
              <span className={css.periodTally}>
                {count(chapter.tasksDone, "task")} ended
                <br />
                {chapter.spend ?? "Spend not reported"}
              </span>
            )}
          </span>
        </>
      )}
    </button>
  );
}

export function ChapterMark({ chapter }: { chapter: Chapter }) {
  const kind = chapterSymbol(chapter);
  if (kind === "failed") return <Pip state="failed" size={16} />;
  return <StationGlyph kind={kind} />;
}

function TaskFigure({ thing }: { thing: Thing }) {
  if (thing.amount)
    return <strong className={css.amount}>{thing.amount}</strong>;
  if (thing.days)
    return (
      <span className={css.days}>
        {thing.days.map((day) => (
          <span key={day}>{day}</span>
        ))}
      </span>
    );
  if (!thing.steps) return null;
  const [done, total] = thing.steps;
  return (
    <span
      className={css.steps}
      aria-label={String(done) + " of " + String(total) + " steps done"}
    >
      <span aria-hidden="true" className={css.bars}>
        {Array.from({ length: total }, (_, at) => (
          <i key={at} data-filled={at < done || undefined} />
        ))}
      </span>
      <span>
        {done} of {total}
      </span>
    </span>
  );
}

export function TaskRow({
  thing,
  onClick,
  receipt,
  outcome,
  answeredDate,
  detail,
  outline,
  canvas,
  approver,
}: {
  thing: Thing;
  onClick: () => void;
  receipt?: string;
  outcome?: string;
  answeredDate?: string;
  detail?: boolean;
  outline?: boolean;
  canvas?: NowCanvasLayout;
  approver?: RoadActor;
}) {
  return (
    <button
      type="button"
      className={css.taskRow}
      data-detail-task={detail || undefined}
      data-outline={outline || undefined}
      data-short={canvas?.short || undefined}
      data-compact={canvas?.compact || undefined}
      data-enlarged={canvas?.enlarged || undefined}
      onClick={onClick}
      data-story-task={thing.id}
      data-other-owner={approver ? "" : undefined}
      title={approver ? approver.name + " decides" : undefined}
      aria-description={approver ? approver.name + " decides" : undefined}
    >
      {outcome ? (
        <span className={css.taskWords}>
          <strong>{thing.title}</strong>
          <span className={css.taskOutcome} data-task-outcome="">
            {outcome}
          </span>
        </span>
      ) : (
        <strong>{thing.title}</strong>
      )}
      <span data-row-figure="" className={css.rowFigure}>
        {approver ? (
          <>
            <TaskFigure thing={thing} />
            <RecordMark actor={approver} size="sm" />
          </>
        ) : answeredDate ? (
          <span aria-label={"Answered · " + answeredDate}>{answeredDate}</span>
        ) : receipt ? (
          <span className={css.rowReceipt}>{receipt}</span>
        ) : detail && !thing.amount && !thing.days?.length && !thing.steps ? (
          <Icon icon={ChevronRight} />
        ) : (
          <TaskFigure thing={thing} />
        )}
      </span>
    </button>
  );
}

export function NextStation({
  actor,
  column,
  step,
  open,
  offset,
  first,
  compactMark,
  enlarged,
  chapters,
}: {
  step: Step;
  actor?: RoadActor;
  column?: number;
  open: () => void;
  offset: number;
  first?: boolean;
  compactMark?: boolean;
  enlarged?: boolean;
  chapters?: boolean;
}) {
  const kind = stepSymbol(step);
  return (
    <button
      type="button"
      className={css.next}
      title={step.title}
      onClick={open}
      data-story-next={step.id}
      data-next-piece=""
      data-attention={step.needs || undefined}
      data-canvas={chapters !== undefined ? "" : undefined}
      data-compact-mark={compactMark || undefined}
      data-enlarged={enlarged || undefined}
      data-chapters={chapters || undefined}
      style={
        {
          gridColumn: column,
          "--station-y": String(offset) + "px",
        } as CSSProperties
      }
    >
      {first && (
        <strong aria-hidden="true" className={css.nextLabel}>
          Next
        </strong>
      )}
      <span className={css.nextDisc} data-proposed={step.proposed || undefined}>
        {actor ? (
          <RecordMark actor={actor} size="sm" />
        ) : (
          <StationGlyph kind={kind} />
        )}
      </span>
      <strong className={css.stationName}>{step.title}</strong>
    </button>
  );
}

export function Finish({
  scene,
  compact,
  open,
  preview,
  smallPier,
  outlinePierWidth,
  canvas,
}: {
  scene: Pick<GoalRoad, "checks" | "endState"> & {
    periodEnd?: string;
    ended?: string;
    due: string;
    finishException?: string;
    finishDecision?: string;
  };
  compact: boolean;
  open: () => void;
  preview?: "catch-up" | "achieved";
  smallPier?: boolean;
  outlinePierWidth?: number;
  canvas?: {
    inset: number;
    content: number;
    pier: "compact" | "standard" | "wide";
    enlarged: boolean;
    enlargedText: boolean;
  };
}) {
  const failed = scene.checks.find((check) => check.state === "failed");
  const yours = scene.checks.find(
    (check) =>
      check.state === "unchecked" && check.words.includes("You decide"),
  );
  const measureTerminal = Boolean(
    compact && !smallPier && canvas && !canvas.enlargedText && scene.ended,
  );
  const pin = useRef<HTMLButtonElement>(null);
  const terminalMeasure = useRef<HTMLElement>(null);
  const [terminalShift, setTerminalShift] = useState<number | undefined>(0);
  useLayoutEffect(() => {
    const button = pin.current;
    const measure = terminalMeasure.current;
    if (!measureTerminal || !button || !measure) return;
    const viewport = document.documentElement;
    const ancestors: HTMLElement[] = [];
    for (
      let parent = button.parentElement;
      parent && parent !== viewport;
      parent = parent.parentElement
    )
      ancestors.push(parent);

    const read = () => {
      const { left, right } = button.getBoundingClientRect();
      const rtl = getComputedStyle(button).direction === "rtl";
      const width = measure.getBoundingClientRect().width;
      let inlineStart = 0;
      let inlineEnd = viewport.clientWidth;
      if (width > (rtl ? right : inlineEnd - left)) {
        setTerminalShift(undefined);
        return;
      }
      for (const parent of ancestors) {
        if (getComputedStyle(parent).overflowX === "visible") continue;
        const edge = parent.getBoundingClientRect().left + parent.clientLeft;
        inlineStart = Math.max(inlineStart, edge);
        inlineEnd = Math.min(inlineEnd, edge + parent.clientWidth);
      }
      const room = rtl ? right - inlineStart : inlineEnd - left;
      setTerminalShift(Math.max(0, Math.ceil(width - room)));
    };
    read();
    const observer = new ResizeObserver(read);
    observer.observe(viewport);
    observer.observe(measure);
    observer.observe(button);
    for (const parent of ancestors) observer.observe(parent);
    return () => {
      observer.disconnect();
    };
  }, [measureTerminal]);
  const shift = measureTerminal ? terminalShift : 0;

  if (scene.periodEnd && !scene.ended && !scene.endState)
    return (
      <button
        type="button"
        className={css.finish}
        data-story-finish=""
        data-period-end=""
        data-outline={outlinePierWidth !== undefined || undefined}
        data-compact={compact || undefined}
        data-pinned={canvas ? "" : undefined}
        style={
          canvas
            ? { insetInlineEnd: canvas.inset, inlineSize: canvas.content }
            : undefined
        }
        onClick={open}
      >
        <span className={css.periodBoundary} aria-hidden="true" />
        <strong>
          Period ends
          <br />
          <span className={css.dueDate}>{scene.periodEnd}</span>
        </strong>
        <span>Next week follows</span>
      </button>
    );

  return (
    <button
      type="button"
      className={css.finish}
      data-outline={outlinePierWidth !== undefined || undefined}
      data-pinned={canvas ? "" : undefined}
      data-pier={canvas?.pier}
      data-fit-terminal={shift === undefined || undefined}
      data-shift-terminal={Boolean(shift) || undefined}
      data-enlarged={canvas?.enlarged || undefined}
      data-enlarged-text={canvas?.enlargedText || undefined}
      style={
        canvas
          ? ({
              insetInlineEnd: canvas.inset,
              inlineSize: canvas.content,
              "--finish-caption-inset": shift
                ? `${String(shift)}px`
                : undefined,
            } as CSSProperties)
          : outlinePierWidth === undefined
            ? undefined
            : ({
                "--outline-pier-width": `${String(outlinePierWidth)}px`,
              } as CSSProperties)
      }
      onClick={open}
      data-story-finish=""
      data-compact={compact || undefined}
      data-small-pier={smallPier || undefined}
      ref={pin}
      aria-description={scene.checks
        .map((check) => check.name + ": " + check.words)
        .join(". ")}
    >
      {
        <Pier
          state={
            scene.endState === "achieved" || preview === "achieved"
              ? "achieved"
              : scene.ended
                ? "dropped"
                : "ahead"
          }
        />
      }
      <strong>
        {scene.ended ?? (
          <>
            Due <span className={css.dueDate}>{scene.due}</span>
          </>
        )}
      </strong>
      {measureTerminal && (
        <span className={css.terminalMeasure} aria-hidden="true">
          <strong ref={terminalMeasure}>{scene.ended}</strong>
        </span>
      )}
      <span className={css.pips}>
        {scene.checks.slice(0, compact ? 3 : 9).map((check) => (
          <span key={check.id} data-check-state={check.state}>
            <Pip state={check.state} size={compact ? 16 : 20} />
          </span>
        ))}
      </span>
      {!compact && (
        <span className={css.finishWords} data-finish-words="">
          {failed && (
            <span>
              {scene.checks.filter((check) => check.state === "failed")
                .length === 1
                ? (scene.finishException ?? "1 failed check")
                : count(
                    scene.checks.filter((check) => check.state === "failed")
                      .length,
                    "failed check",
                  )}
            </span>
          )}
          {yours && scene.finishDecision && <span>{scene.finishDecision}</span>}
        </span>
      )}
    </button>
  );
}

export function Pip({
  state,
  size = 22,
}: {
  state: CheckState;
  size?: number;
}) {
  return (
    <span
      className={css.checkMark}
      style={{ "--pip": `${String(size)}px` } as CSSProperties}
      aria-hidden="true"
    >
      <CheckPip state={state} size="lg" />
    </span>
  );
}

export function Share({
  done,
  live,
  planned,
  label,
}: {
  done: number;
  live: number;
  planned: number;
  label: string;
}) {
  const total = Math.max(1, done + live + planned);
  return (
    <span className={css.share} data-share="" role="img" aria-label={label}>
      <i
        data-part="done"
        style={{ inlineSize: `${String((done / total) * 100)}%` }}
      />
      {live > 0 && (
        <i
          data-part="live"
          style={{ inlineSize: `${String((live / total) * 100)}%` }}
        />
      )}
    </span>
  );
}

export function stepSymbol(step: Step) {
  return step.symbol ?? (step.proposed ? "plan" : "document");
}
