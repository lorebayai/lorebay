"use client";

import { useTranslations } from "#translator";
import { Undo2 } from "lucide-react";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { Icon } from "../../../icon";
import {
  Toast,
  ToastAction,
  ToastRegion,
  ToastTitle,
  createToaster,
  type ToastRegionProps,
} from "../../../primitives/toast";
import type { SetupCardData } from "../../spaces/setup-card";
import styles from "./get-started.module.css";

const undoWindowMs = 10_000;
const getStartedHide = "get-started-hide";

export type GetStartedRestoreState =
  | { kind: "disclosure"; connectHref: string; goalHref: string }
  | { kind: "copied"; data: SetupCardData };

type SetupFeedback = Required<Pick<ToastRegionProps, "toaster" | "children">>;

export interface GetStartedVisibility {
  hidden: boolean;
  /** Use this when the widget is rendered without a Board. */
  feedback: ReactNode;
  /** Pass to a shared toast region for both sources. */
  boardFeedback: {
    toaster: SetupFeedback["toaster"];
    renderToast: SetupFeedback["children"];
  };
  restored?: GetStartedRestoreState;
  consumeRestored: (snapshot: GetStartedRestoreState) => void;
  hide: (keyboard: boolean, restore?: GetStartedRestoreState) => void;
  hideRef: (node: HTMLButtonElement | null) => void;
}

export function useGetStartedVisibility({
  hidden: controlledHidden,
  defaultHidden = false,
  eligible = true,
  onHiddenChange,
}: {
  hidden?: boolean;
  defaultHidden?: boolean;
  eligible?: boolean;
  onHiddenChange?: (hidden: boolean) => void;
} = {}): GetStartedVisibility {
  const t = useTranslations();
  const [localHidden, setLocalHidden] = useState(defaultHidden);
  const hidden = controlledHidden ?? localHidden;
  const [restored, setRestored] = useState<GetStartedRestoreState>();
  if (!eligible && restored) setRestored(undefined);
  const consumeRestored = useCallback((snapshot: GetStartedRestoreState) => {
    setRestored((current) => (current === snapshot ? undefined : current));
  }, []);
  const [toaster] = useState(() => createToaster());
  const allowed = useRef(eligible);
  const focusNext = useRef<"hide" | "undo" | undefined>(undefined);
  const pending = useRef<
    { id: string; timer: number; until: number } | undefined
  >(undefined);
  const hideRef = useCallback((node: HTMLButtonElement | null) => {
    if (node && focusNext.current === "hide") {
      focusNext.current = undefined;
      node.focus({ preventScroll: true });
    }
  }, []);
  const undoRef = useCallback((node: HTMLButtonElement | null) => {
    if (node && focusNext.current === "undo") {
      focusNext.current = undefined;
      node.focus({ preventScroll: true });
    }
  }, []);

  const clearPending = useCallback(() => {
    if (pending.current) window.clearTimeout(pending.current.timer);
    pending.current = undefined;
  }, []);

  const dismissHide = useCallback(() => {
    if (pending.current) toaster.dismiss(pending.current.id);
    clearPending();
  }, [clearPending, toaster]);

  useLayoutEffect(() => {
    allowed.current = eligible;
    if (!eligible) focusNext.current = undefined;
    if (!eligible || !hidden) dismissHide();
  }, [dismissHide, eligible, hidden]);

  useEffect(() => dismissHide, [dismissHide]);

  function changeHidden(next: boolean) {
    if (controlledHidden === undefined) setLocalHidden(next);
    onHiddenChange?.(next);
  }

  function hide(keyboard: boolean, restore?: GetStartedRestoreState) {
    if (!eligible || hidden || pending.current) return;
    setRestored(undefined);
    toaster.dismiss();
    focusNext.current = keyboard ? "undo" : undefined;
    const until = performance.now() + undoWindowMs;
    const id = toaster(t("ui.homeOnlyWidgets.getStarted.hiddenToast"), {
      // Undo runs on its own timer, which keeps going while Undo has keyboard focus.
      duration: Infinity,
      data: getStartedHide,
      onDismiss() {
        if (pending.current?.id !== id) return;
        clearPending();
        if (focusNext.current === "undo") focusNext.current = undefined;
      },
      action: {
        label: t("ui.homeOnlyWidgets.getStarted.undo"),
        onAction() {
          const active =
            allowed.current &&
            pending.current?.id === id &&
            performance.now() < pending.current.until;
          if (!active) return;
          clearPending();
          focusNext.current = "hide";
          setRestored(restore);
          changeHidden(false);
        },
      },
    });
    pending.current = {
      id,
      until,
      timer: window.setTimeout(() => {
        toaster.dismiss(id);
      }, undoWindowMs),
    };
    changeHidden(true);
  }

  const renderToast: NonNullable<SetupFeedback["children"]> = (notification) =>
    notification.data === getStartedHide ? (
      <Toast className={styles.undoToast} data-board-toast-center="">
        <ToastTitle />
        <ToastAction ref={undoRef}>
          <span className={styles.undoLabel}>
            <Icon icon={Undo2} className={styles.smallIcon} />
            {t("ui.homeOnlyWidgets.getStarted.undo")}
          </span>
        </ToastAction>
      </Toast>
    ) : null;

  return {
    hidden,
    restored: eligible ? restored : undefined,
    consumeRestored,
    hide,
    hideRef,
    boardFeedback: { toaster, renderToast },
    feedback: (
      <ToastRegion toaster={toaster} align="center" maxVisible={1}>
        {renderToast}
      </ToastRegion>
    ),
  };
}
