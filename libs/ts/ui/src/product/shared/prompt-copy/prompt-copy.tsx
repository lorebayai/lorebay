"use client";

import { useTranslations } from "#translator";
import { Check, Copy } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import styles from "./prompt-copy.module.css";

export type PromptCopyValue = {
  /** The full clipboard payload, including the link and agent instructions. */
  text: string;
  shortLink: string;
};

export type PromptCopyProps = {
  title: string;
  taskKey: string;
  agentName: string;
  prompt: PromptCopyValue;
  /** Use inline inside an existing Task Card to fill its inner width. */
  layout?: "card" | "inline";
} & (
  | {
      expired?: boolean;
      /** Regenerate the prompt and clear expired when the new text is available. */
      onRenew: () => void | Promise<void>;
    }
  | { expired?: false; onRenew?: never }
);

type Feedback =
  | { kind: "copied" | "copy-again" }
  | {
      kind: "refused";
      shortcut: "⌘C" | "Ctrl+C";
    };

const copiedDurationMs = 2000;

export function PromptCopy({
  title,
  taskKey,
  agentName,
  prompt,
  layout = "card",
  expired,
  onRenew,
}: PromptCopyProps) {
  const t = useTranslations();
  const identity = [
    taskKey,
    agentName,
    expired ? "expired" : "current",
    prompt.shortLink,
    prompt.text,
  ].join("\n");
  const [copyResult, setCopyResult] = useState<{
    identity: string;
    revision: number;
    feedback?: Feedback;
  }>({ identity, revision: 0 });
  if (copyResult.identity !== identity) {
    setCopyResult({ identity, revision: copyResult.revision + 1 });
  }
  const { feedback, revision } = copyResult;
  const fallback = useRef<HTMLParagraphElement>(null);
  const latestAttempt = useRef(0);
  const copied = feedback?.kind === "copied";
  const refused = feedback?.kind === "refused";

  useEffect(() => {
    if (feedback?.kind === "copied") {
      const timer = window.setTimeout(() => {
        setCopyResult((current) => {
          if (current.revision !== revision || current.feedback !== feedback) {
            return current;
          }
          return { ...current, feedback: { kind: "copy-again" } };
        });
      }, copiedDurationMs);
      return () => {
        window.clearTimeout(timer);
      };
    }

    if (feedback?.kind === "refused" && fallback.current) {
      const paragraph = fallback.current;
      const selection = paragraph.ownerDocument.getSelection();
      const range = paragraph.ownerDocument.createRange();
      paragraph.focus();
      range.selectNodeContents(paragraph);
      selection?.removeAllRanges();
      selection?.addRange(range);
    }
  }, [feedback, revision]);

  async function copyPrompt() {
    const attempt = ++latestAttempt.current;
    let result: Feedback;
    try {
      await navigator.clipboard.writeText(prompt.text);
      result = { kind: "copied" };
    } catch {
      const shortcut = /Mac|iPhone|iPad|iPod/.test(navigator.platform)
        ? "⌘C"
        : "Ctrl+C";
      result = { kind: "refused", shortcut };
    }
    if (attempt !== latestAttempt.current) return;
    setCopyResult((current) => {
      if (current.revision !== revision) return current;
      return { ...current, feedback: result };
    });
  }

  const bdi = (value: React.ReactNode) => <bdi>{value}</bdi>;
  let label: React.ReactNode = t.rich("ui.compositions.promptCopy.copyFor", {
    agent: agentName,
    v: bdi,
  });
  if (expired) label = t("ui.compositions.promptCopy.renew");
  else if (copied) label = t("ui.compositions.promptCopy.copied");
  else if (feedback?.kind === "copy-again")
    label = t("ui.compositions.promptCopy.copyAgain");

  const instruction = expired
    ? t("ui.compositions.promptCopy.expired")
    : t.rich("ui.compositions.promptCopy.pasteHint", {
        agent: agentName,
        task: taskKey,
        v: bdi,
      });

  const content = (
    <div className={styles.content} data-layout={layout}>
      <h3 className={styles.title}>{title}</h3>
      <Button
        className={styles.action}
        data-copied={copied || undefined}
        variant={copied ? "secondary" : "primary"}
        size={layout === "inline" ? "lg" : "md"}
        leadingIcon={copied ? Check : Copy}
        onClick={expired ? onRenew : copyPrompt}
      >
        {label}
      </Button>
      <p className={styles.instruction} role="status">
        {feedback?.kind === "copied" || feedback?.kind === "copy-again"
          ? t.rich("ui.compositions.promptCopy.copiedHint", {
              agent: agentName,
              strong: (chunks) => <strong>{chunks}</strong>,
              v: (value) => <bdi>{value}</bdi>,
            })
          : feedback?.kind === "refused"
            ? t.rich("ui.compositions.promptCopy.refusedHint", {
                shortcut: feedback.shortcut,
                agent: agentName,
                strong: (chunks) => <strong>{chunks}</strong>,
                v: (value) => <bdi>{value}</bdi>,
              })
            : instruction}
      </p>
      {refused && (
        <p className={styles.fallback} ref={fallback} tabIndex={-1}>
          {prompt.text}
        </p>
      )}
    </div>
  );

  return layout === "inline" ? content : <Card size="tight">{content}</Card>;
}
