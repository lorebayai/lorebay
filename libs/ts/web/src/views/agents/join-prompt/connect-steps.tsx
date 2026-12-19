"use client";

import { CodeBlock } from "@lorebay/ui/code-block";
import { Fragment } from "react";
import styles from "./connect-steps.module.css";

type StepBlock =
  | { readonly kind: "text"; readonly text: string }
  | { readonly kind: "code"; readonly lang: string; readonly text: string };

export function parseConnectStep(step: string): readonly StepBlock[] {
  const blocks: StepBlock[] = [];
  const textLines: string[] = [];
  const codeLines: string[] = [];
  let inFence = false;
  let fenceLang = "";

  const flushText = () => {
    const raw = textLines.join("\n").trim();
    textLines.length = 0;
    if (!raw) return;
    for (const paragraph of raw.split(/\n[ \t]*\n/u)) {
      const cleaned = paragraph.trim();
      if (cleaned) blocks.push({ kind: "text", text: cleaned });
    }
  };

  for (const line of step.split(/\r?\n/u)) {
    const trimmed = line.trimStart();
    if (!inFence && trimmed.startsWith("```")) {
      flushText();
      fenceLang = trimmed.slice(3).trim().toLowerCase();
      inFence = true;
      continue;
    }
    if (inFence && line.trim() === "```") {
      blocks.push({
        kind: "code",
        lang: fenceLang,
        text: codeLines.join("\n"),
      });
      codeLines.length = 0;
      fenceLang = "";
      inFence = false;
      continue;
    }
    (inFence ? codeLines : textLines).push(line);
  }

  if (inFence) {
    blocks.push({ kind: "code", lang: fenceLang, text: codeLines.join("\n") });
  } else {
    flushText();
  }
  return blocks;
}

export function blockLabel(lang: string): string {
  switch (lang) {
    case "toml":
      return "TOML";
    case "yaml":
    case "yml":
      return "YAML";
    case "bash":
    case "sh":
    case "shell":
      return "Commands";
    default:
      return lang ? lang.toUpperCase() : "Snippet";
  }
}

export function TextLines({ text }: { text: string }) {
  const lines = text.split("\n");
  return (
    <>
      {lines.map((line, index) => (
        <Fragment key={index}>
          {index > 0 && <br />}
          {line}
        </Fragment>
      ))}
    </>
  );
}

export function ConnectSteps({
  step,
  onCopy,
}: {
  step: string;
  onCopy?: () => void;
}) {
  return (
    <div className={styles.steps}>
      {parseConnectStep(step).map((block, index) => {
        if (block.kind === "text") {
          return (
            <p key={index}>
              <TextLines text={block.text} />
            </p>
          );
        }
        if (
          (block.lang === "bash" ||
            block.lang === "sh" ||
            block.lang === "shell") &&
          !block.text.includes("\n")
        ) {
          return (
            <CodeBlock
              key={index}
              variant="command"
              text={block.text}
              onCopyResult={
                onCopy
                  ? (result) => {
                      if (result === "copied") onCopy();
                    }
                  : undefined
              }
            />
          );
        }
        if (block.lang === "json") {
          return (
            <CodeBlock
              key={index}
              variant="json"
              label="JSON"
              text={block.text}
              onCopyResult={
                onCopy
                  ? (result) => {
                      if (result === "copied") onCopy();
                    }
                  : undefined
              }
            />
          );
        }
        return (
          <CodeBlock
            key={index}
            variant="prompt"
            label={blockLabel(block.lang)}
            text={block.text}
            onCopyResult={
              onCopy
                ? (result) => {
                    if (result === "copied") onCopy();
                  }
                : undefined
            }
          />
        );
      })}
    </div>
  );
}
