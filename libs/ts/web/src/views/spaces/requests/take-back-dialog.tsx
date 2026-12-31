"use client";

import { useTranslations } from "#translator";
import {
  ConfirmDialog,
  type ConfirmDialogProps,
} from "@lorebay/ui/confirm-dialog";
import { ConsequenceList } from "@lorebay/ui/consequence-list";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import type { ReactNode } from "react";
import type { ConfirmationPresence } from "../../../shell/confirm-dialog-presence";
import css from "./take-back-dialog.module.css";

/** Shared Not me messages for callers outside the requests area. */
export function useNotMeMessages() {
  const t = useTranslations();
  return {
    notMe: t("web.requests.notMe.notMe"),
    takenBack: t("web.requests.notMe.takenBack"),
    undo: t("web.requests.notMe.undo"),
    lateUndo: t("web.requests.heldAnswer.lateNotMe", { brand: t("brand") }),
    takenBackBy: (name: string) =>
      t("web.requests.notMe.takenBackBy", { name: `\u2068${name}\u2069` }),
    said: (name: string, quote: string) =>
      t("web.requests.notMe.said", {
        name: `\u2068${name}\u2069`,
        quote: `\u2068${quote}\u2069`,
      }),
    previewChanged: t("web.requests.notMe.previewChanged"),
    unavailable: t("web.requests.notMe.unavailable", { brand: t("brand") }),
  };
}

export function TakeBackDialog({
  effects,
  phone,
  pending = false,
  confirmDisabled,
  finalFocus,
  outcome,
  onConfirm,
  onClose,
  open = true,
  onOpenChangeComplete,
}: Partial<ConfirmationPresence> &
  Pick<ConfirmDialogProps, "finalFocus"> & {
    /** What taking the decision back undoes, one sentence each. */
    effects: readonly string[];
    phone: boolean;
    pending?: boolean;
    confirmDisabled?: boolean;
    outcome?: WriteOutcome;
    onConfirm: () => void;
    onClose: () => void;
  }): ReactNode {
  const t = useTranslations();
  const checking = outcome?.kind === "pending";
  const occurrences = new Map<string, number>();
  const description = effects.reduce(
    (text, line) =>
      text ? `${text}${/[.!?]$/u.test(text) ? " " : ". "}${line}` : line,
    "",
  );
  return (
    <ConfirmDialog
      open={open}
      presentation={phone ? "sheet" : "dialog"}
      title={t("web.requests.notMe.takeBackTitle")}
      description={phone || effects.length === 1 ? description : undefined}
      consequences={
        !phone &&
        effects.length > 1 && (
          <ConsequenceList
            variant="counts"
            className={css.effects}
            label={null}
            items={effects.map((content) => {
              const occurrence = (occurrences.get(content) ?? 0) + 1;
              occurrences.set(content, occurrence);
              return { id: `${String(occurrence)}:${content}`, content };
            })}
          />
        )
      }
      confirmLabel={
        pending && !checking
          ? t("web.requests.notMe.takingItBack")
          : t("web.requests.notMe.takeItBack")
      }
      cancelLabel={t("web.requests.notMe.cancel")}
      confirmDisabled={confirmDisabled || pending}
      confirmLoading={pending && !checking}
      finalFocus={finalFocus}
      onOpenChange={(next, details) => {
        if (next) return;
        if (pending && !checking) {
          details.cancel();
          return;
        }
        if (details.returnValue === "confirm") {
          // Keep the action focused while the result comes back.
          details.cancel();
          if (open && !pending) onConfirm();
        } else onClose();
      }}
      onOpenChangeComplete={onOpenChangeComplete}
    >
      <OutcomeLine outcome={outcome} />
    </ConfirmDialog>
  );
}
