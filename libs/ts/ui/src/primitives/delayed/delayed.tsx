"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { useEffect, useState } from "react";
import { loadingDelayMs } from "../../styles/tokens";
import { partClassName } from "../../styles/part-class-name";
import styles from "./delayed.module.css";

export type DelayedProps = PartProps<"div"> & { delayMs?: number };

function DelayedContent({
  delayMs,
  render,
  className,
  ...props
}: DelayedProps & { delayMs: number }) {
  const [ready, setReady] = useState(false);
  useEffect(() => {
    const timeout = setTimeout(() => {
      setReady(true);
    }, delayMs);
    return () => {
      clearTimeout(timeout);
    };
  }, [delayMs]);
  if (!ready) return null;
  return renderElement(
    "div",
    mergeProps({ className: partClassName(styles.delayed, className) }, props),
    render,
  );
}

export function Delayed({ delayMs = loadingDelayMs, ...props }: DelayedProps) {
  return <DelayedContent key={delayMs} {...props} delayMs={delayMs} />;
}
