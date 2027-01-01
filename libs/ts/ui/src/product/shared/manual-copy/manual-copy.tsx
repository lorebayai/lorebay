"use client";

import { useTranslations } from "#translator";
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
  /** Omits the leading failure phrase when the adjacent button already shows it. */
  hideFailurePrefix?: boolean;
};

/** Says how to copy text that's already selected, where the page shows that text. */
export function ManualCopyHint({
  id,
  hideFailurePrefix = false,
}: {
  id?: string;
  hideFailurePrefix?: boolean;
}) {
  const t = useTranslations();
  const keys = useShortcutHint("mod+c");
  const keyLabel = t(
    keys.text.includes("⌘")
      ? "ui.shared.manualCopy.commandC"
      : "ui.shared.manualCopy.controlC",
  );
  return (
    <p id={id} className={styles.hint}>
      {!hideFailurePrefix && <>{t("ui.shared.manualCopy.couldntCopy")} </>}
      <span className={styles.keys}>
        {t.rich("ui.shared.manualCopy.pressKeys", {
          keys: keys.text,
          kbd: (chunks) => <Kbd label={keyLabel}>{chunks}</Kbd>,
        })}
      </span>
      <span className={styles.touch}>
        {t("ui.shared.manualCopy.touchHint")}
      </span>
    </p>
  );
}

/** Shows a value the clipboard refused, selected for copying by hand; focus stays where it was. */
export function ManualCopy({
  value,
  label,
  hideFailurePrefix,
  className,
  hidden,
  ...props
}: ManualCopyProps) {
  const t = useTranslations();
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
    announce(t("ui.shared.manualCopy.announced"));
  }, [value, hidden, t]);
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
      <ManualCopyHint id={hint} hideFailurePrefix={hideFailurePrefix} />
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
