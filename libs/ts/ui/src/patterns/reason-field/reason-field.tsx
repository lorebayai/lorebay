"use client";

import { Textarea } from "@ui-sdk/react/textarea";
import { Toggle } from "@ui-sdk/react/toggle";
import { useId, useRef } from "react";
import { useTranslations } from "#translator";
import { useScalarLimit } from "../../primitives/input/use-scalar-limit";
import { cx } from "../../styles/cx";
import styles from "./reason-field.module.css";

export interface ReasonFieldOption {
  id: string;
  label: string;
  /** Omit the preset value to offer a choice such as Other that invites writing. */
  value?: string;
}

export interface ReasonFieldValue {
  selectedId: string | null;
  text: string;
}

export interface ReasonFieldResolution {
  /** A pressed option counts even when it has no preset text. */
  filled: boolean;
  value: string;
}

export interface ReasonFieldProps {
  "aria-describedby"?: string;
  className?: string;
  variant?: "optional" | "required";
  size?: "default" | "phone";
  label: string;
  /** Marks the optional variant's label. */
  optionalLabel?: string;
  options: readonly ReasonFieldOption[];
  placeholder?: string;
  /** False offers the choices alone, for a reason the record keeps without words. */
  written?: boolean;
  hint?: string;
  maxLength?: number;
  disabled?: boolean;
  readOnly?: boolean;
  value: ReasonFieldValue;
  onValueChange: (
    value: ReasonFieldValue,
    resolution: ReasonFieldResolution,
    cancel?: () => void,
  ) => void;
}

/** Resolve the reason for both initial host state and subsequent user edits. */
export function resolveReasonField(
  { selectedId, text }: ReasonFieldValue,
  options: readonly ReasonFieldOption[],
): ReasonFieldResolution {
  const selected = options.find((option) => option.id === selectedId);
  const written = text.trim();
  return {
    filled: Boolean(selected || written),
    value: written || selected?.value || "",
  };
}

export function ReasonField({
  "aria-describedby": description,
  className,
  variant = "optional",
  size = "default",
  label,
  optionalLabel,
  options,
  placeholder,
  written = true,
  hint,
  maxLength,
  disabled,
  readOnly,
  value,
  onValueChange,
}: ReasonFieldProps) {
  const t = useTranslations();
  const labelId = useId();
  const hintId = useId();
  const textarea = useRef<HTMLTextAreaElement>(null);

  function change(next: ReasonFieldValue, cancel?: () => void) {
    onValueChange(next, resolveReasonField(next, options), cancel);
  }

  const { composition, limitChange } = useScalarLimit(
    value.text,
    maxLength,
    (text) => {
      change({ ...value, text });
    },
  );

  return (
    <div
      className={cx(styles.field, className)}
      data-variant={variant}
      data-size={size}
    >
      <p className={styles.label} id={labelId}>
        {label}
        {variant === "optional" ? (
          <>
            {" "}
            <span className={styles.optional}>
              {optionalLabel ?? t("ui.patterns.reasonField.optional")}
            </span>
          </>
        ) : null}
      </p>
      {options.length > 0 ? (
        <div className={styles.chips} role="group" aria-labelledby={labelId}>
          {options.map((option) => (
            <Toggle
              className={styles.chip}
              key={option.id}
              disabled={disabled || readOnly}
              pressed={value.selectedId === option.id}
              onPressedChange={(pressed, { event }) => {
                change({ ...value, selectedId: pressed ? option.id : null });
                if (
                  pressed &&
                  !option.value &&
                  event instanceof MouseEvent &&
                  event.detail > 0
                ) {
                  textarea.current?.focus();
                }
              }}
            >
              {option.label}
            </Toggle>
          ))}
        </div>
      ) : null}
      {written ? (
        <Textarea
          className={styles.textarea}
          ref={textarea}
          dir="auto"
          rows={3}
          {...composition}
          disabled={disabled}
          readOnly={readOnly}
          placeholder={placeholder}
          aria-labelledby={labelId}
          aria-describedby={
            hint && description
              ? `${hintId} ${description}`
              : hint
                ? hintId
                : description
          }
          value={value.text}
          onValueChange={(text, details) => {
            change({ ...value, text: limitChange(text) }, () => {
              details.cancel();
            });
          }}
        />
      ) : null}
      {hint ? (
        <p className={styles.hint} id={hintId}>
          {hint}
        </p>
      ) : null}
    </div>
  );
}
