"use client";

import { createRovingFocus, definePrimitive } from "@ui-sdk/core";
import { createParts } from "@ui-sdk/react/primitive";
import type { CSSProperties, ReactNode } from "react";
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
  return (
    <parts.Root className={styles.bar} aria-label={name}>
      {marks.map((mark, index) => {
        const isLast = index === marks.length - 1;
        return (
          <Tooltip key={mark.key} toggleable delay={0} closeDelay={0}>
            <TooltipTrigger
              className={styles.mark}
              aria-label={`${mark.label}: ${mark.detail}`}
              data-variant={mark.variant}
              data-first={index === 0 || undefined}
              data-last={
                (isLast && (!hasEnd || mark.variant === "over")) || undefined
              }
              data-before-end={
                (!isLast && marks[index + 1]?.variant === "over") || undefined
              }
              data-gap={!isLast || undefined}
              style={
                {
                  "--meter-mark-start": `${String(mark.start)}%`,
                  "--meter-mark-width": `${String(mark.end - mark.start)}%`,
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
