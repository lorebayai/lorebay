"use client";

import { useTranslations } from "#translator";
import { useState, type ReactNode } from "react";
import { PhoneSheet, PhoneSheetContent } from "../../../patterns/phone-sheet";
import { Button } from "../../../primitives/button";
import { CopyButton } from "../../../primitives/copy-button";
import { DrawerTrigger } from "../../../primitives/drawer";
import { cx } from "../../../styles/cx";
import { ManualCopy } from "../manual-copy";
import {
  Receipt,
  WaitingActions,
  type DecisionReceipt,
  type WaitingAction,
} from "../waiting-card";
import styles from "./dock.module.css";

interface WaitingDockProps {
  action?: WaitingAction;
  pager?: ReactNode;
  count?: string;
  receipt?: DecisionReceipt;
  modalOpen?: boolean;
  animate?: boolean;
  sheetVariant?: "question" | "anchored";
  sheetContext?: ReactNode;
  focusSheetTitle?: boolean;
  className?: string;
  variant?: "default" | "compact";
  /** The button is secondary: the request waits on someone else. */
  quiet?: boolean;
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
}

interface WorkspaceDockProps {
  variant: "workspace";
  label: string;
  summary?: ReactNode;
  className?: string;
  id?: string;
  children: ReactNode;
}

export type DockProps = WaitingDockProps | WorkspaceDockProps;

export function Dock(props: DockProps) {
  if (props.variant === "workspace") {
    return (
      <section
        id={props.id}
        className={cx(styles.dock, props.className)}
        data-dock=""
        data-variant={props.variant}
        aria-label={props.label}
      >
        <div className={styles.row}>
          {props.summary != null && (
            <div className={styles.summary}>
              <strong>{props.summary}</strong>
            </div>
          )}
          <div className={styles.workspaceAction}>{props.children}</div>
        </div>
      </section>
    );
  }
  return <WaitingDock {...props} />;
}

function WaitingDock({
  action,
  pager,
  count,
  receipt,
  modalOpen,
  animate,
  sheetVariant = "question",
  sheetContext,
  focusSheetTitle,
  className,
  variant = "default",
  quiet,
  open: openProp,
  onOpenChange,
}: WaitingDockProps) {
  const t = useTranslations();
  const [localOpen, setLocalOpen] = useState(false);
  const [copyFailed, setCopyFailed] = useState(false);
  const [manualAttempt, setManualAttempt] = useState(0);
  const open = openProp ?? localOpen;
  const setOpen = onOpenChange ?? setLocalOpen;
  const buttonVariant = quiet ? "secondary" : "primary";
  if (localOpen && !action) setLocalOpen(false);
  if (!action && !receipt) return null;

  const context =
    sheetContext ??
    (action && (action.lead || pager) && (
      <span className={styles.context}>
        {action.lead && action.actor}
        {action.lead && <span className={styles.actorName}>{action.lead}</span>}
        {pager}
      </span>
    ));
  const detail = action && (action.detail || action.figure) && (
    <div className={styles.detail}>
      {action.figure && <div className={styles.figure}>{action.figure}</div>}
      {action.detail}
    </div>
  );
  const sheet =
    sheetVariant === "question"
      ? { variant: sheetVariant, detail }
      : { variant: sheetVariant };

  return (
    <div
      className={cx(styles.dock, className)}
      data-variant={variant}
      data-dock=""
    >
      {receipt && <Receipt receipt={receipt} />}
      {action && (
        <PhoneSheet open={open && !modalOpen} onOpenChange={setOpen}>
          <section className={styles.row} aria-label={action.heading}>
            <div
              className={styles.summary}
              key={action.id}
              data-request-arrived={animate || undefined}
            >
              {action.actor}
              <div>
                <strong>{action.short}</strong>
                <small>
                  {action.subtitle ??
                    (count
                      ? t("ui.shared.dock.waitingOnYou", { count })
                      : action.heading)}
                </small>
              </div>
            </div>
            {action.copyText !== undefined ? (
              <CopyButton
                className={styles.button}
                variant={buttonVariant}
                size="lg"
                text={action.copyText}
                label={action.openLabel}
                copiedLabel={t("ui.shared.dock.copied")}
                failureAnnouncement=""
                data-decision-dock-button=""
                onResult={(result) => {
                  if (result === "failed")
                    setManualAttempt((attempt) => attempt + 1);
                  setCopyFailed(result === "failed");
                }}
              />
            ) : action.openDirect ? (
              <Button
                className={styles.button}
                variant={buttonVariant}
                size="touch"
                data-decision-dock-button=""
                onClick={action.openDirect}
              >
                {action.openLabel}
              </Button>
            ) : (
              <DrawerTrigger
                className={styles.button}
                render={<Button variant={buttonVariant} size="touch" />}
                data-decision-dock-button=""
              >
                {action.openLabel}
              </DrawerTrigger>
            )}
          </section>
          {!action.openDirect && action.copyText === undefined && (
            <PhoneSheetContent
              {...sheet}
              context={context}
              initialFocus={
                focusSheetTitle ? "[data-waiting-title]" : undefined
              }
              finalFocus={modalOpen ? "none" : undefined}
              title={
                <span
                  className={styles.titleFocus}
                  tabIndex={-1}
                  data-waiting-title=""
                >
                  {action.title}
                </span>
              }
            >
              <div
                data-drawer-no-drag=""
                onClick={(event) => {
                  if (
                    event.target instanceof Element &&
                    event.target.closest("[data-opens-decision]")
                  ) {
                    setOpen(false);
                  }
                }}
              >
                <WaitingActions
                  key={action.id}
                  action={action}
                  animate={animate}
                  phone
                />
              </div>
            </PhoneSheetContent>
          )}
        </PhoneSheet>
      )}
      {copyFailed && action?.copyText !== undefined && (
        <ManualCopy
          key={manualAttempt}
          value={action.copyText}
          label={t("ui.shared.dock.manualCopyLabel")}
        />
      )}
    </div>
  );
}
