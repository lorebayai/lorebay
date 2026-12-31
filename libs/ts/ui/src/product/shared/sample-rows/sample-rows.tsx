"use client";

import { useTranslations } from "#translator";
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

const descriptionKeys = {
  tasks: "ui.compositions.sampleRows.tasksDescription",
  files: "ui.compositions.sampleRows.filesDescription",
  spend: "ui.compositions.sampleRows.spendDescription",
} as const;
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
  variant?: keyof typeof descriptionKeys;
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
  const t = useTranslations();
  const labels: SampleRowsLabels = {
    sample: t("ui.compositions.sampleRows.sample"),
    description: t(descriptionKeys[variant]),
    fileTypes: [
      t("ui.compositions.sampleRows.deck"),
      t("ui.compositions.sampleRows.sheet"),
      t("ui.compositions.sampleRows.link"),
    ],
    filesNote: t("ui.compositions.sampleRows.filesNote"),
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
  /** Names the prompt text shown for copying by hand. */
  manual: string;
}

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
  const t = useTranslations();
  const labels: SamplePromptActionLabels = {
    copy: (name) =>
      name
        ? t.markup("ui.compositions.samplePromptAction.copyFor", {
            agent: name,
            v: (text) => text,
          })
        : t("ui.compositions.samplePromptAction.copy"),
    copied: t("ui.compositions.samplePromptAction.copied"),
    retry: t("ui.compositions.samplePromptAction.retry"),
    copiedAnnouncement: t(
      "ui.compositions.samplePromptAction.copiedAnnouncement",
    ),
    manual: t("ui.compositions.samplePromptAction.manual"),
    ...customLabels,
  };
  const [feedback, setFeedback] = useState<"copied" | "failed">();
  const [manualAttempt, setManualAttempt] = useState(0);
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
      setManualAttempt((attempt) => attempt + 1);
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
            : customLabels?.copy
              ? labels.copy(agentName)
              : agentName
                ? t.rich("ui.compositions.samplePromptAction.copyFor", {
                    agent: agentName,
                    v: (value) => <bdi>{value}</bdi>,
                  })
                : labels.copy(agentName)}
      </Button>
      <VisuallyHidden role="status">
        {feedback === "copied" ? labels.copiedAnnouncement : ""}
      </VisuallyHidden>
      {feedback === "failed" && (
        <ManualCopy key={manualAttempt} value={prompt} label={labels.manual} />
      )}
    </>
  );
}
