"use client";

import { useSidePanelPhone } from "@lorebay/ui/side-panel";

import { LoadingTask } from "../../views/spaces/tasks/task-page/task-loading";

export default function TaskPanelLoading() {
  return (
    <LoadingTask
      phone={useSidePanelPhone()}
      tight
      decision={false}
      headingLevel={2}
    />
  );
}
