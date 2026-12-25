"use client";

import { useTranslations } from "#translator";
import { startOfWeek } from "@ui-sdk/core/date";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { useCallback, useSyncExternalStore } from "react";
import { formats, useFormats, type Formats } from "../../format";
import { Tooltip, TooltipContent, TooltipTrigger } from "../tooltip";
import styles from "./relative-time.module.css";

const minute = 60_000;
const day = 24 * 60 * minute;

export type RelativeTimeProps = Omit<
  PartProps<"time">,
  "children" | "dateTime"
> & {
  /** An ISO timestamp, Date, or Unix time in milliseconds. */
  dateTime: string | Date | number;
  variant?: "compact" | "graded" | "sentence";
  size?: "default" | "phone";
  /** A controlled reference time in milliseconds, for views with their own clock. */
  now?: number;
  /** An IANA zone for dates and clock times. Defaults to the page's. */
  timeZone?: string;
  /** Words before the timestamp in the tooltip, such as “Last heard”. */
  tooltipPrefix?: string;
  defaultTooltipOpen?: boolean;
};

function displayLabel(
  { isoDay, firstWeekday, time, dateTime, age, ago }: Formats,
  timestamp: number,
  reference: number | null,
  variant: NonNullable<RelativeTimeProps["variant"]>,
  dateLabel: string,
) {
  if (reference === null) return dateLabel;
  const elapsed = reference - timestamp;

  if (variant === "graded") {
    const day = isoDay(timestamp);
    const today = isoDay(reference);
    if (day === today) return time(timestamp);
    if (elapsed >= 0 && day >= startOfWeek(today, firstWeekday))
      return dateTime(timestamp, { weekday: "long" });
    return dateLabel;
  }

  if (elapsed < 0 || elapsed >= 7 * day) return dateLabel;
  const minutes = elapsed / minute;
  return variant === "sentence" || minutes < 1 ? ago(minutes) : age(minutes);
}

export function RelativeTime({
  dateTime,
  now,
  timeZone: displayZone,
  variant = "compact",
  size = "default",
  tooltipPrefix,
  defaultTooltipOpen,
  className,
  render,
  "aria-describedby": descriptionId,
  ...props
}: RelativeTimeProps) {
  const timestamp = new Date(dateTime).getTime();
  const origin = variant === "graded" ? 0 : timestamp;
  const live = now === undefined && Number.isFinite(timestamp);
  const getTime = useCallback(
    () => now ?? origin + Math.floor((Date.now() - origin) / minute) * minute,
    [now, origin],
  );
  const subscribe = useCallback(
    (update: () => void) => {
      if (!live) return () => {};
      let timer: ReturnType<typeof setTimeout>;
      const schedule = () => {
        timer = setTimeout(
          () => {
            update();
            schedule();
          },
          Math.max(1, getTime() + minute - Date.now()),
        );
      };
      schedule();
      return () => {
        clearTimeout(timer);
      };
    },
    [getTime, live],
  );
  const reference = useSyncExternalStore(subscribe, getTime, () => now ?? null);
  const t = useTranslations();
  const page = useFormats();

  if (!Number.isFinite(timestamp)) return null;

  const date = new Date(timestamp);
  const format = displayZone ? formats(page.locale, displayZone) : page;
  const yearOf = (at: number) => format.isoDay(at).slice(0, 4);
  const dayOptions = {
    month: "short",
    day: "numeric",
    year:
      reference !== null && yearOf(timestamp) === yearOf(reference)
        ? undefined
        : ("numeric" as const),
  } as const;
  const dateLabel = format.dateTime(timestamp, dayOptions);
  const exact = t("ui.primitives.relativeTime.exact", {
    date: format.dateTime(timestamp, { ...dayOptions, weekday: "short" }),
    time: format.time(timestamp),
  });

  return (
    <Tooltip type="description" toggleable defaultOpen={defaultTooltipOpen}>
      <TooltipTrigger
        className={styles.time}
        render={(triggerProps) =>
          renderElement(
            "time",
            mergeProps(
              { ...triggerProps, type: undefined, role: undefined },
              {
                dateTime: date.toISOString(),
                "data-variant": variant,
                "data-size": size,
                tabIndex: 0,
                className,
                "aria-describedby":
                  [descriptionId, triggerProps["aria-describedby"]]
                    .filter(Boolean)
                    .join(" ") || undefined,
                children: displayLabel(
                  format,
                  timestamp,
                  reference,
                  variant,
                  dateLabel,
                ),
              },
              props,
            ),
            render,
          )
        }
      />
      <TooltipContent align="center" sideOffset={6}>
        {tooltipPrefix
          ? t("ui.primitives.relativeTime.prefixed", {
              prefix: tooltipPrefix,
              exact,
            })
          : exact}
      </TooltipContent>
    </Tooltip>
  );
}
