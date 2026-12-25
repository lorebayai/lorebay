"use client";

import { useTranslations } from "#translator";
import type { Translate } from "../../../../messages";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { CircleCheck, CircleX, RotateCcw } from "lucide-react";
import { useState } from "react";
import { useFormats } from "../../../format";
import { Icon } from "../../../icon";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "../../../primitives/tooltip";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { partClassName } from "../../../styles/part-class-name";
import styles from "./check-pips.module.css";

export type CheckPipState =
  | "passed"
  | "says"
  | "failed"
  | "unchecked"
  | "cleared"
  | "frozen"
  | "proposed";

function checkPipStateLabel(t: Translate, state: CheckPipState): string {
  switch (state) {
    case "passed":
      return t("ui.goals.checkPipWords.passed");
    case "says":
      return t("ui.goals.checkPipWords.claimedPass");
    case "failed":
      return t("ui.goals.checkPipWords.failed");
    case "unchecked":
      return t("ui.goals.checkPipWords.notChecked");
    case "cleared":
      return t("ui.goals.checkPipWords.cleared");
    case "frozen":
      return t("ui.goals.checkPipWords.frozen");
    case "proposed":
      return t("ui.goals.checkPip.proposed");
  }
}

export interface CheckPipItem {
  key: string;
  text: string;
  state: CheckPipState;
  by?: string;
  /** Additional status wording, such as the last passing version of a cleared check. */
  detail?: string;
}

const stateIcons: Partial<Record<CheckPipState, typeof CircleCheck>> = {
  passed: CircleCheck,
  failed: CircleX,
  cleared: RotateCcw,
  frozen: CircleCheck,
};

export function checkPipWords(
  t: Translate,
  { state, by, detail }: CheckPipItem,
): string {
  switch (state) {
    case "passed": {
      const name = by?.trim().split(/\s+/u)[0];
      return name
        ? t("ui.goals.checkPipWords.passedBy", { name })
        : t("ui.goals.checkPipWords.passed");
    }
    case "says":
      return by
        ? t("ui.goals.checkPipWords.claimedPassBy", { name: by })
        : t("ui.goals.checkPipWords.claimedPass");
    case "failed":
      return by
        ? t("ui.goals.checkPipWords.failedBy", { name: by })
        : t("ui.goals.checkPipWords.failed");
    case "proposed":
      return t("ui.goals.checkPipWords.proposed");
    case "cleared":
    case "frozen": {
      const word =
        state === "cleared"
          ? t("ui.goals.checkPipWords.cleared")
          : t("ui.goals.checkPipWords.frozen");
      return detail
        ? t("ui.goals.checkPipWords.detailed", { state: word, detail })
        : word;
    }
    case "unchecked":
      return t("ui.goals.checkPipWords.notChecked");
  }
}

export type CheckPipProps = Omit<PartProps<"span">, "children"> & {
  state: CheckPipState;
  size?: "sm" | "md" | "lg";
};

/** A named inline check mark, intended to sit beside status words or a tally. */
export function CheckPip({
  state,
  size = "lg",
  className,
  render,
  ...props
}: CheckPipProps) {
  const t = useTranslations();
  const glyph = stateIcons[state];
  return renderElement(
    "span",
    mergeProps(
      {
        className: partClassName(styles.pip, className),
        "data-state": state,
        "data-size": size,
        role: "img",
        "aria-label": checkPipStateLabel(t, state),
        children: glyph ? (
          <Icon icon={glyph} className={styles.icon} />
        ) : (
          <span className={styles.dot} />
        ),
      },
      props,
    ),
    render,
  );
}

export type CheckPipsProps = Omit<PartProps<"div">, "children"> & {
  name: string;
  checks: readonly CheckPipItem[];
  agent?: string;
  variant?: "segmented" | "phone";
};

