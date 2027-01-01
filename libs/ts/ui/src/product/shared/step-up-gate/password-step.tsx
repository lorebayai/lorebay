"use client";

import { useTranslations } from "#translator";
import { useId, type ReactNode } from "react";
import { Button } from "../../../primitives/button";
import { Field, FieldLabel } from "../../../primitives/field";
import { Link } from "../../../primitives/link";
import { Notice } from "../../../primitives/notice";
import {
  PasswordInput,
  PasswordInputControl,
  PasswordInputToggle,
} from "../../../primitives/password-input";
import { QuestionActions } from "../waiting-card/question-sheet";
import styles from "./step-up-gate.module.css";

export interface PasswordStepProps {
  value: string;
  onValueChange: (value: string) => void;
  onSubmit: () => void;
  onBack: () => void;
  confirmLabel: string;
  blockedLabel?: string;
  loadingLabel: string;
  variant?: "primary" | "danger";
  recoveryHref?: string;
  /** Supply only if this person can verify with Google. */
  googleHref?: string;
  frequencyNote?: ReactNode;
  error?: string;
  disabled?: boolean;
  loading?: boolean;
}

export function PasswordStep({
  value,
  onValueChange,
  onSubmit,
  onBack,
  confirmLabel,
  blockedLabel,
  loadingLabel,
  variant = "primary",
  recoveryHref,
  googleHref,
  frequencyNote,
  error,
  disabled,
  loading,
}: PasswordStepProps) {
  const t = useTranslations();
  const errorId = useId();
  const hasPassword = value.length > 0;
  const canSubmit = hasPassword && !disabled && !loading;
  const disabledLabel =
    blockedLabel ??
    (hasPassword ? confirmLabel : t("ui.shared.passwordStep.blocked"));
  return (
    <form
      className={styles.passwordStep}
      noValidate
      onSubmit={(event) => {
        event.preventDefault();
        if (canSubmit) onSubmit();
      }}
    >
      <Field name="password" invalid={Boolean(error)}>
        <div className={styles.passwordLinks}>
          <FieldLabel>{t("ui.shared.passwordStep.label")}</FieldLabel>
          {recoveryHref && (
            <Link variant="place" href={recoveryHref}>
              {t("ui.shared.passwordStep.forgot")}
            </Link>
          )}
        </div>
        <PasswordInput
          size="answer"
          value={value}
          onValueChange={onValueChange}
          autoComplete="current-password"
          readOnly={loading}
        >
          <PasswordInputControl
            aria-describedby={error ? errorId : undefined}
            onKeyDown={(event) => {
              if (
                event.key === "Enter" &&
                (!canSubmit || event.nativeEvent.isComposing)
              ) {
                event.preventDefault();
              }
            }}
          />
          <PasswordInputToggle />
        </PasswordInput>
        {(googleHref || frequencyNote != null) && (
          <div className={styles.passwordLinks}>
            {googleHref && (
              <Link variant="place" href={googleHref}>
                {t("ui.shared.passwordStep.google")}
              </Link>
            )}
            {frequencyNote != null && (
              <span className={styles.passwordFrequency}>{frequencyNote}</span>
            )}
          </div>
        )}
      </Field>
      <div className={styles.passwordActions}>
        {error && (
          <Notice id={errorId} role="alert" tone="danger">
            {error}
          </Notice>
        )}
        <QuestionActions>
          <Button
            type="button"
            size="answer"
            disabled={loading}
            onClick={onBack}
          >
            {t("ui.shared.passwordStep.back")}
          </Button>
          <Button
            type="submit"
            size="answer"
            variant={variant}
            disabled={!canSubmit}
            focusableWhenDisabled
            loading={loading}
            loadingLabel={loadingLabel}
          >
            {canSubmit || loading ? confirmLabel : disabledLabel}
          </Button>
        </QuestionActions>
      </div>
    </form>
  );
}
