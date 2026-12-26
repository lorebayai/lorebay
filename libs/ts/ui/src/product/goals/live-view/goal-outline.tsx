"use client";

import { useTranslations } from "#translator";
import { Button } from "../../../primitives/button";
import { ChapterMark, Finish, stepSymbol } from "./road-parts";
import { StationGlyph } from "./station-art";
import { Icon } from "../../../icon";
import { ChevronDown, ChevronRight } from "lucide-react";
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { CanvasActorTile, RecordMark, type RoadActor } from "./record-mark";
import {
  liveChapter,
  pastChapters,
  plannedSteps,
  tallies,
  type GoalRoad,
  type Chapter,
  type Step,
} from "./records";
import { useMedia } from "./use-media";
import type { RoadDestination } from "./goal-road-canvas";
import { cx } from "../../../styles/cx";
import css from "./road.module.css";
import local from "./outline.module.css";
export function GoalOutline(props: GoalOutlineProps | TaskOutlineProps) {
  return "task" in props ? (
    <TaskOutline {...props} />
  ) : (
    <GoalReading {...props} />
  );
}

function GoalReading({
  atEarlier,
  scene,
  actor,
  actorByName,
  phone,
  open,
  renderNow,
  renderChapter,
  chapterAction,
  stepAction,
}: GoalOutlineProps) {
  const t = useTranslations();
  const live = liveChapter(scene);
  const compact = useMedia("(max-width: 1024px)");
  const large = useMedia("(min-width: 1920px)");
  const pierWidth = phone || compact ? 72 : large ? 96 : 88;
  const allPast = pastChapters(scene);
  const [showAll, setShowAll] = useState(atEarlier);
  const earlierHeading = useEarlierHeading(atEarlier);
  const earlier = allPast.slice(0, -1).toReversed();
  const older = earlier.slice(0, showAll ? undefined : 3);
  const previous = allPast.at(-1);
  const next = plannedSteps(scene);
  const archived = !!scene.ended;
  const period = Boolean(scene.periodEnd);
  const starting = !!live && allPast.length === 0;
  const dropped = scene.endState === "dropped";
  const chapterRow = (chapter: Chapter, isEarlier = false) => (
    <OutlineChapter
      key={chapter.id}
      chapter={chapter}
      period={period}
      tally={
        isEarlier
          ? period
            ? t("ui.goalLive.goalOutline.tasksEnded", {
                count: chapter.tasksDone,
              })
            : tallies(t, chapter)
                .map(({ text }) => text)
                .join(" · ")
          : undefined
      }
      action={chapterAction?.(chapter)}
    >
      {renderChapter(chapter)}
    </OutlineChapter>
  );
  return (
    <OutlineFrame phone={phone}>
      <div
        className={local.outlineReading}
        data-started={starting || undefined}
        data-kept={scene.keptVersion || undefined}
      >
        {starting && (
          <div className={local.outlineStart} data-road-start="">
            <i aria-hidden="true" /> <span>{scene.startLabel}</span>
          </div>
        )}
        {previous && (
          <div className={local.outlinePast}>{chapterRow(previous)}</div>
        )}
        {live && (
          <div className={local.outlineNow}>
            <span className={local.nowNode} aria-hidden="true">
              <CanvasActorTile actor={actor} size={29} />
            </span>
            {renderNow(live)}
          </div>
        )}
        {!live && !archived && scene.chapters.length === 0 && (
          <p>
            {t(
              scene.unassigned
                ? "ui.goalLive.goalOutline.noAgent"
                : "ui.goalLive.goalOutline.noChapters",
            )}
          </p>
        )}
        {dropped && (
          <span
            className={local.outlineStop}
            data-stop-mark=""
            role="img"
            aria-label={t("ui.goalLive.goalOutline.workStopped")}
          />
        )}
        <div
          className={local.outlineNext}
          data-ended={archived || undefined}
          data-stopped={dropped || undefined}
        >
          {next.length > 0 && <h2>{t("ui.goalLive.goalOutline.next")}</h2>}
          {next.slice(0, 2).map((step) => {
            const action = stepAction?.(step);
            const button = (
              <button
                type="button"
                className={local.outlineFold}
                key={step.id}
                onClick={() => {
                  open({ kind: "step", id: step.id });
                }}
              >
                <span
                  className={cx(css.nextDisc, local.nextDisc)}
                  data-proposed={step.proposed || undefined}
                >
                  {step.needs ? (
                    <RecordMark actor={actorByName(step.needs)} />
                  ) : (
                    <StationGlyph kind={stepSymbol(step)} />
                  )}
                </span>
                <strong>{step.title}</strong>
              </button>
            );
            return action ? (
              <div key={step.id} className={local.outlineStepRow}>
                {button}
                {action}
              </div>
            ) : (
              button
            );
          })}
          {next.length > 2 && (
            <Button
              className={local.outlineMore}
              variant="ghost"
              size="touch"
              trailingIcon={ChevronRight}
              onClick={() => {
                open({ kind: "plan" });
              }}
            >
              {t("ui.goalLive.goalOutline.moreInPlan", {
                count: next.length - 2,
              })}
            </Button>
          )}
        </div>
        <div
          className={local.outlineFinish}
          data-ended={archived || undefined}
          data-stopped={dropped || undefined}
        >
          {!dropped && (
            <svg
              className={local.outlineFinishRoad}
              viewBox="0 0 64 64"
              preserveAspectRatio="none"
              aria-hidden="true"
            >
              <path d="M3 0v29a16 16 0 0 0 16 16h45" />
            </svg>
          )}
          <Finish
            scene={scene}
            compact={false}
            outlinePierWidth={pierWidth}
            open={() => {
              if (period && live && !archived && !scene.endState)
                open({ kind: "chapter", id: live.id });
              else open({ kind: "checks" });
            }}
          />
        </div>
      </div>
      {earlier.length > 0 && (
        <section
          className={local.earlierChapters}
          aria-label={t("ui.goalLive.goalOutline.earlierChapters")}
          data-spaced-earlier={
            (phone && (scene.endState === "achieved" || dropped)) || undefined
          }
        >
          <h2 tabIndex={-1} ref={earlierHeading}>
            {t("ui.goalLive.goalOutline.earlierChapters")}
          </h2>
          <div className={local.earlierList}>
            {older.map((chapter) => chapterRow(chapter, true))}
          </div>
          {!showAll && earlier.length > older.length && (
            <Button
              className={local.outlineMore}
              data-periods={period || undefined}
              size="touch"
              variant="ghost"
              onClick={() => {
                setShowAll(true);
                if (period) earlierHeading.current?.focus();
              }}
            >
              {period
                ? t("ui.goalLive.goalOutline.morePeriods", {
                    count: earlier.length - older.length,
                  })
                : t("ui.goalLive.goalOutline.moreChapters", {
                    count: earlier.length - older.length,
                  })}
            </Button>
          )}
        </section>
      )}
    </OutlineFrame>
  );
}

