"use client";

import { useTranslations } from "#translator";
import { CodeBlock } from "@lorebay/ui/code-block";
import type { Translate } from "@lorebay/ui/messages";
import { Fragment, type ReactNode } from "react";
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

export function blockLabel(lang: string, t?: Translate): string {
  switch (lang) {
    case "toml":
      return t ? t("web.connectAi.join.codeToml") : "TOML";
    case "yaml":
    case "yml":
      return t ? t("web.connectAi.join.codeYaml") : "YAML";
    case "bash":
    case "sh":
    case "shell":
      return t ? t("web.connectAi.join.codeCommands") : "Commands";
    default:
      return lang
        ? lang.toUpperCase()
        : t
          ? t("web.connectAi.join.codeSnippet")
          : "Snippet";
  }
}

function inlineCode(text: string): ReactNode {
  const parts: ReactNode[] = [];
  let offset = 0;
  for (const match of text.matchAll(/`([^`]+)`/gu)) {
    const index = match.index;
    if (index > offset) parts.push(text.slice(offset, index));
    parts.push(
      <code key={index} className={styles.inlineCode}>
        {match[1]}
      </code>,
    );
    offset = index + match[0].length;
  }
  if (offset < text.length) parts.push(text.slice(offset));
  return parts.length > 0 ? parts : text;
}

export function TextLines({
  text,
  inlineCode: drawInlineCode = false,
}: {
  text: string;
  inlineCode?: boolean;
}) {
  const lines = text.split("\n");
  return (
    <>
      {lines.map((line, index) => (
        <Fragment key={index}>
          {index > 0 && <br />}
          {drawInlineCode ? inlineCode(line) : line}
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
  const t = useTranslations();
  return (
    <div className={styles.steps}>
      {parseConnectStep(step).map((block, index) => {
        if (block.kind === "text") {
          return (
            <p key={index}>
              <TextLines text={block.text} inlineCode />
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
              label={t("web.connectAi.join.codeJson")}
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
            label={blockLabel(block.lang, t)}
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
