"use client";

import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import type { PinnedProps, UnavailablePin } from "@lorebay/ui/pinned";
import {
  createToaster,
  Toast,
  ToastAction,
  ToastRegion,
  ToastTitle,
} from "@lorebay/ui/toast";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import {
  createContext,
  useContext,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import css from "./pin-undo.module.css";

type RemovePin = NonNullable<PinnedProps["onUnpin"]>;
type Restore = Extract<ReturnType<RemovePin>, () => unknown>;
type LiveText = string | ((t: Translate) => string);
type UndoNotice = {
  key: string;
  message: LiveText;
  unpinnedTitle?: string;
  restoredMessage: LiveText;
  restoredTitle?: string;
  restore: Restore;
  focusUndo?: boolean;
  onDismiss?: (focusInsideToast: boolean) => void;
};
type Announcement =
  | { kind: "raw"; text: LiveText; revision: number }
  | { kind: "pinned"; title: string; revision: number };
type ToastEntry = { text: LiveText };
type PendingUndo = { id: string; key: string; settle: () => void };

function resolveLiveText(text: LiveText, t: Translate): string {
  return typeof text === "function" ? text(t) : text;
}

export type PinUndoFeedback = {
  actionOrigin: () => HTMLElement | null;
  withActionOrigin: <T>(element: HTMLElement | null, action: () => T) => T;
  pinned: (key: string, message: LiveText) => void;
  unpinned: (notice: UndoNotice) => void;
  removeHomePin: (
    pin: UnavailablePin,
    removePin: RemovePin,
    source: HTMLElement,
    keyboard: boolean,
  ) => void;
  focusHomePin: (id: string, element: HTMLElement | null) => void;
};

const PinUndoContext = createContext<PinUndoFeedback | undefined>(undefined);

function UndoTimer() {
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
      className={css.timer}
      data-page-paused={pagePaused || undefined}
      aria-hidden="true"
    />
  );
}

export function usePinUndoFeedback() {
  return useContext(PinUndoContext);
}

export function usePinUndoOrigin(trigger: { current: HTMLElement | null }) {
  const feedback = usePinUndoFeedback();
  return <T,>(action: () => T) =>
    feedback ? feedback.withActionOrigin(trigger.current, action) : action();
}

export function PinUndoScope({ children }: { children: ReactNode }) {
  const feedback = usePinUndoFeedback();
  return feedback ? children : <AppPinUndoRegion>{children}</AppPinUndoRegion>;
}