interface GoalOutlineProps {
  atEarlier: boolean;
  scene: GoalRoad & {
    periodEnd?: string;
    ended?: string;
    due: string;
    keptVersion?: boolean;
    unassigned?: boolean;
    finishException?: string;
    finishDecision?: string;
  };
  actor: RoadActor;
  actorByName: (name: string) => RoadActor;
  phone: boolean;
  open: (target: RoadDestination) => void;
  renderNow: (chapter: Chapter) => ReactNode;
  renderChapter: (chapter: Chapter) => ReactNode;
  chapterAction?: (chapter: Chapter) => ReactNode;
  stepAction?: (step: Step) => ReactNode;
}

export interface TaskOutlineProps {
  task: {
    chapters: readonly Chapter[];
    active?: string;
    atEarlier: boolean;
    phone: boolean;
    order: "newest" | "oldest";
    onOrderChange: (order: "newest" | "oldest") => void;
    shelf: ReactNode;
    current: ReactNode;
    renderChapter: (chapter: Chapter) => ReactNode;
    chapterAction?: (chapter: Chapter) => ReactNode;
    chapterFooter?: (chapter: Chapter) => ReactNode;
    tally: (chapter: Chapter) => string;
    onChapter: (chapterId?: string) => void;
    /** Set when chapters arrive by page; without it the list folds locally. */
    more?: { has: boolean; loading: boolean; load: () => void };
  };
}

