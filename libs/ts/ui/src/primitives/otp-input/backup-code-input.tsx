"use client";

import { useTranslations } from "#translator";
import {
  useEffect,
  useId,
  useRef,
  useState,
  type ChangeEvent,
  type SubmitEvent,
} from "react";
import { cx } from "../../styles/cx";
import { Button } from "../button";
import { Input, type InputProps } from "../input";
import { VerificationStatus, type OtpInputStatus } from "./otp-input";
import styles from "./otp-input.module.css";

export type BackupCodeInputProps = Pick<
  InputProps,
  | "id"
  | "name"
  | "autoFocus"
  | "aria-label"
  | "aria-labelledby"
  | "aria-describedby"
> & {
  className?: string;
  disabled?: boolean;
  status?: OtpInputStatus;
  message?: string;
  incompleteMessage?: string;
  verifyLabel?: string;
  placeholder?: string;
  /** A backup code may be passed with or without the display dash. */
  defaultValue?: string;
  onValueChange?: (code: string) => void;
  /** Receives the eight-character code formatted as four characters on each side of a dash. */
  onVerify: (code: string) => void;
};

const cleanCode = (code: string) =>
  code.replace(/[^0-9a-z]/gi, "").toLowerCase();
const formatCode = (code: string) =>
  code.length > 4 ? `${code.slice(0, 4)}-${code.slice(4, 8)}` : code;
const backupMessage = {
  wrong: "ui.compositions.backupCodeInput.wrong",
  done: "ui.compositions.backupCodeInput.done",
} as const;

export function BackupCodeInput({
  className,
  disabled,
  status = "idle",
  message,
  incompleteMessage,
  verifyLabel,
  placeholder = "XXXX-XXXX",
  defaultValue = "",
  onValueChange,
  onVerify,
  "aria-describedby": describedBy,
  ...props
}: BackupCodeInputProps) {
  const t = useTranslations();
  const feedbackMessage =
    message ??
    (status === "wrong" || status === "done"
      ? t(backupMessage[status])
      : undefined);
  const incompleteText =
    incompleteMessage ?? t("ui.compositions.backupCodeInput.incomplete");
  const verifyText = verifyLabel ?? t("ui.compositions.backupCodeInput.verify");
  const [code, setCode] = useState(() => formatCode(cleanCode(defaultValue)));
  const [incomplete, setIncomplete] = useState(false);
  const field = useRef<HTMLInputElement>(null);
  const statusId = useId();
  const feedbackStatus = status === "idle" && incomplete ? "wrong" : status;
  const unavailable = disabled || status === "locked";
  const readOnly = status === "verifying" || status === "done";

  useEffect(() => {
    if (status === "wrong" && field.current?.matches(":focus")) {
      field.current.select();
    }
  }, [status]);

  function update(input: HTMLInputElement, raw: string, caret: number) {
    const next = formatCode(raw);
    if (input.value !== next) input.value = next;
    if (input.selectionStart !== caret || input.selectionEnd !== caret) {
      input.setSelectionRange(caret, caret);
    }
    setCode(next);
    setIncomplete(false);
    if (next !== code) onValueChange?.(next);
  }

  function change(event: ChangeEvent<HTMLInputElement>) {
    const input = event.currentTarget;
    const raw = cleanCode(input.value);
    const before = cleanCode(
      input.value.slice(0, input.selectionStart ?? input.value.length),
    ).length;
    const native = event.nativeEvent;
    // The display dash should not consume a deletion on hardware or software keyboards.
    if (
      native instanceof InputEvent &&
      code[4] === "-" &&
      input.value === raw &&
      raw === cleanCode(code) &&
      before === 4
    ) {
      if (native.inputType === "deleteContentBackward") {
        update(input, raw.slice(0, 3) + raw.slice(4), 3);
        return;
      }
      if (native.inputType === "deleteContentForward") {
        update(input, raw.slice(0, 4) + raw.slice(5), 4);
        return;
      }
    }
    update(input, raw, before > 4 ? before + 1 : before);
  }

  function verify(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    if (readOnly || unavailable) return;

    field.current?.focus({ preventScroll: true });
    if (code.length !== 9) {
      setIncomplete(true);
      return;
    }

    onVerify(code);
  }

  return (
    <form
      noValidate
      className={cx(styles.frame, className)}
      data-variant="backup"
      data-status={feedbackStatus}
      onSubmit={verify}
    >
      <div className={styles.backupRow}>
        <Input
          dir="ltr"
          {...props}
          ref={field}
          value={code}
          onChange={change}
          className={styles.backupField}
          autoComplete="one-time-code"
          autoCapitalize="none"
          autoCorrect="off"
          spellCheck={false}
          enterKeyHint="go"
          placeholder={placeholder}
          disabled={unavailable}
          readOnly={readOnly}
          aria-invalid={feedbackStatus === "wrong" || undefined}
          aria-describedby={
            describedBy ? `${describedBy} ${statusId}` : statusId
          }
        />
        <Button
          variant="primary"
          type="submit"
          disabled={unavailable || readOnly}
        >
          {verifyText}
        </Button>
      </div>
      <VerificationStatus
        id={statusId}
        status={feedbackStatus}
        message={incomplete ? incompleteText : feedbackMessage}
      />
    </form>
  );
}