export function AppPinUndoRegion({ children }: { children: ReactNode }) {
  const t = useTranslations();
  const [toaster] = useState(() => createToaster({ duration: 10_000 }));
  const [announcement, setAnnouncement] = useState<Announcement>({
    kind: "raw",
    text: "",
    revision: 0,
  });
  const [toastEntries, setToastEntries] = useState<Record<string, ToastEntry>>(
    {},
  );
  const toast = useRef<HTMLLIElement>(null);
  const focusUndo = useRef(false);
  const current = useRef<PendingUndo>(undefined);
  const actionOrigin = useRef<HTMLElement | null>(null);
  const restoreFocus = useRef<{ id: string; surface?: HTMLElement }>(undefined);

  useEffect(
    () => () => {
      try {
        current.current?.settle();
      } finally {
        toaster.dismiss();
      }
    },
    [toaster],
  );

  function announce(text: LiveText) {
    setAnnouncement(({ revision }) => ({
      kind: "raw",
      text,
      revision: revision + 1,
    }));
  }

  function announcePinned(title: string) {
    setAnnouncement(({ revision }) => ({
      kind: "pinned",
      title,
      revision: revision + 1,
    }));
  }

  function withActionOrigin<T>(element: HTMLElement | null, action: () => T) {
    const previous = actionOrigin.current;
    actionOrigin.current = element;
    try {
      return action();
    } finally {
      actionOrigin.current = previous;
    }
  }

  function pinned(key: string, message: LiveText) {
    const pending = current.current;
    if (pending?.key === key) {
      try {
        pending.settle();
      } finally {
        toaster.dismiss(pending.id);
      }
    }
    announce(message);
  }

  function unpinned(notice: UndoNotice) {
    const previous = current.current;
    if (previous) {
      try {
        previous.settle();
      } finally {
        toaster.dismiss(previous.id);
      }
    }
    focusUndo.current = Boolean(notice.focusUndo);
    let restoring = false;
    let restored = false;
    let dismissed = false;
    let settled = false;
    function settle() {
      dismissed = true;
      if (restoring || settled) return;
      settled = true;
      if (current.current?.id === id) current.current = undefined;
      if (!restored) {
        try {
          notice.onDismiss?.(
            Boolean(toast.current?.contains(document.activeElement)),
          );
        } catch {
          // A dismissal callback cannot prevent the next Undo from opening.
        }
      }
    }

    const id = toaster(resolveLiveText(notice.message, t), {
      action: {
        label: t("web.shell.pinUndo.undo"),
        dismiss: false,
        onAction: () => {
          if (current.current?.id !== id || restoring || dismissed) return;
          restoring = true;
          try {
            restored = notice.restore() !== false;
          } catch {
            dismissed = true;
          } finally {
            restoring = false;
            if (restored || dismissed) {
              try {
                settle();
              } finally {
                toaster.dismiss(id);
              }
            }
          }
          if (restored) {
            if (notice.restoredTitle !== undefined)
              announcePinned(notice.restoredTitle);
            else announce(notice.restoredMessage);
          }
        },
      },
      onDismiss: settle,
    });
    setToastEntries((entries) => {
      const next: Record<string, ToastEntry> = {
        ...entries,
        [id]: {
          text:
            notice.unpinnedTitle !== undefined
              ? (currentT) =>
                  currentT("web.shell.pinUndo.unpinned", {
                    title: notice.unpinnedTitle ?? "",
                  })
              : notice.message,
        },
      };
      const kept = Object.entries(next);
      if (kept.length <= 4) return next;
      return Object.fromEntries(kept.slice(-4));
    });
    current.current = { id, key: notice.key, settle };
  }

  function focusHomePin(id: string, element: HTMLElement | null) {
    const target = restoreFocus.current;
    const row = element?.closest("button");
    if (target?.id !== id || !row) return;
    if (target.surface?.isConnected && !target.surface.contains(row)) return;
    requestAnimationFrame(() => {
      if (restoreFocus.current !== target || !row.isConnected) return;
      row.focus({ preventScroll: true });
      if (row.ownerDocument.activeElement === row)
        restoreFocus.current = undefined;
    });
  }

  const removeHomePin: PinUndoFeedback["removeHomePin"] = (
    pin,
    removePin,
    source,
    keyboard,
  ) => {
    const undo = removePin(pin);
    if (!undo) return;
    const dialog = source.closest<HTMLElement>('[role="dialog"]');
    const surface =
      dialog ??
      source.closest<HTMLElement>('[data-kind="pinned"]') ??
      undefined;
    const fallback = surface?.querySelector<HTMLElement>("h2 button, h2");
    if (keyboard) fallback?.focus({ preventScroll: true });
    unpinned({
      key: pin.id,
      message: t("web.shell.pinUndo.unpinned", { title: pin.title }),
      unpinnedTitle: pin.title,
      restoredMessage: t("web.shell.pinUndo.pinned", { title: pin.title }),
      restoredTitle: pin.title,
      focusUndo: keyboard,
      onDismiss: (focusInsideToast) => {
        if (
          fallback?.isConnected &&
          (focusInsideToast ||
            (keyboard &&
              source.ownerDocument.activeElement === source.ownerDocument.body))
        )
          fallback.focus({ preventScroll: true });
      },
      restore: () => {
        const target = { id: pin.id, surface };
        restoreFocus.current = target;
        let restored = false;
        try {
          restored = undo() !== false;
          if (!restored) return false;
        } finally {
          if (!restored && restoreFocus.current === target)
            restoreFocus.current = undefined;
        }
        requestAnimationFrame(() => {
          requestAnimationFrame(() => {
            if (restoreFocus.current === target)
              restoreFocus.current = undefined;
          });
        });
      },
    });
  };

  return (
    <PinUndoContext.Provider
      value={{
        actionOrigin: () => actionOrigin.current,
        withActionOrigin,
        pinned,
        unpinned,
        removeHomePin,
        focusHomePin,
      }}
    >
      {children}
      <VisuallyHidden aria-live="polite">
        <span key={announcement.revision}>
          {announcement.kind === "pinned"
            ? t("web.shell.pinUndo.pinned", { title: announcement.title })
            : resolveLiveText(announcement.text, t)}
        </span>
      </VisuallyHidden>
      <ToastRegion
        aria-label={t("web.shell.pinUndo.regionLabel")}
        className={css.region}
        toaster={toaster}
        maxVisible={1}
      >
        {(item) => {
          const entry = toastEntries[item.id];
          return (
            <Toast ref={toast} className={css.toast}>
              {entry ? (
                <ToastTitle className={css.title}>
                  {resolveLiveText(entry.text, t)}
                </ToastTitle>
              ) : (
                <ToastTitle className={css.title} />
              )}
              <ToastAction
                className={css.action}
                ref={(button) => {
                  if (!button || !focusUndo.current) return;
                  focusUndo.current = false;
                  button.focus({ preventScroll: true });
                }}
              >
                {t("web.shell.pinUndo.undo")}
              </ToastAction>
              <UndoTimer />
            </Toast>
          );
        }}
      </ToastRegion>
    </PinUndoContext.Provider>
  );
}
