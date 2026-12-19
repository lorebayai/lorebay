"use client";

import {
  Drawer,
  DrawerBackdrop,
  DrawerClose,
  DrawerContent,
  DrawerDescription,
  DrawerTitle,
} from "@lorebay/ui/drawer";
import { PhoneSheet, PhoneSheetContent } from "@lorebay/ui/phone-sheet";
import { useState } from "react";
import { DetailsTab } from "./details-tab";
import { FilesTab } from "./files-tab";
import { Facts } from "./task-facts";
import type { TaskView } from "./use-task";
import css from "./details-drawer.module.css";

function TaskFiles({ view }: { view: TaskView }) {
  const [openFile, setOpenFile] = useState<string | null>(null);
  if (!view.files.length) return null;
  return (
    <section className={css.files} aria-label="Files">
      <FilesTab
        files={view.files}
        openFileId={openFile}
        hasResultDocument={view.hasResultDocument}
        onOpenFile={setOpenFile}
        onOpenResult={view.openResultFile}
        onCloseFile={() => {
          setOpenFile(null);
        }}
        onNavigate={view.navigate}
        phone={view.phone}
        version={
          view.files.some(({ version }) => version !== undefined)
            ? view.version
            : undefined
        }
        sceneWord={view.scene.word}
      />
    </section>
  );
}

function DetailsBody({ view }: { view: TaskView }) {
  return (
    <div className={css.body} data-phone={view.phone || undefined}>
      <Facts view={view} />
      <DetailsTab view={view} />
      <TaskFiles view={view} />
    </div>
  );
}

/** The task's record, kept off the result so the page reads first. */
export function DetailsDrawer({ view }: { view: TaskView }) {
  const open = view.detailsOpen;
  if (view.phone) {
    return (
      <PhoneSheet open={open} onOpenChange={view.setDetailsOpen}>
        <PhoneSheetContent
          variant="question"
          size="tall"
          title="Details"
          context={view.scene.title}
          detail={<DetailsBody view={view} />}
        >
          {null}
        </PhoneSheetContent>
      </PhoneSheet>
    );
  }
  return (
    <Drawer side="end" open={open} onOpenChange={view.setDetailsOpen}>
      <DrawerBackdrop />
      <DrawerContent className={css.drawer}>
        <DrawerTitle className={css.title}>Details</DrawerTitle>
        <DrawerDescription className={css.context}>
          {view.scene.title}
        </DrawerDescription>
        <div className={css.scroll}>
          <DetailsBody view={view} />
        </div>
        <DrawerClose />
      </DrawerContent>
    </Drawer>
  );
}
