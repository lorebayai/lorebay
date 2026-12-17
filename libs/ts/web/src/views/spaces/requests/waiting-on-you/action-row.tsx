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
  className?: string;
  children: ReactNode;
  "data-stacked"?: true;
  "data-fill"?: true;
}

export function ActionRow({
  dialog,
  dialogShell,
  dialogCancel,
  ref,
  className = css.actions,
  children,
  ...layout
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
  return (
    <div className={className} ref={box} {...layout}>
      {children}
    </div>
  );
}
