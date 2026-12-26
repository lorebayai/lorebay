"use client";

import { useTranslations } from "#translator";
import {
  Drawer,
  DrawerBackdrop,
  DrawerContent,
  DrawerTitle,
} from "@lorebay/ui/drawer";
import { IconButton } from "@lorebay/ui/icon-button";
import { X } from "lucide-react";
import { useRef } from "react";
import { TaskPageView, type TaskPageViewProps } from "./task-page-view";
import css from "./task-review-sheet.module.css";

type TaskReviewSheetProps = Omit<TaskPageViewProps, "layout"> & {
  onClose: () => void;
};

export function TaskReviewSheet({ onClose, ...task }: TaskReviewSheetProps) {
  const t = useTranslations();
  const title = useRef<HTMLHeadingElement>(null);
  const phone = task.device === "phone";
  return (
    <Drawer
      side="end"
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <DrawerBackdrop />
      <DrawerContent
        className={css.sheet}
        layout={phone ? "contained" : undefined}
        initialFocus={() => title.current}
      >
        <header className={css.header} data-phone={phone || undefined}>
          <DrawerTitle
            ref={title}
            className={css.title}
            tabIndex={-1}
            inlineActions
          >
            {t("web.tasks.taskReview.sheetTitle")}
          </DrawerTitle>
          <IconButton
            icon={X}
            label={t("web.tasks.taskPage.closeAction")}
            onClick={onClose}
          />
        </header>
        <TaskPageView {...task} layout="sheet" />
      </DrawerContent>
    </Drawer>
  );
}
