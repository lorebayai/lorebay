"use client";

import { useTranslations } from "#translator";
import { Check, CircleAlert, Copy } from "lucide-react";
import {
  useContext,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
  type RefObject,
} from "react";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import { Button, type ButtonProps } from "../button";
import { IconButton, type IconButtonProps } from "../icon-button";
import { VisuallyHidden } from "../visually-hidden";
import { ClipboardCompletion } from "./clipboard-completion";
import styles from "./copy-button.module.css";

export type CopyButtonState = "idle" | "copied" | "failed";
type CopyResult = Exclude<CopyButtonState, "idle">;

type CopyOptions = {
  text: string;
  label?: string;
  copiedLabel?: string;
  failedLabel?: string;
  /** Qualifies the idle action without overriding the visible result's name. */
  idleAccessibleLabel?: string;
  defaultState?: CopyButtonState;
  /** Selects this field or text region on failure and confirms a subsequent manual copy. */
  selectionRef?: RefObject<HTMLElement | null>;
  /** Keeps the failure visible until another copy when a persistent instruction accompanies it. */
  persistFailure?: boolean;
  copiedAnnouncement?: string;
  failureAnnouncement?: string;
  announce?: boolean;
  /** Reports the result and supplies the same clipboard operation for a retry action. */
  onResult?: (result: CopyResult, retry: () => void) => void;
};

export type CopyButtonProps = CopyOptions &
  (
    | (Omit<
        ButtonProps,
        | "children"
        | "successful"
        | "successLabel"
        | "loading"
        | "leadingIcon"
        | "trailingIcon"
      > & {
        iconOnly?: false;
        hideIcon?: boolean;
      })
    | (Omit<IconButtonProps, "children" | "icon" | "label" | "loading"> & {
        iconOnly: true;
        hideIcon?: never;
      })
  );

const copiedDuration = 2000;
const failedDuration = 4000;

function selectText(element: HTMLElement) {
  if (
    element instanceof HTMLInputElement ||
    element instanceof HTMLTextAreaElement
  ) {
    element.focus({ preventScroll: true });
    element.select();
  } else {
    element.ownerDocument.getSelection()?.selectAllChildren(element);
  }
}

function copiesPayload(
  event: ClipboardEvent,
  element: HTMLElement,
  text: string,
) {
  if (
    element instanceof HTMLInputElement ||
    element instanceof HTMLTextAreaElement
  ) {
    const { selectionStart, selectionEnd, value } = element;
    return (
      event.target === element &&
      selectionStart !== null &&
      selectionEnd !== null &&
      selectionStart !== selectionEnd &&
      value.slice(selectionStart, selectionEnd) === text
    );
  }
  const selection = element.ownerDocument.getSelection();
  return Boolean(
    selection?.anchorNode &&
    selection.focusNode &&
    !selection.isCollapsed &&
    element.contains(selection.anchorNode) &&
    element.contains(selection.focusNode) &&
    selection.toString() === text,
  );
}

