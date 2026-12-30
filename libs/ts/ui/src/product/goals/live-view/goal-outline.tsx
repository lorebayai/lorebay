"use client";

import { useTranslations } from "#translator";
import {
  Collapsible,
  CollapsiblePanel,
  CollapsibleTrigger,
} from "@ui-sdk/react/collapsible";
import {
  ChevronDown,
  CircleCheck,
  CircleDashed,
  CircleX,
  FileText,
} from "lucide-react";
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Icon } from "../../../icon";
import { Button } from "../../../primitives/button";
import { cx } from "../../../styles/cx";
import { RecordMark, type RoadActor } from "./record-mark";
import local from "./outline.module.css";

export interface LiveStep {
  id: string;
  title: string;
  age?: string;
  failed?: boolean;
  body?: ReactNode;
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
}

export interface LiveNowStep {
  id?: string;
  title: string;
  failed?: boolean;
  progress?: { done: number; total: number };
  age?: string;
  file?: {
    name: string;
    actionLabel: string;
    onOpen: () => void;
  };
  body?: ReactNode;
  defaultOpen?: boolean;
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
}

export interface LiveQuietState {
  actor: RoadActor;
  title: string;
  quote: string;
  primaryAction?: ReactNode;
  seeStepsLabel: string;
}

export interface GoalOutlineProps {
  label: string;
  next?: string;
  now?: LiveNowStep;
  done: readonly LiveStep[];
  lead?: ReactNode;
  order?: {
    value: "newest" | "oldest";
    onChange: (value: "newest" | "oldest") => void;
  };
  more?: {
    label: string;
    loading?: boolean;
    onClick: () => void;
  };
  empty?: string;
  folds?: ReactNode;
  quiet?: LiveQuietState;
  phone: boolean;
  atEarlier?: boolean;
  hasSelectedChapter?: boolean;
  hasFailure?: boolean;
  defaultShowSteps?: boolean;
}

export function GoalOutline({
  label,
  next,
  now,
  done,
  lead,
  order,
  more,
  empty,
  folds,
  quiet,
  phone,
  atEarlier = false,
  hasSelectedChapter = false,
  hasFailure = false,
  defaultShowSteps = false,
}: GoalOutlineProps) {
  const t = useTranslations();
  const [showingSteps, setShowingSteps] = useState(defaultShowSteps);
  const anyFailure =
    hasFailure || Boolean(now?.failed) || done.some((step) => step.failed);
  const stepsVisible =
    showingSteps || atEarlier || hasSelectedChapter || anyFailure;
  const earlierRef = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    if (!atEarlier) return;
    earlierRef.current?.focus({ preventScroll: true });
    earlierRef.current?.scrollIntoView({ block: "start" });
  }, [atEarlier]);

  if (phone && quiet && !stepsVisible) {
    return (
      <section
        className={local.shell}
        aria-label={label}
        data-live-outline=""
        data-phone=""
        data-quiet=""
      >
        <div className={local.quietPhone}>
          <div className={local.quietCenter}>
            <RecordMark actor={quiet.actor} size="lg" badge />
            <h2 className={local.quietTitle}>{quiet.title}</h2>
            <p className={local.quietQuote}>{quiet.quote}</p>
          </div>
          <div className={local.quietActions}>
            {quiet.primaryAction}
            <Button
              variant="secondary"
              size="touch"
              className={local.quietButton}
              onClick={() => {
                setShowingSteps(true);
              }}
            >
              {quiet.seeStepsLabel}
            </Button>
          </div>
        </div>
      </section>
    );
  }

  const hasSteps = Boolean(now || done.length > 0 || more);
  const hasSide = Boolean(folds);

  return (
    <section
      className={local.shell}
      aria-label={label}
      data-live-outline=""
      data-phone={phone || undefined}
      data-has-side={hasSide || undefined}
    >
      <div className={cx(local.layout, hasSide && local.layoutWithSide)}>
        <div className={local.main}>
          {lead}
          {quiet && (!phone || stepsVisible) && (
            <div className={local.quietCard} data-quiet-card="">
              <div className={local.quietCardCopy}>
                <strong className={local.quietCardTitle}>{quiet.title}</strong>
                <p className={local.quietCardQuote}>{quiet.quote}</p>
              </div>
              {quiet.primaryAction && (
                <div className={local.quietCardAction}>
                  {quiet.primaryAction}
                </div>
              )}
            </div>
          )}
          {next && (
            <p className={local.nextLine}>
              <Icon icon={CircleDashed} className={local.nextIcon} />
              <span>{next}</span>
            </p>
          )}
          {now && <NowSheet now={now} phone={phone} />}
          {!hasSteps && empty && <p className={local.empty}>{empty}</p>}
          {(done.length > 0 || more) && (
            <div ref={earlierRef} tabIndex={-1} className={local.doneSection}>
              {!phone && order && done.length > 1 && (
                <div className={local.orderRow}>
                  <Button
                    size="page-action"
                    density="compact"
                    variant="ghost"
                    trailingIcon={ChevronDown}
                    onClick={() => {
                      order.onChange(
                        order.value === "oldest" ? "newest" : "oldest",
                      );
                    }}
                  >
                    {t(
                      order.value === "oldest"
                        ? "ui.goalLive.goalOutline.oldestFirst"
                        : "ui.goalLive.goalOutline.newestFirst",
                    )}
                  </Button>
                </div>
              )}
              {done.length > 0 && (
                <div className={local.doneCard}>
                  {done.map((step) => (
                    <DoneStepRow key={step.id} step={step} phone={phone} />
                  ))}
                </div>
              )}
              {more && (
                <div className={local.moreRow}>
                  <Button
                    variant="ghost"
                    size={phone ? "touch" : "md"}
                    disabled={more.loading}
                    focusableWhenDisabled
                    onClick={more.onClick}
                  >
                    {more.label}
                  </Button>
                </div>
              )}
            </div>
          )}
        </div>
        {folds && <aside className={local.side}>{folds}</aside>}
      </div>
    </section>
  );
}

