"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { Copy, Link, Presentation, Sheet } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Icon } from "../../../icon";
import { Button } from "../../../primitives/button";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { cx } from "../../../styles/cx";
import { ManualCopy } from "../manual-copy";
import styles from "./sample-rows.module.css";

const descriptions = {
  tasks: "Sample: what Tasks will hold",
  files: "Sample: what Files will hold",
  spend: "Sample: what Spend will hold",
};
const fileIcons = [Presentation, Sheet, Link] as const;
const taskWidths = ["62%", "44%", "74%"];
const barHeights = ["40%", "62%", "50%", "78%", "58%", "90%", "68%"];

export interface SampleRowsLabels {
  sample: string;
  /** The sample's accessible name. */
  description: string;
  /** The files sample's deck, sheet and link tiles. */
  fileTypes: readonly [string, string, string];
  filesNote: string;
}

export type SampleRowsProps = Omit<
  PartProps<"div">,
  "children" | "className"
> & {
  className?: string;
  variant?: keyof typeof descriptions;
  labels?: Partial<SampleRowsLabels>;
};

/** Labeled draft geometry that can sit inside an empty page, group, or widget. */
export function SampleRows({
  variant = "tasks",
  labels: customLabels,
  className,
  render,
  ...props
}: SampleRowsProps) {
  const labels: SampleRowsLabels = {
    sample: "Sample",
    description: descriptions[variant],
    fileTypes: ["Deck", "Sheet", "Link"],
    filesNote: "Your agents' results show here",
    ...customLabels,
  };
  return renderElement(
    "div",
    mergeProps(
      {
        className: cx(styles.sample, className),
        "data-variant": variant,
        children: (
          <>
            <div role="img" aria-label={labels.description}>
              <p className={styles.label} aria-hidden="true">
                {labels.sample}
              </p>
              <div className={styles.geometry} aria-hidden="true">
                {variant === "tasks" &&
                  taskWidths.map((width) => (
                    <div key={width} className={styles.row}>
                      <span className={cx(styles.dash, styles.chip)} />
                      <div className={styles.taskMain}>
                        <span
                          className={cx(styles.dash, styles.titleBar)}
                          style={{ width }}
                        />
                        <span className={styles.taskMeta}>
                          <span className={cx(styles.dash, styles.agentMark)} />
                          <span className={cx(styles.dash, styles.avatar)} />
                          <span className={cx(styles.dash, styles.metaBar)} />
                        </span>
                      </div>
                      <span className={cx(styles.dash, styles.ageBar)} />
                    </div>
                  ))}
                {variant === "files" && (
                  <div className={styles.tiles}>
                    {fileIcons.map((icon, index) => (
                      <span
                        key={index}
                        className={cx(styles.dash, styles.tile)}
                      >
                        <Icon icon={icon} />
                        {labels.fileTypes[index]}
                      </span>
                    ))}
                  </div>
                )}
                {variant === "spend" && (
                  <div className={styles.bars}>
                    {barHeights.map((height) => (
                      <span
                        key={height}
                        className={styles.dash}
                        style={{ height }}
                      />
                    ))}
                  </div>
                )}
              </div>
            </div>
            {variant === "files" && (
              <p className={styles.fileNote}>{labels.filesNote}</p>
            )}
          </>
        ),
      },
      props,
    ),
    render,
  );
}

export interface SamplePromptActionLabels {
  /** The button, given the agent's name when known. */
  copy: (agentName?: string) => string;
  copied: string;
  retry: string;
  copiedAnnouncement: string;
  failedAnnouncement: string;
  /** Names the prompt text shown for copying by hand. */
  manual: string;
}

const defaultPromptLabels: SamplePromptActionLabels = {
  copy: (agentName) => `Copy a prompt for ${agentName ?? "your agent"}`,
  copied: "Copied",
  retry: "Try again",
  copiedAnnouncement: "Prompt copied",
  failedAnnouncement: "Couldn't copy the prompt. Try again.",
  manual: "Prompt to copy by hand",
};

export type SamplePromptActionProps = {
  prompt: string;
  agentName?: string;
  size?: "sm" | "md" | "touch";
  labels?: Partial<SamplePromptActionLabels>;
};

export function SamplePromptAction(props: SamplePromptActionProps) {
  return <CopyPrompt key={props.prompt} {...props} />;
}

function CopyPrompt({
  prompt,
  agentName,
  size,
  labels: customLabels,
}: SamplePromptActionProps) {
  const labels = { ...defaultPromptLabels, ...customLabels };
  const [feedback, setFeedback] = useState<"copied" | "failed">();
  const pending = useRef<object | null>(null);
  const timer = useRef<number | undefined>(undefined);

  useEffect(
    () => () => {
      pending.current = null;
      window.clearTimeout(timer.current);
    },
    [],
  );

  async function copy() {
    if (pending.current) return;
    window.clearTimeout(timer.current);
    setFeedback(undefined);
    const request = {};
    pending.current = request;
    let outcome: "copied" | "failed";
    try {
      await navigator.clipboard.writeText(prompt);
      outcome = "copied";
    } catch {
      outcome = "failed";
    }
    if (pending.current !== request) return;
    setFeedback(outcome);
    if (outcome === "failed") {
      pending.current = null;
      return;
    }
    timer.current = window.setTimeout(() => {
      pending.current = null;
      setFeedback(undefined);
    }, 1600);
  }

  return (
    <>
      <Button
        size={size}
        leadingIcon={Copy}
        className={styles.prompt}
        onClick={() => {
          void copy();
        }}
      >
        {feedback === "copied"
          ? labels.copied
          : feedback === "failed"
            ? labels.retry
            : labels.copy(agentName)}
      </Button>
      <VisuallyHidden role="status">
        {feedback === "copied"
          ? labels.copiedAnnouncement
          : feedback === "failed"
            ? labels.failedAnnouncement
            : ""}
      </VisuallyHidden>
      {feedback === "failed" && (
        <ManualCopy value={prompt} label={labels.manual} />
      )}
    </>
  );
}
