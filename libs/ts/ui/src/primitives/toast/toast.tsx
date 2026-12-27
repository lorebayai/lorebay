"use client";

import { useTranslations } from "#translator";
import { mergeProps } from "@ui-sdk/react/primitive";
import {
  Toast as UiToast,
  ToastRegion as UiToastRegion,
  ToastTitle as UiToastTitle,
  ToastDescription as UiToastDescription,
  ToastAction as UiToastAction,
  ToastClose as UiToastClose,
  createToaster as createUiToaster,
  toast as sharedToaster,
} from "@ui-sdk/react/toast";
import { CircleAlert, CircleCheck, X } from "lucide-react";
import {
  createContext,
  useContext,
  useEffect,
  useState,
  useSyncExternalStore,
  type ComponentProps,
  type CSSProperties,
  type ReactNode,
} from "react";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import { toastDurationMs } from "../../styles/tokens";
import styles from "./toast.module.css";

type RenderToast = NonNullable<
  ComponentProps<typeof UiToastRegion>["children"]
>;
type ToastQueue = NonNullable<ComponentProps<typeof UiToastRegion>["toaster"]>;
const ToastData = createContext<{
  toast: Parameters<RenderToast>[0];
  toaster: ToastQueue;
} | null>(null);
const phoneQuery = "(width < 640px)";

function subscribeToPhoneWidth(onChange: () => void) {
  const query = window.matchMedia(phoneQuery);
  query.addEventListener("change", onChange);
  return () => {
    query.removeEventListener("change", onChange);
  };
}

function getPhoneWidth() {
  return window.matchMedia(phoneQuery).matches;
}

function getServerPhoneWidth() {
  return false;
}

export const LongToastDuration = createContext(10_000);

export function createToaster<Content = ReactNode>(
  options?: Parameters<typeof createUiToaster>[0],
) {
  return createUiToaster<Content>({
    ...options,
    duration: options?.duration ?? toastDurationMs,
  });
}

export type ToastProps = Omit<ComponentProps<typeof UiToast>, "className"> & {
  className?: string;
};

export function Toast({ className, children, render, ...props }: ToastProps) {
  const data = useContext(ToastData)?.toast;
  const icon =
    data?.type === "success"
      ? CircleCheck
      : data?.type === "error"
        ? CircleAlert
        : null;
  return (
    <UiToast
      {...mergeProps(nativeFocusOriginProps, props)}
      className={cx(styles.toast, className)}
      render={
        render ??
        ((part, state) => (
          <li
            {...part}
            inert={
              Boolean(part.inert) ||
              state.leaving ||
              (!state.front && !state.expanded) ||
              undefined
            }
          />
        ))
      }
    >
      {(state) => (
        <>
          {icon && <Icon icon={icon} className={styles.icon} />}
          {typeof children === "function" ? children(state) : children}
        </>
      )}
    </UiToast>
  );
}

export type ToastRegionProps = Omit<
  ComponentProps<typeof UiToastRegion>,
  "className"
> & { className?: string; variant?: "phone" };

export function ToastRegion({
  className,
  side = "bottom",
  align,
  variant,
  maxVisible,
  toaster = sharedToaster,
  children,
  ...props
}: ToastRegionProps) {
  const t = useTranslations();
  const narrow = useSyncExternalStore(
    subscribeToPhoneWidth,
    getPhoneWidth,
    getServerPhoneWidth,
  );
  const phone = variant === "phone" || narrow;
  const stackLimit = phone ? 1 : 3;

  useEffect(() => {
    if (maxVisible !== undefined) return;

    function dismissOverflow() {
      for (const { id } of toaster.toasts().slice(stackLimit)) {
        toaster.dismiss(id);
      }
    }

    dismissOverflow();
    return toaster.subscribe(dismissOverflow);
  }, [maxVisible, stackLimit, toaster]);

  return (
    <UiToastRegion
      {...props}
      toaster={toaster}
      side={side}
      align={align ?? (phone ? "center" : "end")}
      maxVisible={maxVisible ?? stackLimit}
      className={cx(styles.region, className)}
      data-variant={phone ? "phone" : undefined}
    >
      {(toast, item) => (
        <ToastData.Provider value={{ toast, toaster }}>
          {children ? (
            children(toast, item)
          ) : (
            <Toast>
              <ToastTitle />
              <ToastDescription />
              <ToastAction />
              {toast.cancel ? (
                <ToastClose action={toast.cancel.onCancel}>
                  {toast.cancel.label}
                </ToastClose>
              ) : toast.dismissible !== false ? (
                <ToastClose aria-label={t("ui.primitives.toast.dismiss")} />
              ) : null}
              <ToastProgress />
            </Toast>
          )}
        </ToastData.Provider>
      )}
    </UiToastRegion>
  );
}

