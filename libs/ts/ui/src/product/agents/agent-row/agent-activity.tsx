import { useTranslations } from "#translator";
import { useState, type CSSProperties, type PointerEvent } from "react";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "../../../primitives/tooltip";
import styles from "./agent-row.module.css";

export type AgentActivityHour = { time: string; writes: number };

function AgentActivityStrip({
  name,
  hours,
  scale,
}: {
  name: string;
  hours: readonly AgentActivityHour[];
  scale: number;
}) {
  const t = useTranslations();
  const [active, setActive] = useState<{ index: number; offset: number }>();
  const total = hours.reduce((sum, hour) => sum + hour.writes, 0);
  const max = Math.max(...hours.map((hour) => hour.writes));
  const peak = hours.findIndex((hour) => hour.writes === max);
  const selected = active === undefined ? undefined : hours[active.index];
  const peakHour = hours[peak];
  const label =
    total && peakHour
      ? t("ui.agents.agentActivity.peak", {
          name: `\u2068${name}\u2069`,
          count: total,
          time: peakHour.time,
        })
      : t("ui.agents.agentActivity.empty", { name: `\u2068${name}\u2069` });

  if (!hours.length) return null;

  function highlight(index: number, trigger: HTMLButtonElement) {
    const bounds = trigger.getBoundingClientRect();
    const bar = trigger.children.item(index)?.getBoundingClientRect();
    if (!bar) return;
    const offset = bar.left + bar.width / 2 - (bounds.left + bounds.width / 2);
    setActive((current) =>
      current?.index === index && current.offset === offset
        ? current
        : { index, offset },
    );
  }

  function highlightClosest(event: PointerEvent<HTMLButtonElement>) {
    if (event.pointerType !== "mouse") return;
    const trigger = event.currentTarget;
    const distances = Array.from(trigger.children, (bar) => {
      const { left, width } = bar.getBoundingClientRect();
      return Math.abs(left + width / 2 - event.clientX);
    });
    highlight(distances.indexOf(Math.min(...distances)), trigger);
  }

  return (
    <Tooltip
      open={selected !== undefined}
      delay={0}
      onOpenChange={(open, details) => {
        if (!open && details.reason === "escape-key") setActive(undefined);
      }}
    >
      <TooltipTrigger
        className={styles.activityStrip}
        aria-label={label}
        onPointerMove={highlightClosest}
        onPointerLeave={(event) => {
          if (
            event.currentTarget !==
            event.currentTarget.ownerDocument.activeElement
          )
            setActive(undefined);
        }}
        onFocus={(event) => {
          highlight(peak, event.currentTarget);
        }}
        onBlur={() => {
          setActive(undefined);
        }}
        onClick={(event) => {
          if (event.detail === 0) highlight(peak, event.currentTarget);
        }}
        onPointerUp={(event) => {
          if (event.pointerType === "touch")
            highlight(peak, event.currentTarget);
        }}
        onKeyDown={(event) => {
          if (event.key === "Escape") setActive(undefined);
          if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
          event.preventDefault();
          const direction = getComputedStyle(event.currentTarget).direction;
          const step =
            (event.key === "ArrowRight" ? 1 : -1) *
            (direction === "rtl" ? -1 : 1);
          const index = Math.max(
            0,
            Math.min((active?.index ?? peak) + step, hours.length - 1),
          );
          highlight(index, event.currentTarget);
        }}
      >
        {hours.map(({ time, writes }, index) => (
          <span
            key={time}
            aria-hidden="true"
            data-active={active?.index === index || undefined}
            className={styles.activityBar}
            style={
              {
                "--bar-portion":
                  scale > 0 ? Math.max(0, Math.min(writes / scale, 1)) : 0,
              } as CSSProperties
            }
          />
        ))}
      </TooltipTrigger>
      <TooltipContent
        align="center"
        alignOffset={active?.offset}
        className={styles.activityTip}
      >
        {selected && (
          <>
            <strong>
              {t("ui.agents.agentActivity.writes", { count: selected.writes })}
            </strong>
            <span>{selected.time}</span>
          </>
        )}
      </TooltipContent>
    </Tooltip>
  );
}

export function AgentActivity({
  name,
  hours,
  scale,
  usage,
  spaces,
  tools,
}: {
  name: string;
  hours: readonly AgentActivityHour[];
  scale: number;
  usage: string;
  spaces: number;
  tools: number;
}) {
  const t = useTranslations();
  return (
    <div className={styles.activity}>
      <AgentActivityStrip {...{ name, hours, scale }} />
      <span className={styles.usage}>
        {usage.split(" · ").map((part, index) => (
          <span key={index} className={styles.usagePart}>
            {part.split(/(\$[\d,.]+|\d+%)/u).map((piece, pieceIndex) =>
              pieceIndex % 2 ? (
                <span key={pieceIndex} className={styles.usageNumber}>
                  {piece}
                </span>
              ) : (
                piece
              ),
            )}
          </span>
        ))}
      </span>
      <span className={styles.activityCounts}>
        {t("ui.agents.agentActivity.coverage", { spaces, tools })}
      </span>
    </div>
  );
}
