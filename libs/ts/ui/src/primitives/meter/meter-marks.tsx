"use client";

import { useTranslations } from "#translator";
import { createRovingFocus, definePrimitive } from "@ui-sdk/core";
import { createParts } from "@ui-sdk/react/primitive";
import {
  useEffect,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import { useFormats } from "../../format";
import { Button } from "../button";
import {
  Popover,
  PopoverClose,
  PopoverContent,
  PopoverTitle,
  PopoverTrigger,
} from "../popover";
import { Tooltip, TooltipContent, TooltipTrigger } from "../tooltip";
import styles from "./meter-gauge.module.css";

const marks = definePrimitive({
  name: "meter-marks",
  state: () => ({ focused: null as string | null }),
  api: (context) => ({
    roving: createRovingFocus(context, {
      slot: "mark",
      key: "focused",
      orientation: () => "both",
    }),
  }),
  slots: (slot) => ({
    root: slot({ attrs: () => ({ role: "group" }) }),
    mark: slot<{ value: string }>({
      props: { value: "string" },
      attrs: (state, part) => ({
        tabindex: part.api.roving.tabIndex(state, part),
      }),
      on: {
        keydown: (event, { el, api }) => {
          if (el) api.roving.keydown(event, el);
        },
      },
      bind: (el, part) => part.api.roving.bind(el, part),
    }),
  }),
});

const parts = createParts(marks, { root: "div", mark: "button" });

export interface MeterMark {
  key: string;
  start: number;
  end: number;
  label: string;
  detail: string;
  variant: "used" | "rest" | "over";
}

interface TouchTrack {
  width: number;
  minimum: number;
}

interface MarkTarget {
  first: number;
  after: number;
  touch?: { start: number; end: number };
}

function touchTargets(
  marks: readonly MeterMark[],
  { width, minimum }: TouchTrack,
) {
  const extension = Math.max(0, (minimum - width) / 2);
  const start = -extension;
  const end = width + extension;
  const groups: {
    first: number;
    after: number;
    start: number;
    center: number;
  }[] = [];
  let lastCenter = start;

  // Keep the boundary between the visible centers of neighboring targets.
  for (const [index, mark] of marks.entries()) {
    const center = ((mark.start + mark.end) / 200) * width;
    const previous = groups.at(-1);
    if (previous) {
      const boundary = Math.max(previous.start + minimum, lastCenter + 1);
      if (boundary > Math.min(center - 1, end - minimum)) {
        previous.after = index + 1;
      } else {
        groups.push({
          first: index,
          after: index + 1,
          start: boundary,
          center,
        });
      }
    } else {
      groups.push({ first: index, after: index + 1, start, center });
    }
    lastCenter = center;
  }

  let nextStart = end;
  return groups
    .reverse()
    .map(({ first, after, start: earliest, center }): MarkTarget => {
      const preferred = ((marks[first]?.start ?? 0) / 100) * width;
      const boundary =
        first === 0
          ? earliest
          : Math.max(
              earliest,
              Math.min(preferred, center - 1, nextStart - minimum),
            );
      const target = {
        first,
        after,
        touch: { start: boundary, end: nextStart },
      };
      nextStart = boundary;
      return target;
    })
    .reverse();
}

export function MeterMarks({
  name,
  marks,
  hasEnd,
  children,
}: {
  name: string;
  marks: readonly MeterMark[];
  hasEnd: boolean;
  children: ReactNode;
}) {
  const t = useTranslations();
  const formats = useFormats();
  const track = useRef<HTMLDivElement>(null);
  const [touchTrack, setTouchTrack] = useState<TouchTrack>();

  useEffect(() => {
    const element = track.current;
    if (!element) return;
    const pointer = window.matchMedia("(pointer: coarse)");
    const measure = () => {
      if (!pointer.matches) {
        setTouchTrack(undefined);
        return;
      }
      const style = getComputedStyle(element);
      const width = Number.parseFloat(style.inlineSize);
      const minimum = Number.parseFloat(
        style.getPropertyValue("--space-target-touch"),
      );
      if (width > 0 && minimum > 0) {
        setTouchTrack((previous) =>
          previous?.width === width && previous.minimum === minimum
            ? previous
            : { width, minimum },
        );
      }
    };
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    pointer.addEventListener("change", measure);
    return () => {
      observer.disconnect();
      pointer.removeEventListener("change", measure);
    };
  }, []);

  const targets: MarkTarget[] = touchTrack
    ? touchTargets(marks, touchTrack)
    : marks.map((_, index) => ({ first: index, after: index + 1 }));

  const markProps = marks.map((mark, index) => {
    const isLast = index === marks.length - 1;
    return {
      className: styles.mark,
      "data-variant": mark.variant,
      "data-first": index === 0 || undefined,
      "data-last":
        (isLast && (!hasEnd || mark.variant === "over")) || undefined,
      "data-before-end": marks[index + 1]?.variant === "over" || undefined,
      "data-gap": !isLast || undefined,
      style: {
        "--meter-mark-start": `${String(mark.start)}%`,
        "--meter-mark-width": `${String(mark.end - mark.start)}%`,
      } as CSSProperties,
    };
  });

  return (
    <parts.Root className={styles.bar} aria-label={name} ref={track}>
      {targets.map(({ first, after, touch }) => {
        const mark = marks[first];
        const graphics = markProps[first];
        if (!mark || !graphics) return null;
        if (touch && after > first + 1) {
          const grouped = marks.slice(first, after);
          return (
            <div className={styles.markGroup} key={mark.key}>
              <Popover>
                <PopoverTrigger
                  className={styles.groupTrigger}
                  aria-label={t("ui.primitives.meterMarks.showDetails", {
                    labels: formats.list(
                      grouped.map(({ label }) => `\u2068${label}\u2069`),
                      "comma",
                    ),
                  })}
                  style={
                    {
                      "--meter-touch-start": `${String(touch.start)}px`,
                      "--meter-touch-width": `${String(touch.end - touch.start)}px`,
                    } as CSSProperties
                  }
                  render={(props) => <parts.Mark {...props} value={mark.key} />}
                />
                <PopoverContent>
                  <PopoverTitle>{name}</PopoverTitle>
                  <dl className={styles.breakdown}>
                    {grouped.map(({ key, label, detail }) => (
                      <div key={key} className={styles.breakdownRow}>
                        <dt>{label}</dt>
                        <dd>{detail}</dd>
                      </div>
                    ))}
                  </dl>
                  <PopoverClose
                    render={<Button size="touch" variant="ghost" />}
                  >
                    {t("ui.primitives.meterMarks.close")}
                  </PopoverClose>
                </PopoverContent>
              </Popover>
              {grouped.map(({ key }, index) => (
                <span
                  key={key}
                  {...markProps[first + index]}
                  aria-hidden="true"
                >
                  <span className={styles.fill} />
                </span>
              ))}
            </div>
          );
        }

        return (
          <Tooltip key={mark.key} toggleable delay={0} closeDelay={0}>
            <TooltipTrigger
              {...graphics}
              aria-label={t("ui.primitives.meterMarks.markLabel", {
                label: `\u2068${mark.label}\u2069`,
                detail: `\u2068${mark.detail}\u2069`,
              })}
              style={
                {
                  ...graphics.style,
                  "--meter-touch-offset":
                    touch && touchTrack
                      ? `${String(touch.start - (mark.start / 100) * touchTrack.width)}px`
                      : undefined,
                  "--meter-touch-width": touch
                    ? `${String(touch.end - touch.start)}px`
                    : undefined,
                } as CSSProperties
              }
              render={(props, state) => (
                <parts.Mark
                  {...props}
                  value={mark.key}
                  data-active={state.open || undefined}
                />
              )}
            >
              <span className={styles.fill} aria-hidden="true" />
            </TooltipTrigger>
            <TooltipContent
              align="center"
              aria-hidden="true"
              className={styles.tip}
            >
              <strong>{mark.detail}</strong>
              <span>{mark.label}</span>
            </TooltipContent>
          </Tooltip>
        );
      })}
      {children}
    </parts.Root>
  );
}
