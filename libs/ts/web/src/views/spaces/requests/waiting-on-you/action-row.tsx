import {
  DialogFooter,
  arrangeDialogActions,
  useDialogFooterStacked,
} from "@lorebay/ui/dialog";
import { useImperativeHandle, useRef, type ReactNode, type Ref } from "react";
import css from "./decision-view.module.css";

export interface DialogPlacement {
  /** Ends a dialog with the actions, in the dialog's order. */
  dialog?: boolean;
  /** The host dialog already renders a DialogFooter around its actions slot. */
  dialogShell?: boolean;
  /** The dialog's own Cancel, placed among those actions. */
  dialogCancel?: ReactNode;
}

export type SplitDecisionLayout = (parts: {
  fields?: ReactNode;
  actions: ReactNode;
}) => ReactNode;

interface ActionRowProps extends DialogPlacement {
  ref?: Ref<HTMLElement | null>;
  /** A caller's own row, drawn in place of the shared one. */
  className?: string;
  /** A short landscape bar, whose buttons share one row however narrow. */
  compact?: boolean;
  /** Holds the row at the foot of its scroll area. */
  sticky?: boolean;
  /** Set when a standalone desktop card keeps both actions on one row. */
  desktopPair?: boolean;
  children: ReactNode;
}

export function ActionRow({
  dialog,
  dialogShell,
  dialogCancel,
  ref,
  className,
  compact,
  sticky,
  desktopPair,
  children,
}: ActionRowProps) {
  const box = useRef<HTMLDivElement>(null);
  const marker = useRef<HTMLSpanElement>(null);
  const footerStacked = useDialogFooterStacked();
  useImperativeHandle<HTMLElement | null, HTMLElement | null>(
    ref,
    () =>
      dialog && dialogShell
        ? (marker.current?.parentElement ?? null)
        : box.current,
    [dialog, dialogShell],
  );

  if (dialog)
    return dialogShell ? (
      // Host dialogs without DialogFooter (phone sheets) stack primary first.
      arrangeDialogActions(
        <>
          {ref && <span ref={marker} hidden aria-hidden="true" />}
          {children}
          {dialogCancel}
        </>,
        footerStacked ?? true,
      )
    ) : (
      <DialogFooter ref={box}>
        {children}
        {dialogCancel}
      </DialogFooter>
    );
  if (className)
    return (
      <div className={className} ref={box}>
        {children}
      </div>
    );
  return (
    <div className={css.row} data-sticky={sticky || undefined}>
      <DialogFooter
        ref={box}
        className={css.fill}
        data-compact={compact || undefined}
        data-desktop-pair={desktopPair || undefined}
        data-ends-as-dialog=""
      >
        {children}
      </DialogFooter>
    </div>
  );
}
