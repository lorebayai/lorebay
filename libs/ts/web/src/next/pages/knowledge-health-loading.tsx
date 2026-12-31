"use client";

import { SpacePageLoading } from "@lorebay/ui/space-list";
import { usePhone } from "./use-phone";

export default function KnowledgeHealthLoading() {
  return (
    <SpacePageLoading
      page="knowledge-entry"
      release={1}
      phone={usePhone()}
      column="library"
    />
  );
}
