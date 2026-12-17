import { DialogFooter } from "@lorebay/ui/dialog";
import type { ReactNode, Ref } from "react";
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
  ref?: Ref<HTMLDivElement>;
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
  if (dialog)
    return dialogShell ? (
      <>
        {children}
        {dialogCancel}
      </>
    ) : (
      <DialogFooter ref={ref}>
        {children}
        {dialogCancel}
      </DialogFooter>
    );
  return (
    <div className={className} ref={ref} {...layout}>
      {children}
    </div>
  );
}