function NowSheet({ now, phone }: { now: LiveNowStep; phone: boolean }) {
  const t = useTranslations();
  const hasProgress = Boolean(now.progress && now.progress.total > 0);
  const doneCount = now.progress?.done ?? 0;
  const totalCount = now.progress?.total ?? 0;
  const percent = hasProgress
    ? Math.min(100, Math.round((doneCount / totalCount) * 100))
    : 0;
  const progressText = hasProgress
    ? t("ui.goalLive.goalOutline.stepsOfTotal", {
        done: doneCount,
        total: totalCount,
      })
    : undefined;

  return (
    <Collapsible
      className={local.nowCard}
      data-failed={now.failed || undefined}
      defaultOpen={now.defaultOpen}
      open={now.open}
      onOpenChange={now.onOpenChange}
    >
      <div className={local.nowHead}>
        {now.body ? (
          <h2 className={local.nowHeading}>
            <CollapsibleTrigger className={local.nowTrigger} data-story-now="">
              <NowHeaderContent
                title={now.title}
                failed={now.failed}
                progressText={phone ? undefined : progressText}
              />
            </CollapsibleTrigger>
          </h2>
        ) : (
          <h2 className={local.nowHeading}>
            <span className={local.nowStatic} data-story-now="">
              <NowHeaderContent
                title={now.title}
                failed={now.failed}
                progressText={phone ? undefined : progressText}
              />
            </span>
          </h2>
        )}
        {hasProgress && (
          <div
            className={local.progressTrack}
            role="progressbar"
            aria-valuemin={0}
            aria-valuemax={totalCount}
            aria-valuenow={doneCount}
            aria-label={progressText}
          >
            <span
              className={local.progressFill}
              style={{ inlineSize: `${String(percent)}%` }}
            />
          </div>
        )}
        {phone && (progressText || now.age) && (
          <div className={local.nowPhoneMeta}>
            <span>{progressText}</span>
            {now.age && <time>{now.age}</time>}
          </div>
        )}
      </div>
      {now.file && (
        <div className={local.nowFile}>
          <span className={local.nowFileInfo}>
            <Icon icon={FileText} className={local.nowFileIcon} />
            <span className={local.nowFileName}>{now.file.name}</span>
          </span>
          <Button
            variant="secondary"
            size={phone ? "touch" : "md"}
            onClick={now.file.onOpen}
          >
            {now.file.actionLabel}
          </Button>
        </div>
      )}
      {now.body && (
        <CollapsiblePanel className={local.stepPanel}>
          <div className={local.nowBody}>{now.body}</div>
        </CollapsiblePanel>
      )}
    </Collapsible>
  );
}

function NowHeaderContent({
  title,
  failed,
  progressText,
}: {
  title: string;
  failed?: boolean;
  progressText?: string;
}) {
  const t = useTranslations();
  return (
    <>
      {failed ? (
        <Icon icon={CircleX} className={local.failIcon} />
      ) : (
        <span className={local.liveArc} aria-hidden="true" />
      )}
      <span className={local.nowTitle}>{title}</span>
      {(failed || progressText) && (
        <span className={local.nowTrailing}>
          {failed && (
            <span className={local.failedLabel}>
              {t("ui.goalLive.goalOutline.stepFailed")}
            </span>
          )}
          {progressText && (
            <span className={local.nowProgress}>{progressText}</span>
          )}
        </span>
      )}
    </>
  );
}

function DoneStepRow({ step, phone }: { step: LiveStep; phone: boolean }) {
  const t = useTranslations();
  return (
    <Collapsible
      className={local.doneRow}
      data-outline-chapter={step.id}
      data-failed={step.failed || undefined}
      open={step.open}
      onOpenChange={step.onOpenChange}
    >
      <CollapsibleTrigger className={local.doneTrigger}>
        <Icon
          icon={step.failed ? CircleX : CircleCheck}
          className={step.failed ? local.failIcon : local.doneIcon}
        />
        <span className={local.doneTitle}>{step.title}</span>
        {step.failed && (
          <span className={local.failedLabel}>
            {t("ui.goalLive.goalOutline.stepFailed")}
          </span>
        )}
        {!phone && step.age && (
          <time className={local.doneAge}>{step.age}</time>
        )}
        {!phone && <Icon icon={ChevronDown} className={local.chevron} />}
      </CollapsibleTrigger>
      <CollapsiblePanel className={local.stepPanel}>
        <div className={local.doneBody}>{step.body}</div>
      </CollapsiblePanel>
    </Collapsible>
  );
}
