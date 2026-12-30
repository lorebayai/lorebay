"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { CopyButton } from "@lorebay/ui/copy-button";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@lorebay/ui/dialog";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { PhoneSheet, PhoneSheetContent } from "@lorebay/ui/phone-sheet";
import { useRef, useState } from "react";
import css from "./new-task-sheet.module.css";

export type NewTaskSheetProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  phone: boolean;
  text: string;
  soleAgentName?: string;
  finalFocus?: () => HTMLElement | null;
};

export function NewTaskSheet({
  open,
  onOpenChange,
  phone,
  text,
  soleAgentName,
  finalFocus,
}: NewTaskSheetProps) {
  const t = useTranslations();
  const promptRef = useRef<HTMLPreElement>(null);
  const [manualCopy, setManualCopy] = useState(false);

  const hint = soleAgentName
    ? t("web.tasks.newTaskSheet.soleAgentHint", {
        agent: `\u2068${soleAgentName}\u2069`,
      })
    : t("web.tasks.newTaskSheet.generalHint");

  const body = (
    <div className={css.body}>
      <div className={css.promptWell}>
        <span className={css.promptLabel}>
          {t("web.tasks.newTaskSheet.promptLabel")}
        </span>
        <pre ref={promptRef} dir="auto" className={css.promptText}>
          {text}
        </pre>
      </div>
      {manualCopy && (
        <ManualCopy
          label={t("web.tasks.newTaskSheet.copyFallback")}
          value={text}
        />
      )}
    </div>
  );

  const copyControl = (
    <CopyButton
      className={css.actionButton}
      variant="primary"
      size={phone ? "touch" : "lg"}
      text={text}
      label={t("web.tasks.newTaskSheet.copyPrompt")}
      selectionRef={promptRef}
      failureAnnouncement=""
      onResult={(result) => {
        setManualCopy(result === "failed");
      }}
    />
  );

  if (phone) {
    return (
      <PhoneSheet
        open={open}
        onOpenChange={(next) => {
          if (!next) setManualCopy(false);
          onOpenChange(next);
        }}
      >
        <PhoneSheetContent
          variant="question"
          finalFocus={finalFocus}
          title={t("web.tasks.newTaskSheet.title")}
          detail={
            <>
              <p className={css.hint}>{hint}</p>
              {body}
            </>
          }
        >
          <div className={css.phoneActions}>
            {copyControl}
            <Button
              className={css.actionButton}
              variant="secondary"
              size="touch"
              onClick={() => {
                onOpenChange(false);
              }}
            >
              {t("web.tasks.newTaskSheet.cancel")}
            </Button>
          </div>
        </PhoneSheetContent>
      </PhoneSheet>
    );
  }

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next) setManualCopy(false);
        onOpenChange(next);
      }}
    >
      <DialogBackdrop />
      <DialogContent className={css.dialog} finalFocus={finalFocus}>
        <div className={css.header}>
          <DialogTitle className={css.title}>
            {t("web.tasks.newTaskSheet.title")}
          </DialogTitle>
          <DialogDescription className={css.hint}>{hint}</DialogDescription>
        </div>
        {body}
        <div className={css.desktopActions}>
          <DialogClose
            render={
              <Button
                className={css.actionButton}
                variant="secondary"
                size="lg"
              />
            }
          >
            {t("web.tasks.newTaskSheet.cancel")}
          </DialogClose>
          {copyControl}
        </div>
      </DialogContent>
    </Dialog>
  );
}
