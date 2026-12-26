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

const SpacePanelKeptContext = createContext<{
  keptRecord: string | undefined;
  clearKeptRecord: () => void;
  panelOpen: boolean;
  activeFileId: string | undefined;
  reportActiveFileId: (id: string | undefined) => void;
  reportOpenedFile: (href: string, id: string) => void;
  knowledgeFocus: KnowledgeFocusStore | undefined;
}>({
  keptRecord: undefined,
  clearKeptRecord: () => undefined,
  panelOpen: false,
  activeFileId: undefined,
  reportActiveFileId: () => undefined,
  reportOpenedFile: () => undefined,
  knowledgeFocus: undefined,
});

function normalizedFileKey(raw: string): string {
  return `file:${raw
    .split("/")
    .map((segment) => decodeSegment(segment))
    .join("/")}`;
}

function fileKeyFromHref(href: string): string | undefined {
  const parsed = URL.parse(href, "http://localhost");
  const marker = "/files/";
  const index = parsed?.pathname.lastIndexOf(marker) ?? -1;
  if (!parsed || index < 0) return undefined;
  const rest = parsed.pathname.slice(index + marker.length);
  return rest ? normalizedFileKey(rest) : undefined;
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
    const last = joined.split("/").filter(Boolean).at(-1) ?? "";
    const name = decodeSegment(last);
    return {
      key: `file:${joined}`,
      contentKey: joined,
      label: name
        ? t("web.spaces.spacePanel.fileLabel", { name: `\u2068${name}\u2069` })
        : t("web.spaces.spacePanel.fileFallback"),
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
  const activeFileKey = active?.key.startsWith("file:")
    ? normalizedFileKey(active.contentKey)
    : undefined;
  const [reportedFile, setReportedFile] = useState<{
    key: string;
    id: string;
  }>();
  const [openedFile, setOpenedFile] = useState<{
    key: string;
    id: string;
  }>();
  const activeFileId = activeFileKey
    ? reportedFile?.key === activeFileKey
      ? reportedFile.id
      : openedFile?.key === activeFileKey
        ? openedFile.id
        : undefined
    : undefined;
  const reportActiveFileId = useCallback(
    (id: string | undefined) => {
      if (!activeFileKey) return;
      setReportedFile((prev) =>
        id === undefined
          ? prev?.key === activeFileKey
            ? undefined
            : prev
          : prev?.key === activeFileKey && prev.id === id
            ? prev
            : { key: activeFileKey, id },
      );
    },
    [activeFileKey],
  );
  const reportOpenedFile = useCallback((href: string, id: string) => {
    const key = fileKeyFromHref(href);
    if (!key) return;
    setOpenedFile((prev) =>
      prev?.key === key && prev.id === id ? prev : { key, id },
    );
  }, []);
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
        activeFileId,
        reportActiveFileId,
        reportOpenedFile,
        knowledgeFocus,
      }}
    >
      <SidePanel
        pinned
        label={active?.label ?? t("web.spaces.spacePanel.recordFallback")}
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
