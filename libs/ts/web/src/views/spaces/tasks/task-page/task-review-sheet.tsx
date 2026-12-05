"use client";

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
            Review result
          </DrawerTitle>
          <IconButton icon={X} label="Close" onClick={onClose} />
        </header>
        <TaskPageView {...task} layout={phone ? "sheet" : "page"} />
      </DrawerContent>
    </Drawer>
  );
}
