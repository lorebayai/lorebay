"use client";

import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { ConsequenceList } from "@lorebay/ui/consequence-list";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import type { ReactNode } from "react";
import type { ConfirmationPresence } from "../../../../shell/confirm-dialog-presence";
import css from "./inbox-view.module.css";

export function TakeBackDialog({
  effects,
  phone,
  pending = false,
  outcome,
  onConfirm,
  onClose,
  open = true,
  onOpenChangeComplete,
}: Partial<ConfirmationPresence> & {
  /** What taking the decision back undoes, one sentence each. */
  effects: readonly string[];
  phone: boolean;
  pending?: boolean;
  outcome?: WriteOutcome;
  onConfirm: () => void;
  onClose: () => void;
}): ReactNode {
  const occurrences = new Map<string, number>();
  return (
    <ConfirmDialog
      open={open}
      presentation={phone ? "sheet" : "dialog"}
      title="Take back your decision?"
      description={effects.length > 1 ? undefined : effects[0]}
      consequences={
        effects.length > 1 && (
          <ConsequenceList
            variant="counts"
            className={css.effects}
            summary="Taking it back:"
            items={effects.map((content) => {
              const occurrence = (occurrences.get(content) ?? 0) + 1;
              occurrences.set(content, occurrence);
              return { id: `${String(occurrence)}:${content}`, content };
            })}
          />
        )
      }
      confirmLabel={
        pending
          ? "Taking it back…"
          : outcome?.kind === "failed"
            ? "Try again"
            : "Take it back"
      }
      cancelLabel="Cancel"
      confirmLoading={pending}
      onOpenChange={(next, details) => {
        if (next) return;
        if (pending) {
          details.cancel();
          return;
        }
        if (details.returnValue === "confirm") {
          // Keep the action focused while the result comes back.
          details.cancel();
          if (open) onConfirm();
        } else onClose();
      }}
      onOpenChangeComplete={onOpenChangeComplete}
    >
      <OutcomeLine outcome={outcome} />
    </ConfirmDialog>
  );
}
