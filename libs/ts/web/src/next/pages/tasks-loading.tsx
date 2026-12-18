"use client";

import { SpacePageLoading } from "@lorebay/ui/space-list";

import { usePhone } from "./use-phone";

export default function TasksLoading() {
  return <SpacePageLoading page="tasks" release={0} phone={usePhone()} />;
}
