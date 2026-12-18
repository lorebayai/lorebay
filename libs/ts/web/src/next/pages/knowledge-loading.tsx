"use client";

import { SpacePageLoading } from "@lorebay/ui/space-list";

import { useTasksPhone } from "./tasks-loading";

export default function KnowledgeLoading() {
  return (
    <SpacePageLoading
      page="knowledge-entry"
      release={1}
      phone={useTasksPhone()}
    />
  );
}
