"use client";

import { useTranslations } from "#translator";
import { SidePanel } from "@lorebay/ui/side-panel";
import { useRouter, useSelectedLayoutSegments } from "next/navigation";
import { Fragment, useContext, useEffect, useRef, type ReactNode } from "react";

import { FileViewActivity } from "../../views/spaces/files/file-view/file-view-activity";

/** Extracts the intercepted agent route segment from `@panel` layout segments, if active. */
export function agentPanelRecord(
  segments: readonly string[],
): string | undefined {
  const intercepted = segments.indexOf("(.)agents");
  return intercepted < 0 ? undefined : segments[intercepted + 1];
}

function decodeAgentName(segment: string): string {
  try {
    return decodeURIComponent(segment);
  } catch {
    return segment;
  }
}

/** Overlay side panel hosting intercepted `/agents/[name]` routes inside the app frame. */
export function AgentPanel({
  children,
  panel,
}: {
  children: ReactNode;
  panel?: ReactNode;
}) {
  const t = useTranslations();
  const router = useRouter();
  const parentActive = useContext(FileViewActivity);
  const segments = useSelectedLayoutSegments("panel");
  const record = agentPanelRecord(segments);
  const label = record ? decodeAgentName(record) : undefined;
  const leaving = useRef(false);
  useEffect(() => {
    leaving.current = false;
  }, [record]);

  return (
    <>
      <FileViewActivity value={parentActive && record === undefined}>
        {children}
      </FileViewActivity>
      <SidePanel
        variant="record"
        open={record !== undefined}
        label={label ?? t("web.agents.agentPanel.title")}
        closeLabel={t("web.agents.agentPanel.close")}
        contentKey={record}
        onOpenChange={(nextOpen) => {
          if (nextOpen || leaving.current) return;
          leaving.current = true;
          router.back();
        }}
        onExpand={() => {
          window.location.assign(
            window.location.pathname + window.location.search,
          );
        }}
      >
        {record !== undefined ? (
          <Fragment key={record}>{panel}</Fragment>
        ) : null}
      </SidePanel>
    </>
  );
}