export function CopyButton({
  text,
  label,
  copiedLabel,
  failedLabel,
  idleAccessibleLabel,
  defaultState = "idle",
  selectionRef,
  persistFailure = false,
  copiedAnnouncement,
  failureAnnouncement,
  announce = true,
  onResult,
  onClick,
  className,
  iconOnly,
  hideIcon,
  size,
  variant,
  ...props
}: CopyButtonProps) {
  const t = useTranslations();
  const idleText = label ?? t("ui.primitives.copyButton.copy");
  const copiedText = copiedLabel ?? t("ui.primitives.copyButton.copied");
  const failedText = failedLabel ?? t("ui.primitives.copyButton.failed");
  const onClipboardCompletion = useContext(ClipboardCompletion);
  const [state, setState] = useState(defaultState);
  const [feedback, setFeedback] = useState<{
    result: CopyResult;
    hasSelection: boolean;
  } | null>(null);
  const message =
    feedback === null
      ? ""
      : feedback.result === "copied"
        ? (copiedAnnouncement ?? t("ui.primitives.copyButton.copied"))
        : (failureAnnouncement ??
          t(
            feedback.hasSelection
              ? "ui.primitives.copyButton.failedSelect"
              : "ui.primitives.copyButton.failedAnnouncement",
          ));
  const currentState = useRef(defaultState);
  const reset = useRef<ReturnType<typeof setTimeout>>(undefined);
  const mounted = useRef(false);
  const pending = useRef(false);
  const currentCopy = useRef<() => void>(undefined);

  useLayoutEffect(() => {
    currentCopy.current = () => void copy();
    return () => {
      currentCopy.current = undefined;
    };
  });

  useLayoutEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      clearTimeout(reset.current);
    };
  }, []);

  function showResult(result: CopyResult) {
    clearTimeout(reset.current);
    currentState.current = result;
    setState(result);
    const hasSelection = Boolean(selectionRef?.current);
    setFeedback({ result, hasSelection });
    if (result === "copied" || !persistFailure) {
      reset.current = setTimeout(
        () => {
          currentState.current = "idle";
          setState("idle");
          setFeedback(null);
        },
        result === "copied" ? copiedDuration : failedDuration,
      );
    }
    onResult?.(result, () => currentCopy.current?.());
  }

  async function copy() {
    if (pending.current || props.disabled) return;
    pending.current = true;
    let result: CopyResult;
    try {
      await navigator.clipboard.writeText(text);
      result = "copied";
    } catch {
      result = "failed";
    } finally {
      pending.current = false;
    }
    onClipboardCompletion?.(result);
    if (!mounted.current) return;
    const selected = selectionRef?.current;
    if (result === "failed" && selected) selectText(selected);
    showResult(result);
  }

  const confirmManualCopy = useEffectEvent((event: ClipboardEvent) => {
    const selected = selectionRef?.current;
    if (
      currentState.current === "failed" &&
      selected &&
      copiesPayload(event, selected, text)
    ) {
      showResult("copied");
    }
  });

  useEffect(() => {
    if (!selectionRef) return;
    document.addEventListener("copy", confirmManualCopy);
    return () => {
      document.removeEventListener("copy", confirmManualCopy);
    };
  }, [selectionRef]);

  const handleClick: NonNullable<ButtonProps["onClick"]> = (event, details) => {
    const handled = onClick?.(event, details);
    if (!event.defaultPrevented) void copy();
    return handled;
  };
  const icon = (
    <span className={styles.icon} aria-hidden="true">
      <Icon icon={Copy} className={styles.copy} />
      <Icon icon={Check} className={styles.check} />
      <Icon icon={CircleAlert} className={styles.alert} />
    </span>
  );
  const shared = {
    className: cx(styles.button, className),
    "data-copy-state": state,
    onClick: handleClick,
  };

  let button;
  if (iconOnly) {
    button = (
      <IconButton
        {...props}
        {...shared}
        size={size}
        variant={variant}
        icon={Copy}
        label={idleText}
      >
        {icon}
      </IconButton>
    );
  } else {
    button = (
      <Button
        {...props}
        {...shared}
        aria-label={
          (state === "idle" ? idleAccessibleLabel : undefined) ??
          props["aria-label"]
        }
        size={size}
        variant={variant}
      >
        <span className={styles.content}>
          <span className={styles.labels}>
            <span data-label="idle" aria-hidden={state !== "idle"}>
              {!hideIcon && (
                <span className={styles.icon} aria-hidden="true">
                  <Icon icon={Copy} className={styles.copy} />
                </span>
              )}
              {idleText}
            </span>
            <span data-label="copied" aria-hidden={state !== "copied"}>
              {!hideIcon && (
                <span className={styles.icon} aria-hidden="true">
                  <Icon icon={Check} className={styles.check} />
                </span>
              )}
              {copiedText}
            </span>
            <span data-label="failed" aria-hidden={state !== "failed"}>
              {!hideIcon && (
                <span className={styles.icon} aria-hidden="true">
                  <Icon icon={CircleAlert} className={styles.alert} />
                </span>
              )}
              {failedText}
            </span>
          </span>
        </span>
      </Button>
    );
  }
  return (
    <>
      {button}
      {announce && <VisuallyHidden role="status">{message}</VisuallyHidden>}
    </>
  );
}
