"use client";

import { useTranslations } from "#translator";
import { Icon } from "../../../icon";
import { IconButton } from "../../../primitives/icon-button";
import { PhoneSheet, PhoneSheetContent } from "../../../patterns/phone-sheet";
import { ChevronRight, X } from "lucide-react";
import { useId, useLayoutEffect, useRef, type ReactNode } from "react";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { cx } from "../../../styles/cx";
import { partClassName } from "../../../styles/part-class-name";
import { observeBlockScrollEdges } from "../../../styles/scroll-edges";
import css from "./record-panel.module.css";

export interface RecordPanelProps {
  title: string;
  context?: ReactNode;
  children: ReactNode;
  foot?: ReactNode;
  phone: boolean;
  enlargedText?: boolean;
  compactBody?: boolean;
  overlay?: boolean;
  compactRequest?: boolean;
  taskRecord?: "standard" | "document";
  addressKey: string;
  close: () => void;
  returnFocus?: () => HTMLElement | null;
  /** Drives the phone sheet; the desktop panel ignores it. */
  open?: boolean;
  onOpenChangeComplete?: (open: boolean) => void;
}

export function RecordPanel({
  title,
  context,
  children: body,
  foot,
  phone,
  enlargedText,
  compactBody,
  overlay,
  compactRequest,
  taskRecord,
  addressKey,
  close,
  returnFocus,
  open = true,
  onOpenChangeComplete,
}: RecordPanelProps) {
  const t = useTranslations();
  const heading = useRef<HTMLHeadingElement>(null);
  const bodyRef = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    heading.current?.focus({ preventScroll: true });
  }, [addressKey]);
  useLayoutEffect(() => {
    if (phone || !bodyRef.current) return;
    return observeBlockScrollEdges(bodyRef.current);
  }, [phone, addressKey]);

  if (phone) {
    return (
      <PhoneSheet
        open={open}
        onOpenChangeComplete={onOpenChangeComplete}
        onOpenChange={(next) => {
          if (!next) close();
        }}
      >
        <PhoneSheetContent
          inert={!open}
          className={taskRecord ? css.taskSheet : undefined}
          data-task-panel={taskRecord}
          title={
            <span
              className={css.sheetTitle}
              data-enlarged={enlargedText || undefined}
              data-context={context ? true : undefined}
            >
              {title}
            </span>
          }
          context={
            <>
              {context && <span className={css.sheetContext}>{context}</span>}
              <span className={css.sheetClose}>
                <IconButton
                  size="touch"
                  icon={X}
                  label={t("ui.goalLive.recordPanel.close")}
                  data-testid="live-record-close"
                  onClick={close}
                />
              </span>
            </>
          }
          presentation={compactRequest ? "compact-record" : "record"}
          initialFocus="content"
          finalFocus={returnFocus}
          variant="question"
          size={taskRecord === "standard" ? "resting" : "tall"}
          detail={<div className={css.content}>{body}</div>}
        >
          {foot && (
            <div
              className={cx(
                compactRequest ? css.compactPhoneActions : css.phoneActions,
                taskRecord ? css.taskPhoneActions : undefined,
              )}
            >
              {foot}
            </div>
          )}
        </PhoneSheetContent>
      </PhoneSheet>
    );
  }

  return (
    <article
      className={css.panel}
      aria-label={title}
      data-overlay={overlay || undefined}
      data-task-panel={taskRecord}
      onKeyDown={
        taskRecord
          ? (event) => {
              if (
                event.key !== "Escape" ||
                event.nativeEvent.isComposing ||
                event.defaultPrevented ||
                event.currentTarget.closest(
                  '[role="dialog"][aria-modal="true"]',
                )
              )
                return;
              event.stopPropagation();
              close();
            }
          : undefined
      }
      data-compact-body={compactBody || undefined}
    >
      <header className={css.header}>
        <div className={css.heading}>
          {context && <div className={css.context}>{context}</div>}
          <h2 ref={heading} tabIndex={-1}>
            {title}
          </h2>
        </div>
        <IconButton
          icon={X}
          size="touch"
          variant="ghost"
          label={t("ui.goalLive.recordPanel.close")}
          data-testid="live-record-close"
          onClick={close}
        />
      </header>
      <div className={css.bodyFrame}>
        <div
          ref={bodyRef}
          className={css.body}
          role="region"
          aria-label={t("ui.goalLive.recordPanel.details", { title })}
          tabIndex={0}
        >
          <div className={css.content}>{body}</div>
        </div>
      </div>
      {foot && <footer className={css.foot}>{foot}</footer>}
    </article>
  );
}

export function RecordList({ render, className, ...props }: PartProps<"ul">) {
  return renderElement(
    "ul",
    mergeProps({ className: partClassName(css.list, className) }, props),
    render,
  );
}

export function RecordRow({
  title,
  line,
  mark,
  onClick,
  workRequest,
  recordId,
  description,
  action,
}: {
  title: ReactNode;
  line?: ReactNode;
  mark?: ReactNode;
  onClick?: () => void;
  workRequest?: boolean;
  recordId?: string;
  description?: string;
  action?: ReactNode;
}) {
  const descriptionId = useId();
  const children = (
    <>
      {mark && <span className={css.rowMark}>{mark}</span>}
      <span className={css.rowWords}>
        <strong>{title}</strong>
        {line && <span>{line}</span>}
      </span>
      {onClick && <Icon icon={ChevronRight} />}
    </>
  );
  const content = onClick ? (
    <button
      type="button"
      className={css.row}
      aria-describedby={description ? descriptionId : undefined}
      data-record-id={recordId}
      data-work-request={workRequest || undefined}
      onClick={onClick}
    >
      {children}
      {description && (
        <span id={descriptionId} hidden>
          {description}
        </span>
      )}
    </button>
  ) : (
    <div className={css.row}>{children}</div>
  );
  return (
    <li className={action ? css.rowWithAction : undefined}>
      {content}
      {action}
    </li>
  );
}
