"use client";

import { SpacePageLoading } from "@lorebay/ui/space-list";

import { useTasksPhone } from "./tasks-loading";

export default function FileLoading() {
  return (
    <SpacePageLoading page="file-view" release={1} phone={useTasksPhone()} />
  );
}
