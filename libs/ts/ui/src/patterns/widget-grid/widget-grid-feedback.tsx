import { useTranslations } from "#translator";
import { Undo2 } from "lucide-react";
import { useCallback, useContext, useEffect, useRef } from "react";
import { Icon } from "../../icon";
import {
  LongToastDuration,
  Toast,
  ToastAction,
  ToastTitle,
  type ToastRegionProps,
} from "../../primitives/toast";
import styles from "./widget-grid.module.css";

const feedbackDuration = 10_000;
const feedbackKind = "widget-grid-feedback";

export function useWidgetGridFeedback(
  toaster: NonNullable<ToastRegionProps["toaster"]>,
  undoLabel?: string,
) {
  const t = useTranslations();
  const longToastDuration = useContext(LongToastDuration);
  const label = undoLabel ?? t("ui.widgetPatterns.widgetGrid.undo");
  const toast = useRef<{ id: string; timer: number } | undefined>(undefined);
  const dismiss = useCallback(() => {
    const pending = toast.current;
    if (pending) toaster.dismiss(pending.id);
  }, [toaster]);
  useEffect(() => dismiss, [dismiss]);

  function notify(message: string, undo?: () => void) {
    toaster.dismiss();
    // Undo windows stay fixed at 10 s; ordinary feedback follows the setting.
    const duration = undo ? feedbackDuration : longToastDuration;
    const deadline = performance.now() + duration;
    const id = toaster(message, {
      // The Board's deadline keeps running while Undo has keyboard focus.
      duration: Infinity,
      data: feedbackKind,
      onDismiss: () => {
        const pending = toast.current;
        if (pending?.id !== id) return;
        window.clearTimeout(pending.timer);
        toast.current = undefined;
      },
      action: undo && {
        label,
        onAction: () => {
          if (toast.current?.id === id && performance.now() < deadline) undo();
        },
      },
    });
    toast.current = {
      id,
      timer: window.setTimeout(() => {
        toaster.dismiss(id);
      }, duration),
    };
  }

  return { dismiss, notify };
}

export const renderWidgetGridFeedback: NonNullable<
  ToastRegionProps["children"]
> = (notification) =>
  notification.data === feedbackKind ? (
    <Toast className={styles.boardToast} data-board-toast-center="">
      <ToastTitle className={styles.feedbackTitle} />
      {notification.action && (
        <ToastAction>
          <span className={styles.toastUndo}>
            <Icon icon={Undo2} />
            {notification.action.label}
          </span>
        </ToastAction>
      )}
    </Toast>
  ) : null;
