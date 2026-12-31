"use client";

import { useTranslations } from "#translator";
import type { CheckPipState } from "@lorebay/ui/check-pips";
import { useFormats } from "@lorebay/ui/format";
import { LtrValue } from "@lorebay/ui/ltr-value";
import css from "./goal-page-view.module.css";

const RADIUS = 74;
const CIRCUMFERENCE = 2 * Math.PI * RADIUS;
const GAP = 24;

function arcColor(state: CheckPipState | "claimed") {
  if (state === "passed") return "var(--color-dot-success)";
  if (state === "failed") return "var(--color-dot-danger)";
  return "var(--color-outline-subtle)";
}

export function GoalProgressRing({
  states,
}: {
  states: readonly (CheckPipState | "claimed")[];
}) {
  const t = useTranslations();
  const format = useFormats();
  const total = states.length;
  const passed = states.filter((state) => state === "passed").length;
  const failed = states.filter((state) => state === "failed").length;
  const says = states.filter(
    (state) => state === "says" || state === "claimed",
  ).length;
  const label = t("web.goalPages.page.ringLabel", {
    passed: format.number(passed),
    total: format.number(total),
    hasFailed: failed > 0 ? "yes" : "no",
    failed: format.number(failed),
    hasSays: says > 0 ? "yes" : "no",
    says: format.number(says),
  });
  const count = Math.max(total, 1);
  const slot = CIRCUMFERENCE / count;
  const dash = total > 1 ? Math.max(4, slot - GAP) : CIRCUMFERENCE - 1;
  const startOffset = total > 1 ? GAP / 2 : 0;
  const fraction = t("web.goalPages.page.ringFraction", {
    passed: format.number(passed),
    total: format.number(total),
  });
  return (
    <span className={css.ringWrap}>
      <svg
        className={css.ring}
        viewBox="0 0 168 168"
        role="img"
        aria-label={label}
      >
        <g
          fill="none"
          strokeWidth="12"
          strokeLinecap="round"
          transform="rotate(-90 84 84)"
        >
          {(total > 0 ? states : (["unchecked"] as const)).map(
            (state, index) => {
              const offset = -(startOffset + index * slot);
              const isSays = state === "says" || state === "claimed";
              return (
                <g key={index}>
                  <circle
                    cx="84"
                    cy="84"
                    r={RADIUS}
                    stroke={arcColor(state)}
                    strokeDasharray={`${String(dash)} ${String(CIRCUMFERENCE)}`}
                    strokeDashoffset={String(offset)}
                  />
                  {isSays && (
                    <circle
                      cx="84"
                      cy="84"
                      r={RADIUS}
                      stroke="var(--color-dot-success)"
                      strokeLinecap="butt"
                      strokeDasharray={`${String(Math.max(2, dash * 0.45))} ${String(CIRCUMFERENCE)}`}
                      strokeDashoffset={String(offset)}
                    />
                  )}
                </g>
              );
            },
          )}
        </g>
        <text className={css.ringText} x="84" y="96" textAnchor="middle">
          {fraction}
        </text>
      </svg>
      <span className={css.ringBeside} aria-hidden="true">
        <LtrValue>{fraction}</LtrValue>
      </span>
    </span>
  );
}
