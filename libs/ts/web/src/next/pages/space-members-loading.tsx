"use client";

import { SpacePageLoading } from "@lorebay/ui/space-list";

import { usePhone } from "./use-phone";

export default function SpaceMembersLoading() {
  return <SpacePageLoading page="members" release={1} phone={usePhone()} />;
}