function TaskOutline({ task }: TaskOutlineProps) {
  const t = useTranslations();
  const oldest = task.order === "oldest";
  const [expanded, setExpanded] = useState(false);
  const earlierHeading = useEarlierHeading(task.atEarlier);
  const earlier = oldest
    ? task.chapters.slice(0, -1)
    : task.chapters.slice(0, -1).reverse();
  const more = task.more;
  const shown =
    !more && task.phone && !task.atEarlier && !expanded && !task.active
      ? earlier.slice(0, 3)
      : earlier;
  return (
    <OutlineFrame task phone={task.phone}>
      <div className={local.taskOutlineMain}>
        <div className={local.taskOutlineCurrent}>{task.current}</div>
        {(earlier.length > 0 || more?.has) && (
          <section
            className={local.taskOutlineEarlier}
            aria-labelledby="task-earlier-chapters"
          >
            <div className={local.taskOutlineHeading}>
              <h2 tabIndex={-1} ref={earlierHeading} id="task-earlier-chapters">
                {t("ui.goalLive.goalOutline.earlierChapters")}
              </h2>
              <Button
                size="page-action"
                density="compact"
                variant="ghost"
                trailingIcon={ChevronDown}
                onClick={() => {
                  task.onOrderChange(oldest ? "newest" : "oldest");
                }}
              >
                {t(
                  oldest
                    ? "ui.goalLive.goalOutline.oldestFirst"
                    : "ui.goalLive.goalOutline.newestFirst",
                )}
              </Button>
            </div>
            {shown.map((chapter) => (
              <OutlineChapter
                key={chapter.id}
                chapter={chapter}
                tally={task.tally(chapter)}
                control={{
                  open: task.active === chapter.id,
                  onChange: task.onChapter,
                }}
                action={task.chapterAction?.(chapter)}
                footer={task.chapterFooter?.(chapter)}
              >
                {task.active === chapter.id
                  ? task.renderChapter(chapter)
                  : null}
              </OutlineChapter>
            ))}
            {earlier.length > shown.length && (
              <Button
                size="page-action"
                density="compact"
                variant="ghost"
                trailingIcon={ChevronRight}
                onClick={() => {
                  setExpanded(true);
                }}
              >
                {t("ui.goalLive.goalOutline.moreChapters", {
                  count: earlier.length - shown.length,
                })}
              </Button>
            )}
            {more?.has && (
              <Button
                size="page-action"
                density="compact"
                variant="ghost"
                trailingIcon={ChevronRight}
                disabled={more.loading}
                focusableWhenDisabled
                onClick={more.load}
              >
                {t(
                  more.loading
                    ? "ui.goalLive.goalOutline.loadingChapters"
                    : "ui.goalLive.goalOutline.moreChaptersButton",
                )}
              </Button>
            )}
          </section>
        )}
      </div>
      {task.shelf}
    </OutlineFrame>
  );
}

function useEarlierHeading(atEarlier: boolean) {
  const heading = useRef<HTMLHeadingElement>(null);
  useLayoutEffect(() => {
    if (!atEarlier) return;
    heading.current?.focus({ preventScroll: true });
    heading.current?.scrollIntoView({ block: "start" });
  }, [atEarlier]);
  return heading;
}

function OutlineFrame({
  task,
  phone,
  children,
}: {
  task?: boolean;
  phone: boolean;
  children: ReactNode;
}) {
  const t = useTranslations();
  return (
    <section
      className={task ? local.taskOutline : local.outline}
      aria-label={t(
        task
          ? "ui.goalLive.goalOutline.taskOutlineLabel"
          : "ui.goalLive.goalOutline.goalOutlineLabel",
      )}
      data-live-outline={task ? "" : undefined}
      data-phone={phone || undefined}
    >
      {children}
    </section>
  );
}

function OutlineChapter({
  chapter,
  control,
  period,
  tally,
  action,
  footer,
  children,
}: {
  chapter: Chapter;
  control?: { open: boolean; onChange: (id?: string) => void };
  period?: boolean;
  tally?: string;
  action?: ReactNode;
  footer?: ReactNode;
  children: ReactNode;
}) {
  const t = useTranslations();
  const details = (
    <details
      className={control ? local.taskOutlineChapter : local.outlineChapter}
      data-outline-chapter={control ? chapter.id : undefined}
      open={control?.open}
    >
      <summary
        onClick={
          control
            ? (event) => {
                event.preventDefault();
                control.onChange(control.open ? undefined : chapter.id);
              }
            : undefined
        }
      >
        {control ? (
          <Icon icon={ChevronRight} />
        ) : (
          <span className={cx(css.disc, local.chapterDisc)} data-outline="">
            <ChapterMark chapter={chapter} />
          </span>
        )}
        <span>
          <strong>{chapter.name}</strong>
          {!control && <small>{chapter.dates}</small>}
          {period && (
            <span className={local.periodSpend}>
              {chapter.spend ?? t("ui.goalLive.goalOutline.spendNotReported")}
            </span>
          )}
          {tally && <small>{tally}</small>}
        </span>
        {control ? <time>{chapter.dates}</time> : <Icon icon={ChevronDown} />}
      </summary>
      {children}
    </details>
  );
  if (!action && !footer) return details;
  const row = action ? (
    <div
      className={
        control ? local.taskOutlineChapterRow : local.outlineChapterRow
      }
    >
      {details}
      {action}
    </div>
  ) : (
    details
  );
  if (!footer) return row;
  return (
    <>
      {row}
      {footer}
    </>
  );
}
