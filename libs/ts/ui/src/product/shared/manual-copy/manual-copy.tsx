"use client";

import { useEffect, useRef } from "react";
import { cx } from "../../../styles/cx";
import styles from "./manual-copy.module.css";

export type ManualCopyProps = {
  value: string;
  /** Names the block for assistive tech. */
  label: string;
  className?: string;
};

/** Shows a value as selected, read-only text when the clipboard refuses it. */
export function ManualCopy({ value, label, className }: ManualCopyProps) {
  const block = useRef<HTMLElement>(null);
  useEffect(() => {
    const node = block.current;
    if (!node) return;
    node.focus({ preventScroll: true });
    window.getSelection()?.selectAllChildren(node);
  }, []);
  return (
    <code
      ref={block}
      className={cx(styles.manualCopy, className)}
      tabIndex={0}
      aria-label={label}
    >
      {value}
    </code>
  );
}