/** Shows the remaining time for a timed toast in a composed ToastRegion. */
export function ToastProgress() {
  const data = useContext(ToastData);
  const toast = data?.toast;
  const [pagePaused, setPagePaused] = useState(false);
  const timed = toast && toast.duration > 0 && Number.isFinite(toast.duration);

  useEffect(() => {
    if (!timed) return;
    const update = () => {
      setPagePaused(document.hidden || !document.hasFocus());
    };
    update();
    window.addEventListener("focus", update);
    window.addEventListener("blur", update);
    document.addEventListener("visibilitychange", update);
    return () => {
      window.removeEventListener("focus", update);
      window.removeEventListener("blur", update);
      document.removeEventListener("visibilitychange", update);
    };
  }, [timed]);

  if (!timed) return null;
  const { toaster } = data;
  const { id, version, duration } = toast;
  return (
    <span
      key={version}
      className={styles.progress}
      aria-hidden="true"
      data-page-paused={pagePaused ? "" : undefined}
      style={
        {
          "--toast-progress-duration": `${String(duration)}ms`,
        } as CSSProperties
      }
      onAnimationEnd={(event) => {
        const track = event.currentTarget;
        function restartIfQueued() {
          if (!track.isConnected) return;
          const stillQueued = toaster
            .toasts()
            .some((item) => item.id === id && item.version === version);
          const countdown = track.getAnimations()[0];
          if (stillQueued && countdown) countdown.currentTime = 0;
        }
        // Let the SDK finish its timeout before replaying a canceled countdown.
        requestAnimationFrame(() => {
          requestAnimationFrame(restartIfQueued);
        });
      }}
    />
  );
}

export type ToastTitleProps = Omit<
  ComponentProps<typeof UiToastTitle>,
  "className"
> & { className?: string };

export function ToastTitle({ className, ...props }: ToastTitleProps) {
  return <UiToastTitle {...props} className={cx(styles.title, className)} />;
}

export type ToastDescriptionProps = Omit<
  ComponentProps<typeof UiToastDescription>,
  "className"
> & { className?: string };

export function ToastDescription({
  className,
  ...props
}: ToastDescriptionProps) {
  return (
    <UiToastDescription
      {...props}
      className={cx(styles.description, className)}
    />
  );
}

export type ToastActionProps = Omit<
  ComponentProps<typeof UiToastAction>,
  "className"
> & { className?: string };

export function ToastAction({ className, ...props }: ToastActionProps) {
  return <UiToastAction {...props} className={cx(styles.action, className)} />;
}

export type ToastCloseProps = Omit<
  ComponentProps<typeof UiToastClose>,
  "className"
> & { className?: string };

export function ToastClose({ className, children, ...props }: ToastCloseProps) {
  const t = useTranslations();
  const iconOnly = children == null;
  return (
    <UiToastClose
      aria-label={iconOnly ? t("ui.primitives.toast.close") : undefined}
      {...props}
      className={cx(styles.close, className)}
      data-icon-only={iconOnly ? "" : undefined}
    >
      {children ?? <Icon icon={X} />}
    </UiToastClose>
  );
}
