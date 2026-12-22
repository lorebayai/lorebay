"use client";

import { usePathname, useSearchParams } from "next/navigation";
import { useEffect, useState } from "react";

import { SpaceMovedBanner } from "../../views/spaces/spaces/space-notice";

const opened = (now: string | null, then: string | null) =>
  now !== null && now !== then;

export function SpaceMoved() {
  const pathname = usePathname();
  const search = useSearchParams();
  const request = search.get("request");
  const view = search.get("view");
  const [landed, setLanded] = useState<{
    pathname: string;
    request: string | null;
    view: string | null;
  }>();
  // Update during render so a client navigation landing in a mounted layout shows the banner.
  if (search.get("notice") === "moved") {
    if (
      landed?.pathname !== pathname ||
      landed.request !== request ||
      landed.view !== view
    )
      setLanded({ pathname, request, view });
  } else if (
    landed &&
    (landed.pathname !== pathname ||
      opened(request, landed.request) ||
      opened(view, landed.view))
  ) {
    setLanded(undefined);
  }
  return landed ? <SpaceMovedBanner /> : null;
}

export function DropMovedNotice() {
  const moved = useSearchParams().get("notice") === "moved";
  useEffect(() => {
    if (!moved) return;
    // On a document load Next patches replaceState in an effect that runs after this one.
    const timer = window.setTimeout(() => {
      const url = new URL(window.location.href);
      if (url.searchParams.get("notice") !== "moved") return;
      url.searchParams.delete("notice");
      // Pass null, not history.state, or Next's router never learns the URL.
      window.history.replaceState(null, "", url);
    }, 0);
    return () => {
      window.clearTimeout(timer);
    };
  }, [moved]);
  return null;
}