/** Displays checks in supplied order and announces the activated check's status. */
export function CheckPips({
  name,
  checks,
  agent,
  variant = "segmented",
  className,
  render,
  ...props
}: CheckPipsProps) {
  const t = useTranslations();
  const formats = useFormats();
  const [announcement, setAnnouncement] = useState<{
    key: string;
    count: number;
  } | null>(null);
  const announcedCheck = announcement
    ? checks.find((check) => check.key === announcement.key)
    : undefined;
  const announcedText = announcedCheck
    ? t("ui.goals.checkPips.segmentLabel", {
        key: announcedCheck.key,
        text: announcedCheck.text,
        status: checkPipWords(t, announcedCheck),
      })
    : "";
  const passed = checks.filter((check) => check.state === "passed").length;
  const claims = checks.filter((check) => check.state === "says");
  const failures = checks.filter((check) => check.state === "failed");
  const tally = t("ui.goals.checkPips.tally", {
    passed: formats.number(passed),
    total: formats.number(checks.length),
  });
  const reporter = agent || claims[0]?.by || "";
  const label = t("ui.goals.checkPips.groupLabel", { name });

  const content = (
    <>
      <div className={styles.line}>
        <div className={styles.segments} role="group" aria-label={label}>
          {checks.map((check, index) => {
            const align =
              index < checks.length / 3
                ? "start"
                : index >= (checks.length * 2) / 3
                  ? "end"
                  : "center";
            const status = checkPipWords(t, check);
            const accessibleName = t("ui.goals.checkPips.segmentLabel", {
              key: check.key,
              text: check.text,
              status,
            });
            return (
              <Tooltip key={check.key} delay={0} closeOnPress={false}>
                <TooltipTrigger
                  className={styles.segment}
                  data-state={check.state}
                  type="button"
                  aria-label={accessibleName}
                  onClick={() => {
                    setAnnouncement((current) => ({
                      key: check.key,
                      count: (current?.count ?? 0) + 1,
                    }));
                  }}
                />
                <TooltipContent align={align} sideOffset={10}>
                  <b className={styles.checkKey}>{check.key}</b> {status}
                </TooltipContent>
              </Tooltip>
            );
          })}
        </div>
        <span className={styles.fraction}>
          <bdi>{tally}</bdi>
        </span>
      </div>
      <p className={styles.words} dir="auto">
        {t.rich("ui.goals.checkPips.checked", {
          passed: formats.number(passed),
          total: formats.number(checks.length),
          strong: (chunks) => <strong>{chunks}</strong>,
        })}
        {claims.length > 0 && (
          <>
            {" · "}
            {t.rich("ui.goals.checkPips.claims", {
              number: claims.length,
              count: formats.number(claims.length),
              hasReporter: reporter ? "yes" : "no",
              reporter,
              v: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </>
        )}
        {failures.length > 0 && (
          <>
            {" · "}
            {t.rich("ui.goals.checkPips.failed", {
              keys: () =>
                formats
                  .listParts(
                    failures.map(({ key }) => key),
                    "comma",
                  )
                  .map((part, index) =>
                    part.type === "element" ? (
                      <span
                        key={`${String(index)}-${part.value}`}
                        className={styles.key}
                      >
                        {part.value}
                      </span>
                    ) : (
                      part.value
                    ),
                  ),
            })}
          </>
        )}
      </p>
      <VisuallyHidden role="status">
        <span key={announcement?.count ?? 0}>{announcedText}</span>
      </VisuallyHidden>
    </>
  );

  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.root, className),
        "data-variant": variant,
        children: content,
      },
      props,
    ),
    render,
  );
}

const legendStates = ["passed", "says", "failed", "unchecked"] as const;

const tallyLimit = 40;

export type CheckPipsTrackProps = Omit<PartProps<"span">, "children"> &
  (
    | {
        /** One state per check, in check order. */
        states: readonly CheckPipState[];
        variant?: "default" | "compact" | "task";
      }
    | {
        variant: "pips";
        name: string;
        items: readonly { key: string; label: string; state: CheckPipState }[];
      }
  );

/** Still marks, with a name per mark when the individual outcomes are meaningful. */
export function CheckPipsTrack(props: CheckPipsTrackProps) {
  if (props.variant === "pips") {
    const { variant, items, name, className, render, ...rest } = props;
    return renderElement(
      "span",
      mergeProps(
        {
          className: partClassName(styles.segments, className),
          "data-still": "",
          "data-size": variant,
          role: "group",
          "aria-label": name,
          children: items.map(({ key, label, state }) => (
            <span
              key={key}
              className={styles.segment}
              data-state={state}
              role="img"
              title={label}
              aria-label={label}
            />
          )),
        },
        rest,
      ),
      render,
    );
  }
  const { states, variant = "default", className, render, ...rest } = props;
  const task = variant === "task";
  const parts =
    states.length > (task ? 8 : tallyLimit)
      ? [...new Set(states)].map((state) => ({
          state,
          count: states.filter((each) => each === state).length,
        }))
      : states.map((state) => ({ state, count: 1 }));
  const pips =
    (variant === "compact" && states.length <= 6) ||
    (task && states.length <= 8);
  const own = {
    className: partClassName(styles.segments, className),
    "data-still": "",
    "data-size": pips ? "pips" : task ? "compact" : variant,
    "aria-hidden": true,
    children: parts.map(({ state, count }, index) => (
      <span
        key={`${String(index)}-${state}`}
        className={styles.segment}
        data-state={state}
        style={count > 1 ? { flexGrow: count } : undefined}
      />
    )),
  };
  return renderElement("span", mergeProps(own, rest), render);
}

export type CheckPipsLegendProps = Omit<PartProps<"ul">, "children">;

export function CheckPipsLegend({
  className,
  render,
  ...props
}: CheckPipsLegendProps) {
  const t = useTranslations();
  return renderElement(
    "ul",
    mergeProps(
      {
        className: partClassName(styles.legend, className),
        role: "list",
        children: legendStates.map((state) => (
          <li key={state}>
            <span
              className={styles.swatch}
              data-state={state}
              aria-hidden="true"
            />
            {checkPipStateLabel(t, state)}
          </li>
        )),
      },
      props,
    ),
    render,
  );
}
