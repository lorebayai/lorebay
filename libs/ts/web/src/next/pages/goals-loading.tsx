"use client";

import { SpacePageLoading } from "@lorebay/ui/space-list";

import { usePhone } from "./use-phone";

export default function GoalsLoading() {
  return <SpacePageLoading page="goals" release={0} phone={usePhone()} />;
}
