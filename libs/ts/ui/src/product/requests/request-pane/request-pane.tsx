"use client";

import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { ArrowLeft } from "lucide-react";
import type { ReactNode, Ref } from "react";
import { Button } from "../../../primitives/button";
import {
  Dialog,
  DialogBackdrop,
  DialogContent,
  DialogTitle,
  type DialogContentProps,
} from "../../../primitives/dialog";
import { Link } from "../../../primitives/link";
import { LtrValue } from "../../../primitives/ltr-value";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { partClassName } from "../../../styles/part-class-name";
import styles from "./request-pane.module.css";

export type RequestPaneProps = Omit<PartProps<"section">, "children"> & {
  children?: ReactNode;
  head?: ReactNode;
  words?: ReactNode;
  evidence?: ReactNode;
  footer?: ReactNode;
  outcome?: ReactNode;
  /** Scroll the actions with the words on the phone. */
  flow?: boolean;
};

export function RequestPane({
  children,
  className,
  head,
  words,
  evidence,
  footer,
  outcome,
  flow,
  render,
  ...props
}: RequestPaneProps) {
  const t = useTranslations();
  const foot = outcome ?? footer;
  return renderElement(
    "section",
    mergeProps(
      {
        className: partClassName(styles.paneCard, className),
        "data-request-pane": "",
        "aria-label": t("ui.requests.requestPane.selectedRecord"),
        "data-flow": flow || undefined,
        children: (
          <>
            <div className={styles.paneBody}>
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
      onOpenChange={(nextOpen) => {
        if (!nextOpen) close();
      }}
    >
      <DialogBackdrop className={styles.phoneDecisionBackdrop} />
      <DialogContent
        className={styles.phoneDecision}
        initialFocus={initialFocus}
        finalFocus={finalFocus}
        data-request-phone-pane=""
      >
        <VisuallyHidden render={<DialogTitle />}>{title}</VisuallyHidden>
        <div className={styles.phonePaneHead}>
          <div className={styles.phonePaneBar}>
            <Button
              variant="ghost"
              size="touch"
              leadingIcon={ArrowLeft}
              onClick={close}
            >
              {back ?? t("ui.requests.requestPane.backToList")}
            </Button>
            {keyLabel && (
              <span className={styles.phonePaneKey}>{keyLabel}</span>
            )}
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
  action?: { label: string; run: () => void };
};

export function OutcomeLine({
  words,
  detail,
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
