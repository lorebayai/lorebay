"use client";

import { SpacePageLoading } from "@lorebay/ui/space-list";

import { usePhone } from "./use-phone";

export default function KnowledgeLoading() {
  return (
    <SpacePageLoading page="knowledge-entry" release={1} phone={usePhone()} />
  );
}
