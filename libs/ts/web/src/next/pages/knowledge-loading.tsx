"use client";

import { SpacePageLoading } from "@lorebay/ui/space-list";
import { useSearchParams } from "next/navigation";

import { usePhone } from "./use-phone";

export default function KnowledgeLoading() {
  const review = useSearchParams().get("view") === "review";
  return (
    <SpacePageLoading
      page="knowledge-entry"
      release={1}
      phone={usePhone()}
      column={review ? "library" : "wide"}
    />
  );
}
