"use client";

import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { ArrowLeft } from "lucide-react";
import { useCallback, type ReactNode, type Ref } from "react";
import { Button } from "../../../primitives/button";
import { IconButton } from "../../../primitives/icon-button";
import {
  Dialog,
  DialogBackdrop,
  DialogContent,
  DialogTitle,
  type DialogContentProps,
} from "../../../primitives/dialog";
import { Link } from "../../../primitives/link";
import { LtrValue } from "../../../primitives/ltr-value";
import {
  scrollFadeClass,
  useBlockScrollFade,
} from "../../../primitives/scroll-area";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { cx } from "../../../styles/cx";
import { partClassName } from "../../../styles/part-class-name";
import styles from "./request-pane.module.css";

export type RequestPaneProps = Omit<PartProps<"section">, "children"> & {
  children?: ReactNode;
  topBar?: ReactNode;
  /** Compact single-line identifying header kept above the scroll area once the card heading scrolls away. */
  pinnedHeader?: ReactNode;
  /** Ref attached to the internal scrolling body element. */
  scrollBodyRef?: Ref<HTMLDivElement>;
  head?: ReactNode;
  words?: ReactNode;
  evidence?: ReactNode;
  footer?: ReactNode;
  outcome?: ReactNode;
  /** Scroll the actions with the words on the phone. */
  flow?: boolean;
  /** Renders question card body and answers in one undivided 520px column. */
  unified?: boolean;
  /** Marks non-question approval and goal cards for the wider 640px column. */
  wideCard?: boolean;
  compact?: boolean;
};

function setRef<T>(ref: Ref<T> | undefined, node: T | null) {
  if (typeof ref === "function") return ref(node);
  if (ref) ref.current = node;
}

export function RequestPane({
  children,
  className,
  topBar,
  pinnedHeader,
  scrollBodyRef,
  head,
  words,
  evidence,
  footer,
  outcome,
  flow,
  unified,
  wideCard,
  compact,
  render,
  ...props
}: RequestPaneProps) {
  const t = useTranslations();
  const fadeRef = useBlockScrollFade(!compact);
  const attachBody = useCallback(
    (element: HTMLDivElement | null) => {
      fadeRef(element);
      const cleanup = setRef(scrollBodyRef, element);
      return () => {
        fadeRef(null);
        if (typeof cleanup === "function") cleanup();
        else setRef(scrollBodyRef, null);
      };
    },
    [fadeRef, scrollBodyRef],
  );
  const foot = outcome ?? footer;
  return renderElement(
    "section",
    mergeProps(
      {
        className: partClassName(styles.paneCard, className),
        "data-request-pane": "",
        "aria-label": t("ui.requests.requestPane.selectedRecord"),
        "data-flow": flow || undefined,
        "data-compact": compact || undefined,
        "data-unified": unified || undefined,
        "data-wide-card": wideCard || undefined,
        "data-has-top-bar": topBar ? "" : undefined,
        children: (
          <>
            {topBar && <div className={styles.topBar}>{topBar}</div>}
            <div
              ref={attachBody}
              className={cx(styles.paneBody, !compact && scrollFadeClass)}
            >
              {pinnedHeader && (
                <div
                  className={styles.pinnedHeader}
                  aria-hidden="true"
                  data-pinned-question=""
                >
                  <div className={styles.pinnedHeaderBar}>
                    <div className={styles.pinnedHeaderText} dir="auto">
                      {pinnedHeader}
                    </div>
                  </div>
                </div>
              )}
              {head}
              {words}
              {evidence}
              {children}
            </div>
            {foot != null && <div className={styles.decisionFoot}>{foot}</div>}
          </>
        ),
      },
      props,
    ),
    render,
  );
}

export type PhonePaneProps = {
  open?: boolean;
  title: string;
  keyLabel?: string;
  positionLabel?: string;
  /** Shows the title beside Back instead of naming the screen only. */
  showTitle?: boolean;
  /** Stops above the app's tab bar and leaves it usable, for a page of a tab. */
  keepTabs?: boolean;
  moreActions?: ReactNode;
  back?: string;
  close: () => void;
  children: ReactNode;
  headerStatus?: ReactNode;
  bodyRef?: Ref<HTMLDivElement>;
  initialFocus?: DialogContentProps["initialFocus"];
  finalFocus?: DialogContentProps["finalFocus"];
};

