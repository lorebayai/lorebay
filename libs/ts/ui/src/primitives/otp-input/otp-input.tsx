"use client";

import { useTranslations } from "#translator";
import {
  OTPInput as UiOtpInput,
  OTPInputGroup as UiOtpInputGroup,
  OTPInputSeparator as UiOtpInputSeparator,
  OTPInputSlot as UiOtpInputSlot,
} from "@ui-sdk/react/otp-input";
import { CircleAlert, CircleCheck, Clock } from "lucide-react";
import {
  useEffect,
  useId,
  useRef,
  useState,
  type ComponentProps,
  type CSSProperties,
} from "react";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import { Spinner } from "../spinner";
import styles from "./otp-input.module.css";

export type OtpInputStatus = "idle" | "verifying" | "wrong" | "locked" | "done";

export type OtpInputProps = Omit<
  ComponentProps<typeof UiOtpInput>,
  "children" | "className" | "inputMode" | "maxLength" | "pattern"
> & {
  className?: string;
  size?: "default" | "phone";
  variant?: "setup";
  status?: OtpInputStatus;
  /** Overrides the feedback for the current verification status. */
  message?: string;
  /** Omits the inline status line when feedback is rendered elsewhere. */
  hideFeedback?: boolean;
};

const slotGroups = [
  [0, 1, 2],
  [3, 4, 5],
] as const;
const defaultMessage = {
  verifying: "ui.primitives.otpInput.verifying",
  wrong: "ui.primitives.otpInput.wrong",
  locked: "ui.primitives.otpInput.locked",
  done: "ui.primitives.otpInput.done",
} as const;

export function VerificationStatus({
  id,
  status,
  message,
}: {
  id: string;
  status: OtpInputStatus;
  message?: string;
}) {
  const t = useTranslations();
  const indicator = {
    verifying: <Spinner className={styles.spinner} />,
    wrong: <Icon icon={CircleAlert} />,
    locked: <Icon icon={Clock} />,
    done: <Icon icon={CircleCheck} />,
  };

  return (
    <p className={styles.feedback} id={id} role="status" data-status={status}>
      {status !== "idle" && (
        <>
          {indicator[status]}
          <span>{message ?? t(defaultMessage[status])}</span>
        </>
      )}
    </p>
  );
}

export function OtpInput({
  className,
  size = "default",
  variant,
  status = "idle",
  message,
  hideFeedback = false,
  disabled,
  readOnly,
  "aria-describedby": describedBy,
  "aria-invalid": invalid,
  onValueChange,
  ...props
}: OtpInputProps) {
  const statusId = useId();
  const inputFrame = useRef<HTMLDivElement>(null);
  const previous = useRef(props.defaultValue ?? "");
  const rippleId = useRef(0);
  const [ripple, setRipple] = useState<{ id: number; from: number } | null>(
    null,
  );

  useEffect(() => {
    if (variant === "setup" || status !== "wrong") return;

    const input = inputFrame.current?.querySelector("input");
    if (input && input.matches(":focus") && input.value.length === 6) {
      input.setSelectionRange(5, 6);
    }
  }, [status, variant]);

  const change: NonNullable<OtpInputProps["onValueChange"]> = (
    next,
    details,
  ) => {
    onValueChange?.(next, details);
    if (details.canceled) return;

    const last = props.value ?? previous.current;
    previous.current = next;
    const event = details.event;
    const pasted =
      event instanceof ClipboardEvent
        ? event.clipboardData?.getData("text/plain")
        : undefined;
    const inserted =
      pasted ?? (event instanceof InputEvent ? event.data : undefined);
    const replaced =
      event instanceof InputEvent &&
      event.inputType === "insertReplacementText";
    const fullFill =
      replaced || (inserted?.replace(/\D/g, "").length ?? 0) >= 6;
    const isBatch =
      details.reason === "paste" ||
      ((details.reason === "input-change" || details.reason === "imperative") &&
        (fullFill ||
          Math.abs(next.length - last.length) > 1 ||
          (inserted?.length ?? 0) > 1));
    const firstChange = Array.from(next).findIndex(
      (digit, index) => digit !== last[index],
    );
    setRipple(
      isBatch && firstChange >= 0
        ? { id: ++rippleId.current, from: fullFill ? 0 : firstChange }
        : null,
    );
  };

  return (
    <div className={styles.frame} ref={inputFrame}>
      <UiOtpInput
        dir="ltr"
        {...props}
        maxLength={6}
        pattern="digits"
        className={cx(styles.boxes, className)}
        data-size={size}
        data-variant={variant}
        data-status={status}
        disabled={disabled || status === "locked"}
        readOnly={readOnly || status === "verifying" || status === "done"}
        aria-describedby={
          hideFeedback
            ? describedBy
            : describedBy
              ? `${describedBy} ${statusId}`
              : statusId
        }
        aria-invalid={status === "wrong" || invalid}
        onValueChange={change}
      >
        {(variant === "setup" ? [[0, 1, 2, 3, 4, 5]] : slotGroups).map(
          (group) => (
            <UiOtpInputGroup className={styles.group} key={group[0]}>
              {group.map((index) => (
                <UiOtpInputSlot
                  className={styles.cell}
                  key={index}
                  index={index}
                >
                  {({ char }) => {
                    if (!char) return null;

                    const animate =
                      variant !== "setup" && ripple && index >= ripple.from;
                    return (
                      <span
                        key={animate ? ripple.id : 0}
                        className={animate ? styles.land : undefined}
                        style={
                          animate
                            ? ({
                                "--otp-input-slot-offset": index - ripple.from,
                              } as CSSProperties)
                            : undefined
                        }
                      >
                        {char}
                      </span>
                    );
                  }}
                </UiOtpInputSlot>
              ))}
            </UiOtpInputGroup>
          ),
        )}
        {variant !== "setup" && (
          <UiOtpInputSeparator className={styles.separator} />
        )}
      </UiOtpInput>
      {!hideFeedback && (
        <VerificationStatus id={statusId} status={status} message={message} />
      )}
    </div>
  );
}
