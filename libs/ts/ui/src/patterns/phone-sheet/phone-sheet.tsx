"use client";

import { createDrawerController } from "@ui-sdk/react/drawer";
import type { LucideIcon } from "lucide-react";
import {
  createContext,
  useCallback,
  useContext,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import { Icon } from "../../icon";
import { Button } from "../../primitives/button";
import {
  Drawer,
  DrawerBackdrop,
  DrawerClose,
  type DrawerCloseProps,
  DrawerContent,
  type DrawerContentProps,
  DrawerDescription,
  DrawerOutlet,
  type DrawerProps,
  DrawerTitle,
} from "../../primitives/drawer";
import {
  scrollFadeClass,
  useBlockScrollFade,
} from "../../primitives/scroll-area";
import { cx } from "../../styles/cx";
import { useOverflowProps } from "../../styles/overflow";
import styles from "./phone-sheet.module.css";

export type PhoneSheetProps = Omit<
  DrawerProps,
  | "side"
  | "driver"
  | "physics"
  | "snapPoints"
  | "snapPoint"
  | "defaultSnapPoint"
  | "onSnapPointChange"
  | "expandOnScroll"
  | "modalAbove"
>;

const physics = {
  response: 0.16,
  dampingRatio: 1,
  momentumDampingRatio: 1,
  rubberBand: 0.15,
  mouseSlop: 0,
  touchSlop: 0,
};

const ContentHeightContext = createContext<((height: number) => void) | null>(
  null,
);

export function PhoneSheet({
  children,
  controller: externalController,
  dismissible = true,
  ...props
}: PhoneSheetProps) {
  const [internalController] = useState(() => createDrawerController());
  const controller = externalController ?? internalController;
  const [contentHeight, setContentHeight] = useState(0);
  // The pointer driver settles at the nearest point. A release point at 20%
  // makes the midpoint 40% down from fully open, where the sheet should close.
  const dismissalPoint = Math.round(contentHeight * 0.2);
  const snapPoints = useMemo<NonNullable<DrawerProps["snapPoints"]>>(
    () =>
      dismissible && dismissalPoint > 1
        ? [dismissalPoint, "content"]
        : ["content"],
    [dismissalPoint, dismissible],
  );

  return (
    <ContentHeightContext.Provider value={setContentHeight}>
      <Drawer
        {...props}
        controller={controller}
        dismissible={dismissible}
        side="bottom"
        driver="pointer"
        physics={physics}
        snapPoint="content"
        snapPoints={snapPoints}
        onSnapPointChange={(point, details) => {
          if (point === "content") return;
          if (details.reason === "swipe" || details.reason === "back") {
            controller.close({ reason: details.reason, event: details.event });
          }
          details.cancel();
        }}
      >
        {children}
        <DrawerBackdrop className={styles.backdrop}>
          <DrawerOutlet className={styles.scrim} />
        </DrawerBackdrop>
      </Drawer>
    </ContentHeightContext.Provider>
  );
}

type SurfaceProps = Omit<DrawerContentProps, "children" | "title"> & {
  title: ReactNode;
  titleAction?: ReactNode;
  context?: ReactNode;
  children: ReactNode;
};

export type PhoneSheetContentProps = SurfaceProps &
  (
    | {
        variant?: "anchored";
        reference?: ReactNode;
        size?: never;
        detail?: never;
        presentation?: never;
      }
    | {
        variant: "question";
        size?: "resting" | "tall";
        detail?: ReactNode;
        reference?: never;
        presentation?: "record" | "compact-record";
      }
  );

export function PhoneSheetContent({
  variant = "anchored",
  size = "resting",
  title,
  titleAction,
  context,
  reference,
  detail,
  presentation,
  children,
  className,
  ref,
  ...props
}: PhoneSheetContentProps) {
  const question = variant === "question";
  const scrollable = question && (size === "tall" || detail != null);
  const { ref: measureHeaderOverflow, ...overflow } = useOverflowProps();
  const headerFadeRef = useBlockScrollFade(scrollable);
  const actionsFadeRef = useBlockScrollFade();
  const reportHeight = useContext(ContentHeightContext);
  const attachHeader = useCallback(
    (element: HTMLDivElement | null) => {
      if (scrollable) {
        measureHeaderOverflow(element);
        headerFadeRef(element);
      } else {
        measureHeaderOverflow(null);
        headerFadeRef(null);
      }
      return () => {
        measureHeaderOverflow(null);
        headerFadeRef(null);
      };
    },
    [scrollable, headerFadeRef, measureHeaderOverflow],
  );
  const measureContent = useCallback(
    (element: HTMLDivElement | null) => {
      const cleanup = typeof ref === "function" ? ref(element) : undefined;
      if (ref && typeof ref !== "function") ref.current = element;

      const observer =
        element && reportHeight
          ? new ResizeObserver(() => {
              reportHeight(element.offsetHeight);
            })
          : undefined;
      if (observer && element && reportHeight) {
        observer.observe(element);
        reportHeight(element.offsetHeight);
      }

      return () => {
        observer?.disconnect();
        if (typeof cleanup === "function") cleanup();
        else if (typeof ref === "function") ref(null);
        else if (ref) ref.current = null;
      };
    },
    [ref, reportHeight],
  );
  return (
    <DrawerContent
      {...props}
      initialFocus={props.initialFocus ?? (scrollable ? "content" : undefined)}
      ref={measureContent}
      className={cx(styles.content, className)}
      data-variant={variant}
      data-size={size}
      data-presentation={presentation}
    >
      <div className={styles.grip} aria-hidden="true" />
      <div
        ref={attachHeader}
        className={cx(styles.header, scrollable && scrollFadeClass)}
        data-scrollable={scrollable ? "" : undefined}
        {...(scrollable ? overflow : undefined)}
      >
        {question
          ? context && <p className={styles.context}>{context}</p>
          : reference && <span className={styles.reference}>{reference}</span>}
        {titleAction != null ? (
          <div className={styles.titleRow}>
            <DrawerTitle className={styles.title}>{title}</DrawerTitle>
            {titleAction}
          </div>
        ) : (
          <DrawerTitle className={styles.title}>{title}</DrawerTitle>
        )}
        {!question && context ? (
          <DrawerDescription className={styles.context}>
            {context}
          </DrawerDescription>
        ) : null}
        {question && detail ? (
          <div className={styles.detail}>{detail}</div>
        ) : null}
      </div>
      <div ref={actionsFadeRef} className={cx(styles.actions, scrollFadeClass)}>
        {children}
      </div>
    </DrawerContent>
  );
}

export type PhoneSheetActionProps = Omit<DrawerCloseProps, "render"> & {
  variant?: "primary" | "secondary" | "quiet" | "danger";
  icon?: LucideIcon;
};

export function PhoneSheetAction({
  variant = "quiet",
  icon,
  children,
  className,
  ...props
}: PhoneSheetActionProps) {
  const answer = variant === "primary" || variant === "secondary";
  return (
    <DrawerClose
      {...props}
      className={cx(answer ? styles.answer : styles.action, className)}
      render={
        answer ? (
          <Button variant={variant} size="touch" leadingIcon={icon} />
        ) : undefined
      }
      data-variant={variant}
    >
      {(state) => (
        <>
          {!answer && icon ? (
            <Icon icon={icon} className={styles.actionIcon} />
          ) : null}
          {typeof children === "function" ? children(state) : children}
        </>
      )}
    </DrawerClose>
  );
}