export function PhonePane({
  open = true,
  title,
  keyLabel,
  positionLabel,
  showTitle = false,
  keepTabs,
  moreActions,
  back,
  close,
  children,
  headerStatus,
  bodyRef,
  initialFocus = "content",
  finalFocus,
}: PhonePaneProps) {
  const t = useTranslations();
  return (
    <Dialog
      open={open}
      presentation="dialog"
      persistentElements={
        keepTabs ? ['[data-shell-nav="sections"]'] : undefined
      }
      onOpenChange={(nextOpen) => {
        if (!nextOpen) close();
      }}
    >
      <DialogBackdrop
        className={styles.phoneDecisionBackdrop}
        data-keep-tabs={keepTabs || undefined}
      />
      <DialogContent
        className={styles.phoneDecision}
        data-keep-tabs={keepTabs || undefined}
        initialFocus={initialFocus}
        finalFocus={finalFocus}
        data-request-phone-pane=""
      >
        {!showTitle && (
          <VisuallyHidden render={<DialogTitle />}>{title}</VisuallyHidden>
        )}
        <div className={styles.phonePaneHead}>
          <div
            className={styles.phonePaneBar}
            data-titled={showTitle || undefined}
          >
            <div className={styles.phonePaneStart}>
              <IconButton
                icon={ArrowLeft}
                label={back ?? t("ui.requests.requestPane.backToList")}
                size="touch"
                onClick={close}
              />
              {showTitle && (
                <DialogTitle className={styles.phonePaneTitle}>
                  <bdi>{title}</bdi>
                </DialogTitle>
              )}
              {positionLabel && (
                <span className={styles.phonePanePosition}>
                  {positionLabel}
                </span>
              )}
            </div>
            {moreActions ? (
              moreActions
            ) : keyLabel && !positionLabel ? (
              <span className={styles.phonePaneKey}>{keyLabel}</span>
            ) : null}
          </div>
          {headerStatus && (
            <p role="status" className={styles.phoneDestination}>
              {headerStatus}
            </p>
          )}
        </div>
        <div className={styles.phonePaneBody} ref={bodyRef}>
          {children}
        </div>
      </DialogContent>
    </Dialog>
  );
}

export type RequestRefProps = Omit<PartProps<"div">, "children"> & {
  space: { href: string; label: string };
  target?: { href: string; title: string; objectKey?: string };
};

export function RequestRef({
  space,
  target,
  className,
  render,
  ...props
}: RequestRefProps) {
  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.reference, className),
        children: (
          <>
            <Link href={space.href}>
              <bdi>{space.label}</bdi>
            </Link>
            {target && (
              <span className={styles.referenceTarget}>
                <Link href={target.href}>
                  {target.objectKey && (
                    <>
                      <LtrValue className={styles.referenceKey}>
                        {target.objectKey}
                      </LtrValue>{" "}
                    </>
                  )}
                  <bdi>{target.title}</bdi>
                </Link>
              </span>
            )}
          </>
        ),
      },
      props,
    ),
    render,
  );
}

export type OutcomeLineProps = Omit<PartProps<"div">, "children"> & {
  words: ReactNode;
  detail?: string;
  tone?: "neutral" | "success";
  action?: { label: string; run: () => void };
};

export function OutcomeLine({
  words,
  detail,
  tone = "neutral",
  action,
  className,
  render,
  ...props
}: OutcomeLineProps) {
  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.outcome, className),
        "data-outcome": "",
        "data-tone": tone,
        children: (
          <>
            <span className={styles.outcomeWords}>
              <strong role="status">{words}</strong>
              {detail && <span>{detail}</span>}
            </span>
            {action && (
              <Button variant="secondary" onClick={action.run}>
                {action.label}
              </Button>
            )}
          </>
        ),
      },
      props,
    ),
    render,
  );
}
