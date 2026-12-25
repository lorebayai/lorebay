"use client";

import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { Fragment, useRef } from "react";
import { partClassName } from "../../styles/part-class-name";
import { useOverflowProps } from "../../styles/overflow";
import { CopyButton } from "../copy-button";
import { Tooltip, TooltipContent, TooltipTrigger } from "../tooltip";
import styles from "./code-block.module.css";

type CodeBlockLayout =
  | { variant: "command" | "secret"; label?: never; copyPlacement?: never }
  | { variant: "prompt"; copyPlacement?: "header"; label: string }
  | { variant: "prompt"; copyPlacement: "below"; label?: never }
  | { variant: "json"; label: string; copyPlacement?: never };

const copyLabels = {
  command: "ui.primitives.codeBlock.copyCommand",
  secret: "ui.primitives.codeBlock.copySecret",
  json: "ui.primitives.codeBlock.copyJson",
  prompt: "ui.primitives.codeBlock.copyAll",
} as const;

export type CodeBlockProps = Omit<PartProps<"div">, "children"> &
  CodeBlockLayout & {
    /** Displays and copies the same text, excluding the command's decorative prompt. */
    text: string;
    copyLabel?: string;
    copyAccessibleLabel?: string;
    /** CopyButton's feedback after a copy, in place of its own wording. */
    copiedLabel?: string;
    failedLabel?: string;
    copiedAnnouncement?: string;
    copyDisabled?: boolean;
    /** Reports each copy, one made by hand after a refusal included, and keeps a refusal shown until then. */
    onCopyResult?: (result: "copied" | "failed") => void;
  };

function jsonContent(text: string) {
  const tokens = text.split(/("(?:[^"\\\r\n]|\\.)*")/);
  let offset = 0;
  return tokens.map((token, index) => {
    const position = offset;
    offset += token.length;
    return index % 2 === 1 && /^\s*:/.test(tokens[index + 1] ?? "") ? (
      <span className={styles.muted} key={position}>
        {token}
      </span>
    ) : (
      token
    );
  });
}

function commandContent(text: string) {
  return text.split(/(?<=\s)(--[\w-]+)/).map((part, index) =>
    index % 2 === 1 ? (
      <span className={styles.flag} key={index}>
        {part}
      </span>
    ) : (
      part.split(/(?<=[^/]\/)(?=[^/])/).map((piece, position) => (
        <Fragment key={`${String(index)}.${String(position)}`}>
          {position > 0 && <wbr />}
          {piece.split(/(\s+)/).map((token, tokenIndex) =>
            /^\s+$/.test(token) ? (
              token
            ) : (
              <span className={styles.commandSegment} key={tokenIndex}>
                {token}
              </span>
            ),
          )}
        </Fragment>
      ))
    ),
  );
}

export function CodeBlock({
  className,
  copiedAnnouncement,
  copiedLabel,
  copyAccessibleLabel,
  copyDisabled,
  copyLabel,
  copyPlacement,
  failedLabel,
  label,
  onCopyResult,
  render,
  text,
  variant,
  ...props
}: CodeBlockProps) {
  const t = useTranslations();
  const selection = useRef<HTMLElement>(null);
  const commandOverflow = useOverflowProps("inline");
  const below = variant === "prompt" && copyPlacement === "below";
  const corner = variant !== "prompt";
  const idleLabel =
    copyLabel ??
    (below ? t("ui.primitives.codeBlock.copy") : t(copyLabels[variant]));
  const copyProps = {
    text,
    type: "button" as const,
    disabled: copyDisabled,
    selectionRef: selection,
    copiedLabel,
    failedLabel,
    copiedAnnouncement,
    persistFailure: onCopyResult !== undefined,
    onResult: onCopyResult,
  };
  const copy = corner ? (
    <Tooltip type="label">
      <TooltipTrigger
        render={
          <CopyButton
            {...copyProps}
            className={styles.cornerCopy}
            iconOnly
            label={copyAccessibleLabel ?? idleLabel}
            size="sm"
          />
        }
      />
      <TooltipContent>{copyAccessibleLabel ?? idleLabel}</TooltipContent>
    </Tooltip>
  ) : (
    <CopyButton
      {...copyProps}
      aria-label={copyAccessibleLabel}
      className={below ? styles.belowCopy : undefined}
      label={idleLabel}
      size={below ? "touch" : "sm"}
      variant={below ? "primary" : "secondary"}
    />
  );
  const scroll = variant === "json";
  const content = (
    <>
      <div className={styles.surface}>
        {variant === "prompt" && !below && (
          <div className={styles.header}>
            <span>{label}</span>
            {copy}
          </div>
        )}
        <pre
          {...(variant === "command" ? commandOverflow : {})}
          className={styles.pre}
          dir="ltr"
          role={scroll ? "region" : undefined}
          aria-label={scroll ? label : undefined}
          tabIndex={
            scroll
              ? 0
              : variant === "command"
                ? commandOverflow.tabIndex
                : undefined
          }
        >
          <code>
            {/* A "!" command goes to a coding tool's own prompt, not a shell's. */}
            {variant === "command" && !text.startsWith("! ") && (
              <span className={styles.prompt} aria-hidden="true">
                {"$ "}
              </span>
            )}
            <span ref={selection}>
              {variant === "command"
                ? commandContent(text)
                : scroll
                  ? jsonContent(text)
                  : text}
            </span>
          </code>
        </pre>
        {corner && copy}
      </div>
      {below && copy}
    </>
  );

  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.block, className),
        "data-variant": variant,
        "data-copy-placement": below ? "below" : corner ? "corner" : "header",
        children: content,
      },
      props,
    ),
    render,
  );
}
