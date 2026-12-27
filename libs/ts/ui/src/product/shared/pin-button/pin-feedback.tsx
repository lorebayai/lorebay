"use client";

import { useTranslations } from "#translator";
import {
  createContext,
  useContext,
  useEffect,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
  type RefObject,
} from "react";
import {
  createToaster,
  LongToastDuration,
  Toast,
  ToastAction,
  ToastRegion,
  ToastTitle,
} from "../../../primitives/toast";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import styles from "./pin-button.module.css";

// eslint-disable-next-line @typescript-eslint/no-invalid-void-type -- Existing host callbacks return void and only false signals refusal.
export type PinMutationResult = false | void;

type UndoFocus = {
  keyboard: boolean;
  onDismiss: (focusInsideToast: boolean) => void;
};

interface PinFeedback {
  restoredPin: RefObject<string | undefined>;
  announce: (message: ReactNode) => void;
  unpinned: (
    key: string,
    message: ReactNode,
    restore: () => PinMutationResult,
    focus?: UndoFocus,
  ) => void;
  pinned: (key: string, message: ReactNode) => void;
}

const FeedbackContext = createContext<PinFeedback | null>(null);

export function usePinFeedback() {
  return useContext(FeedbackContext);
}

export interface PinUndoRegionProps {
  children: ReactNode;
}

/** Place once around the pin controls that share an Undo notice. */
export function PinUndoRegion({ children }: PinUndoRegionProps) {
  const t = useTranslations();
  const longToastDuration = useContext(LongToastDuration);
  const [toaster] = useState(() =>
    createToaster({ duration: longToastDuration }),
  );
  const [announcement, setAnnouncement] = useState<{
    text: ReactNode;
    version: number;
  }>({ text: "", version: 0 });
  const toastRef = useRef<HTMLLIElement>(null);
  const focusUndo = useRef(false);
  const restoredPin = useRef<string | undefined>(undefined);
  const current = useRef<{ key: string; id: string } | null>(null);

  useEffect(() => {
    return () => {
      toaster.dismiss();
    };
  }, [toaster]);

  function announce(text: ReactNode) {
    setAnnouncement(({ version }) => ({ text, version: version + 1 }));
  }

  function unpinned(
    key: string,
    message: ReactNode,
    restore: () => PinMutationResult,
    focus?: UndoFocus,
  ) {
    toaster.dismiss();
    restoredPin.current = undefined;
    focusUndo.current = Boolean(focus?.keyboard);
    const id = toaster(message, {
      action: {
        label: "",
        dismiss: false,
        onAction: () => {
          if (current.current?.id !== id) return;
          if (restore() !== false) toaster.dismiss(id);
        },
      },
      onDismiss: () => {
        if (current.current?.id !== id) return;
        current.current = null;
        focus?.onDismiss(
          Boolean(toastRef.current?.contains(document.activeElement)),
        );
      },
    });
    current.current = { key, id };
  }

  function pinned(key: string, message: ReactNode) {
    if (current.current?.key === key) toaster.dismiss(current.current.id);
    announce(message);
  }

  return (
    <FeedbackContext.Provider
      value={{ announce, unpinned, pinned, restoredPin }}
    >
      {children}
      <VisuallyHidden aria-live="polite">
        <span key={announcement.version}>{announcement.text}</span>
      </VisuallyHidden>
      <ToastRegion
        aria-label={t("ui.shared.pinFeedback.notifications")}
        className={styles.undoRegion}
        maxVisible={1}
        toaster={toaster}
      >
        {() => (
          <Toast ref={toastRef}>
            <ToastTitle />
            <ToastAction
              ref={(button) => {
                if (button && focusUndo.current) {
                  focusUndo.current = false;
                  button.focus({ preventScroll: true });
                }
              }}
            >
              {t("ui.shared.pinFeedback.undo")}
            </ToastAction>
            <UndoTimer durationMs={longToastDuration} />
          </Toast>
        )}
      </ToastRegion>
    </FeedbackContext.Provider>
  );
}

function UndoTimer({ durationMs }: { durationMs: number }) {
  const [pagePaused, setPagePaused] = useState(false);

  useEffect(() => {
    let windowFocused = document.hasFocus();
    function update() {
      setPagePaused(document.hidden || !windowFocused);
    }
    function focus() {
      windowFocused = true;
      update();
    }
    function blur() {
      if (document.activeElement?.tagName === "IFRAME") return;
      windowFocused = false;
      update();
    }

    update();
    window.addEventListener("focus", focus);
    window.addEventListener("blur", blur);
    document.addEventListener("visibilitychange", update);
    return () => {
      window.removeEventListener("focus", focus);
      window.removeEventListener("blur", blur);
      document.removeEventListener("visibilitychange", update);
    };
  }, []);

  return (
    <span
      className={styles.timer}
      style={
        { "--duration-pin-undo": `${String(durationMs)}ms` } as CSSProperties
      }
      data-page-paused={pagePaused ? "" : undefined}
      aria-hidden="true"
    />
  );
}
