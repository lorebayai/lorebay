"use client";

import { announce } from "@ui-sdk/core";
import { useShortcutHint } from "@ui-sdk/react/shortcuts";
import { useEffect, useId, useRef, type ComponentPropsWithoutRef } from "react";
import { Kbd } from "../../../primitives/kbd";
import { cx } from "../../../styles/cx";
import styles from "./manual-copy.module.css";

export type ManualCopyProps = Omit<
  ComponentPropsWithoutRef<"div">,
  "children"
> & {
  value: string;
  /** Names the selectable block for assistive tech. */
  label: string;
};

/** Says how to copy text that's already selected, where the page shows that text. */
export function ManualCopyHint({ id }: { id?: string }) {
  const keys = useShortcutHint("mod+c");
  return (
    <p id={id} className={styles.hint}>
      Couldn't copy.{" "}
      <span className={styles.keys}>
        Press{" "}
        <Kbd label={keys.text.includes("⌘") ? "Command C" : "Control C"}>
          {keys.text}
        </Kbd>{" "}
        to copy it.
      </span>
      <span className={styles.touch}>Touch and hold it, then tap Copy.</span>
    </p>
  );
}

/** Shows a value the clipboard refused, selected for copying by hand; focus stays where it was. */
export function ManualCopy({
  value,
  label,
  className,
  hidden,
  ...props
}: ManualCopyProps) {
  const hint = useId();
  const root = useRef<HTMLDivElement>(null);
  const block = useRef<HTMLPreElement>(null);
  const said = useRef<string | undefined>(undefined);
  useEffect(() => {
    if (hidden) return;
    const node = block.current;
    if (node) node.ownerDocument.getSelection()?.selectAllChildren(node);
    // Strict Mode runs effects twice; one refusal is read once.
    if (said.current === value) return;
    said.current = value;
    announce("Couldn't copy. The text is selected for copying by hand.");
  }, [value, hidden]);
  useEffect(() => {
    root.current?.scrollIntoView({
      block: "nearest",
      inline: "nearest",
      behavior: "instant",
    });
  }, []);
  // Keep refusal state across disclosures while removing their hidden markup.
  if (hidden) return null;
  return (
    <div {...props} ref={root} className={cx(styles.manualCopy, className)}>
      <ManualCopyHint id={hint} />
      <pre
        ref={block}
        className={styles.value}
        role="region"
        aria-label={label}
        aria-describedby={hint}
        tabIndex={0}
      >
        <bdi dir="auto">{value}</bdi>
      </pre>
    </div>
  );
}
