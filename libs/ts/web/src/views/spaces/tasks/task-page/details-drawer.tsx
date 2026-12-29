"use client";

import { useTranslations } from "#translator";
import {
  Drawer,
  DrawerBackdrop,
  DrawerClose,
  DrawerContent,
  DrawerDescription,
  DrawerTitle,
} from "@lorebay/ui/drawer";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { PhoneSheet, PhoneSheetContent } from "@lorebay/ui/phone-sheet";
import { DetailsTab } from "./details-tab";
import { Facts } from "./task-facts";
import { TaskFilesTab } from "./task-files-tab";
import { TaskFolds } from "./task-sheet";
import type { TaskView } from "./use-task";
import { TaskStateDetails } from "./views";
import css from "./details-drawer.module.css";

function TaskFiles({ view }: { view: TaskView }) {
  const t = useTranslations();
  if (!view.files.length) return null;
  return (
    <section
      className={css.files}
      aria-label={t("web.tasks.taskPage.filesTab")}
    >
      <TaskFilesTab view={view} active={view.detailsOpen} />
    </section>
  );
}

function DetailsBody({ view }: { view: TaskView }) {
  const { versionPage } = view;
  return (
    <div className={css.body} data-phone={view.phone || undefined}>
      {view.phone && <TaskFolds view={view} includeDetails={false} />}
      {view.notMeError && (
        <Notice tone="danger" role="alert">
          {view.notMeError}
        </Notice>
      )}
      {versionPage?.error && versionPage.loading === undefined && (
        <OutcomeLine
          outcome={{ kind: "failed", message: versionPage.error }}
          onRetry={versionPage.onRetry}
        />
      )}
      <Facts view={view} />
      <TaskStateDetails view={view} />
      <DetailsTab view={view} />
      {!view.phone && <TaskFiles view={view} />}
    </div>
  );
}

/** The task's record, kept off the result so the page reads first. */
export function DetailsDrawer({ view }: { view: TaskView }) {
  const t = useTranslations();
  const open = view.detailsOpen;
  if (view.phone) {
    return (
      <PhoneSheet open={open} onOpenChange={view.setDetailsOpen}>
        <PhoneSheetContent
          variant="question"
          size="tall"
          title={t("web.tasks.taskPage.detailsTab")}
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
        <DrawerTitle className={css.title}>
          {t("web.tasks.taskPage.detailsTab")}
        </DrawerTitle>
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
