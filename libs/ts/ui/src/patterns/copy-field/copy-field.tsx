"use client";

import { useId, useRef, type ReactNode } from "react";
import { useTranslations } from "#translator";
import { useFormats } from "../../format";
import { CopyButton, type CopyButtonState } from "../../primitives/copy-button";
import { Input } from "../../primitives/input";
import { cx } from "../../styles/cx";
import { useOverflowProps } from "../../styles/overflow";
import styles from "./copy-field.module.css";

type SharedCopyFieldProps = {
  value: string;
  className?: string;
  disabled?: boolean;
  defaultState?: CopyButtonState;
  /** Shown when copying fails, asking the person to copy by hand. */
  copyFailedLabel?: string;
};

export type CopyFieldProps = SharedCopyFieldProps &
  (
    | {
        variant?: "field";
        label: string;
        copyLabel?: string;
        /** Summarizes a long value with an ellipsis while the field is unfocused. */
        truncate?: "middle";
        layout?: "auto" | "stacked";
        description?: ReactNode;
      }
    | {
        variant: "prompt";
        label: string;
        copyLabel?: string;
      }
    | {
        variant: "fact";
        copyLabel: string;
        mono?: boolean;
      }
    | {
        /** A labeled value and a visible copy action inside a description list. */
        variant: "well";
        label: string;
        copyLabel?: string;
        mono?: boolean;
        primary?: boolean;
      }
  );

const headLength = 18;
const tailLength = 6;
const graphemeSegmenter = new Intl.Segmenter(undefined, {
  granularity: "grapheme",
});

export function CopyField(props: CopyFieldProps) {
  const t = useTranslations();
  const { locale } = useFormats();
  const id = useId();
  const descriptionId = useId();
  const field = useRef<HTMLInputElement>(null);
  const prompt = useRef<HTMLPreElement>(null);
  const fact = useRef<HTMLSpanElement>(null);
  const { ref: measureWell, ...wellOverflow } = useOverflowProps("inline");
  const { value, className, disabled, defaultState, copyFailedLabel } = props;
  const copy = {
    text: value,
    label: props.copyLabel,
    failedLabel: copyFailedLabel ?? t("ui.compositions.copyField.copyFailed"),
    defaultState,
    disabled,
  };

  if (props.variant === "fact") {
    return (
      <span className={cx(styles.fact, className)} data-variant="fact">
        <span
          ref={fact}
          dir="auto"
          className={cx(styles.factValue, props.mono && styles.mono)}
        >
          {value}
        </span>
        <CopyButton
          {...copy}
          iconOnly
          label={props.copyLabel}
          size="sm"
          selectionRef={fact}
          className={styles.factButton}
        />
      </span>
    );
  }

  if (props.variant === "well") {
    return (
      <div className={cx(styles.well, className)} data-variant="well">
        <dt>{props.label}</dt>
        <dd>
          <span
            ref={(element) => {
              fact.current = element;
              measureWell(element);
            }}
            dir="auto"
            className={cx(props.mono && styles.mono)}
            {...wellOverflow}
          >
            {value}
          </span>
          <CopyButton
            {...copy}
            idleAccessibleLabel={
              props.copyLabel ??
              t("ui.compositions.copyField.copyItem", {
                label: locale.startsWith("en")
                  ? props.label.toLowerCase()
                  : props.label,
              })
            }
            copiedAnnouncement={t("ui.compositions.copyField.copied", {
              label: props.label,
            })}
            size="lg"
            variant={props.primary ? "primary" : "secondary"}
            selectionRef={fact}
            className={styles.wellButton}
          />
        </dd>
      </div>
    );
  }

  if (props.variant === "prompt") {
    return (
      <div className={cx(styles.field, className)} data-variant="prompt">
        <span id={id} className={styles.label}>
          {props.label}
        </span>
        <pre
          ref={prompt}
          dir="auto"
          className={styles.prompt}
          aria-labelledby={id}
        >
          {value}
        </pre>
        <CopyButton
          {...copy}
          variant="primary"
          selectionRef={prompt}
          className={styles.fieldButton}
        />
      </div>
    );
  }

  const segments =
    props.truncate === "middle"
      ? Array.from(graphemeSegmenter.segment(value), ({ segment }) => segment)
      : undefined;
  const shorten =
    segments !== undefined && segments.length > headLength + tailLength + 1;
  const shortened = shorten
    ? `${segments.slice(0, headLength).join("")}…${segments.slice(-tailLength).join("")}`
    : undefined;

  return (
    <div
      className={cx(styles.field, className)}
      data-variant="field"
      data-layout={props.layout}
    >
      <label className={styles.label} htmlFor={id}>
        {props.label}
      </label>
      <div className={styles.row}>
        <div className={styles.value}>
          <Input
            id={id}
            ref={field}
            dir="auto"
            className={styles.input}
            value={value}
            title={shortened ? value : undefined}
            aria-describedby={props.description ? descriptionId : undefined}
            readOnly
            spellCheck={false}
          />
          {shortened && (
            <span className={styles.shortened} dir="auto" aria-hidden="true">
              {shortened}
            </span>
          )}
        </div>
        <CopyButton
          {...copy}
          variant="secondary"
          selectionRef={field}
          className={styles.fieldButton}
        />
      </div>
      {props.description && <div id={descriptionId}>{props.description}</div>}
    </div>
  );
}
