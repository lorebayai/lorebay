"use client";

import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import type { CSSProperties, ReactNode } from "react";
import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "../../../primitives/avatar";
import { partClassName } from "../../../styles/part-class-name";
import { StatusLabel, type StatusState } from "../../shared/status-label";
import { useElapsedMinutes } from "./elapsed-minutes";
import styles from "./now-line.module.css";

type FixedTiming = {
  kind: "fixed";
  label?: string;
  gridTime?: string;
  lastChange?: string;
};

type ElapsedTiming = {
  kind: "elapsed";
  started?: string;
} & (
  | {
      /** Unix time in milliseconds. */
      lastChangedAt: number;
      minutes?: never;
    }
  | {
      /** The elapsed minutes for a view with its own clock. */
      minutes: number;
      lastChangedAt?: never;
    }
);

export type NowLineTiming = FixedTiming | ElapsedTiming;

export interface NowLinePerson {
  id: string;
  initials: string;
  image?: string;
}

export interface NowLinePresence {
  label: string;
  people: readonly NowLinePerson[];
}

export interface NowLineSteps {
  /** The current step, starting at one. */
  current: number;
  total: number;
}

export type NowLineProps = Omit<PartProps<"div">, "children"> & {
  what: string;
  who?: string;
  viewer?: string;
  since?: string;
  variant?: "sentence" | "grid" | "steps";
  size?: "default" | "compact";
  steps?: NowLineSteps;
  presence?: NowLinePresence;
  detail?: ReactNode;
} & (
    | { state: "working"; timing?: NowLineTiming }
    | { state: Exclude<StatusState<"task">, "working">; timing?: FixedTiming }
  );

const maxStepMarks = 100;

function StepMarks({ current, total, done }: NowLineSteps & { done: boolean }) {
  return (
    <div
      className={styles.marks}
      style={{ "--now-line-step-count": total } as CSSProperties}
      aria-hidden="true"
    >
      {Array.from({ length: total }, (_, index) => {
        const step = index + 1;
        return (
          <span
            className={styles.mark}
            key={step}
            data-status={
              done || step < current
                ? "done"
                : step === current
                  ? "current"
                  : "idle"
            }
          />
        );
      })}
    </div>
  );
}

function useTiming(timing: NowLineTiming | undefined) {
  const t = useTranslations();
  const lastChangedAt =
    timing?.kind === "elapsed" && Number.isFinite(timing.lastChangedAt)
      ? timing.lastChangedAt
      : undefined;
  const liveMinutes = useElapsedMinutes(lastChangedAt);

  if (timing?.kind === "fixed") {
    return {
      clockText: timing.label,
      gridTime: timing.gridTime ?? timing.label,
      lastChange: timing.lastChange,
    };
  }

  if (
    !timing ||
    (lastChangedAt === undefined && !Number.isFinite(timing.minutes))
  ) {
    return {};
  }

  const minutes = Math.floor(timing.minutes ?? liveMinutes);
  const lastChange = t("ui.tasks.nowLine.lastChangeAge", {
    minutes: Math.max(0, minutes),
  });
  const { started } = timing;

  return {
    started,
    lastChange,
    clockText: started
      ? t("ui.tasks.nowLine.clock", { started, lastChange })
      : lastChange,
    gridTime: started,
  };
}

export function NowLine({
  what,
  state,
  who,
  viewer,
  since,
  timing,
  variant = "sentence",
  size = "default",
  steps,
  presence,
  detail,
  render,
  className,
  ...props
}: NowLineProps) {
  const t = useTranslations();
  const { clockText, gridTime, started, lastChange } = useTiming(timing);
  const stateLabel = (
    <StatusLabel
      object="task"
      state={state}
      who={who}
      viewer={viewer}
      since={since}
    />
  );
  const tally =
    variant === "steps" &&
    steps &&
    Number.isSafeInteger(steps.current) &&
    Number.isSafeInteger(steps.total) &&
    steps.current > 0 &&
    steps.current <= steps.total
      ? steps
      : undefined;
  const title = tally
    ? t("ui.tasks.nowLine.step", {
        current: state === "done" ? tally.total : tally.current,
        total: tally.total,
      })
    : t("ui.tasks.nowLine.now");

  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.root, className),
        "data-variant": variant,
        "data-size": size,
        children: (
          <>
            {variant === "grid" ? (
              <dl className={styles.grid}>
                <div>
                  <dt>{t("ui.tasks.nowLine.state")}</dt>
                  <dd>{stateLabel}</dd>
                </div>
                <div>
                  <dt>{t("ui.tasks.nowLine.now")}</dt>
                  <dd>{what}</dd>
                </div>
                {gridTime && (
                  <div>
                    <dt>
                      {started
                        ? t("ui.tasks.nowLine.started")
                        : t("ui.tasks.nowLine.time")}
                    </dt>
                    <dd className={styles.gridTime}>{gridTime}</dd>
                  </div>
                )}
                {lastChange && (
                  <div>
                    <dt>{t("ui.tasks.nowLine.lastChange")}</dt>
                    <dd className={styles.gridTime}>{lastChange}</dd>
                  </div>
                )}
              </dl>
            ) : (
              <>
                <div className={styles.line}>
                  {stateLabel}
                  <span className={styles.what}>
                    {t.rich("ui.tasks.nowLine.current", {
                      title,
                      what,
                      label: (chunks) => <strong>{chunks}</strong>,
                      text: (chunks) => <bdi>{chunks}</bdi>,
                    })}
                  </span>
                </div>
                {tally && tally.total <= maxStepMarks && (
                  <StepMarks {...tally} done={state === "done"} />
                )}
                {clockText && <p className={styles.clock}>{clockText}</p>}
              </>
            )}
            {variant !== "steps" && presence?.label && (
              <span className={styles.presence}>
                {presence.people.length > 0 && (
                  <span className={styles.faces} aria-hidden="true">
                    {presence.people.map(({ id, initials, image }) => (
                      <Avatar className={styles.face} key={id} size="xs">
                        {image && <AvatarImage alt="" src={image} />}
                        <AvatarFallback>{initials}</AvatarFallback>
                      </Avatar>
                    ))}
                  </span>
                )}
                <span className={styles.what}>{presence.label}</span>
              </span>
            )}
            {detail && <div className={styles.detail}>{detail}</div>}
          </>
        ),
      },
      props,
    ),
    render,
  );
}
