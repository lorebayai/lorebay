"use client";

import { SpacePageLoading } from "@lorebay/ui/space-list";

import { usePhone } from "./use-phone";

export default function FileLoading() {
  return <SpacePageLoading page="file-view" release={1} phone={usePhone()} />;
}
