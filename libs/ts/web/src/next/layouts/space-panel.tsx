"use client";

import { SidePanel } from "@lorebay/ui/side-panel";
import { useRouter, useSelectedLayoutSegments } from "next/navigation";
import { Fragment, useEffect, useRef, type ReactNode } from "react";

/** A space's page, with the record its `@panel` slot intercepts open beside it. */
export function SpacePanel({
  children,
  panel,
}: {
  children: ReactNode;
  panel: ReactNode;
}) {
  const router = useRouter();
  const segments = useSelectedLayoutSegments("panel");
  const intercepted = segments.findIndex((segment) =>
    segment.startsWith("(.)"),
  );
  const record = intercepted < 0 ? undefined : segments[intercepted + 1];
  const leaving = useRef(false);
  useEffect(() => {
    leaving.current = false;
  }, [record]);
  return (
    <SidePanel
      pinned
      label={record ? `Task ${record}` : "Task"}
      open={record !== undefined}
      onOpenChange={() => {
        // A second press before the panel closes would go back past the page behind it.
        if (leaving.current) return;
        leaving.current = true;
        router.back();
      }}
      contentKey={record}
      onExpand={() => {
        // Only a document navigation draws an intercepted address as a full page.
        window.location.assign(
          window.location.pathname + window.location.search,
        );
      }}
      list={children}
    >
      <Fragment key={record}>{panel}</Fragment>
    </SidePanel>
  );
}
