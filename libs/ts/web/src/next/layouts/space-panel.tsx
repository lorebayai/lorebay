"use client";

import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { SidePanel } from "@lorebay/ui/side-panel";
import {
  useRouter,
  useSearchParams,
  useSelectedLayoutSegments,
} from "next/navigation";
import {
  createContext,
  Fragment,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { decodeSegment } from "../../routes/web-address";
import type {
  KnowledgeFocusRequest,
  KnowledgeFocusStore,
} from "../../views/spaces/knowledge/library/knowledge-view";
import { FileViewActivity } from "../../views/spaces/files/file-view/file-view-activity";

type PanelFile = { id: string; title: string };

const SpacePanelKeptContext = createContext<{
  keptRecord: string | undefined;
  clearKeptRecord: () => void;
  panelOpen: boolean;
  activeFileId: string | undefined;
  activeFilePath: string | undefined;
  reportActiveFile: (file: PanelFile) => void;
  knowledgeFocus: KnowledgeFocusStore | undefined;
}>({
  keptRecord: undefined,
  clearKeptRecord: () => undefined,
  panelOpen: false,
  activeFileId: undefined,
  activeFilePath: undefined,
  reportActiveFile: () => undefined,
  knowledgeFocus: undefined,
});

function decodedFilePath(raw: string): string {
  return raw
    .split("/")
    .map((segment) => decodeSegment(segment))
    .join("/");
}

export function useSpacePanelKept() {
  return useContext(SpacePanelKeptContext);
}

function interceptedRecord(t: Translate, segments: readonly string[]) {
  const index = segments.findIndex((segment) => segment.startsWith("(.)"));
  if (index < 0) return undefined;
  const route = segments[index];
  const rest = segments.slice(index + 1);
  if (rest.length === 0) return undefined;
  if (route === "(.)files") {
    const joined = rest.join("/");
    return {
      key: `file:${joined}`,
      contentKey: joined,
      label: t("web.spaces.spacePanel.fileFallback"),
      kept: undefined,
    };
  }
  const key = rest[0];
  if (!key) return undefined;
  return {
    key: `task:${key}`,
    contentKey: key,
    label: t("web.spaces.spacePanel.taskLabel", { key }),
    kept: key,
  };
}

/** A space's page, with the record its `@panel` slot intercepts open beside it. */
export function SpacePanel({
  children,
  panel,
}: {
  children: ReactNode;
  panel: ReactNode;
}) {
  const t = useTranslations();
  const router = useRouter();
  const parentActive = useContext(FileViewActivity);
  const segments = useSelectedLayoutSegments("panel");
  const active = interceptedRecord(t, segments);
  const version = useSearchParams().get("v");
  // A chosen version starts from the top, not where the last one was scrolled or compared.
  const chosen =
    active?.key.startsWith("file:") && version ? `?v=${version}` : "";
  const panelOpen = active !== undefined;
  const activeFilePath = active?.key.startsWith("file:")
    ? decodedFilePath(active.contentKey)
    : undefined;
  const [reportedFile, setReportedFile] = useState<
    PanelFile & { path: string }
  >();
  const activeFile =
    reportedFile?.path === activeFilePath ? reportedFile : undefined;
  const reportActiveFile = useCallback(
    (file: PanelFile) => {
      if (activeFilePath !== undefined) {
        setReportedFile({ ...file, path: activeFilePath });
      }
    },
    [activeFilePath],
  );
  const knowledgeFocusRef = useRef<KnowledgeFocusRequest | undefined>(
    undefined,
  );
  const knowledgeFocus = useMemo<KnowledgeFocusStore>(
    () => ({
      read: () => knowledgeFocusRef.current,
      write: (request) => {
        knowledgeFocusRef.current = request;
      },
    }),
    [],
  );
  const leaving = useRef(false);
  const [previous, setPrevious] = useState(active);
  const [keptRecord, setKeptRecord] = useState<string>();
  if (active?.key !== previous?.key) {
    setPrevious(active);
    setKeptRecord(active ? undefined : previous?.kept);
  }
  useEffect(() => {
    leaving.current = false;
  }, [active?.key]);
  return (
    <SpacePanelKeptContext.Provider
      value={{
        keptRecord: active ? undefined : keptRecord,
        clearKeptRecord: () => {
          setKeptRecord(undefined);
        },
        panelOpen,
        activeFileId: activeFile?.id,
        activeFilePath,
        reportActiveFile,
        knowledgeFocus,
      }}
    >
      <SidePanel
        pinned
        label={
          activeFile
            ? t("web.spaces.spacePanel.fileLabel", {
                name: `\u2068${activeFile.title}\u2069`,
              })
            : (active?.label ?? t("web.spaces.spacePanel.recordFallback"))
        }
        open={panelOpen}
        onOpenChange={() => {
          // A second press before the panel closes would go back past the page behind it.
          if (leaving.current) return;
          leaving.current = true;
          router.back();
        }}
        contentKey={active && `${active.contentKey}${chosen}`}
        onExpand={() => {
          // Only a document navigation draws an intercepted address as a full page.
          window.location.assign(
            window.location.pathname + window.location.search,
          );
        }}
        list={
          <FileViewActivity value={parentActive && !panelOpen}>
            {children}
          </FileViewActivity>
        }
      >
        <Fragment key={active && `${active.key}${chosen}`}>{panel}</Fragment>
      </SidePanel>
    </SpacePanelKeptContext.Provider>
  );
}
