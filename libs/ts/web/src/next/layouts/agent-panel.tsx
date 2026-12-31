"use client";

import { useTranslations } from "#translator";
import { SidePanel } from "@lorebay/ui/side-panel";
import { useRouter, useSelectedLayoutSegments } from "next/navigation";
import {
  createContext,
  Fragment,
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { FileViewActivity } from "../../views/spaces/files/file-view/file-view-activity";
import styles from "./agent-panel.module.css";

/** Extracts the intercepted agent route segment from `@panel` layout segments, if active. */
export function agentPanelRecord(
  segments: readonly string[],
): string | undefined {
  const intercepted = segments.indexOf("(.)agents");
  return intercepted < 0 ? undefined : segments[intercepted + 1];
}

export const AgentPanelName = createContext<(name?: string) => void>(() => {});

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
  const [named, setNamed] = useState<{ record: string; name: string }>();
  const setName = useCallback(
    (name?: string) => {
      setNamed((current) =>
        record && name
          ? { record, name }
          : current?.record === record
            ? undefined
            : current,
      );
    },
    [record],
  );
  const label = named?.record === record ? named?.name : undefined;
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
        className={styles.panel}
        variant="record"
        open={record !== undefined}
        label={label ?? t("web.shell.agentPanel.title")}
        closeLabel={t("web.shell.agentPanel.close")}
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
          <Fragment key={record}>
            <AgentPanelName value={setName}>{panel}</AgentPanelName>
          </Fragment>
        ) : null}
      </SidePanel>
    </>
  );
}
