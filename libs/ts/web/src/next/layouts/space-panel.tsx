"use client";

import { SidePanel } from "@lorebay/ui/side-panel";
import { useRouter, useSelectedLayoutSegments } from "next/navigation";
import {
  createContext,
  Fragment,
  useContext,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";

const SpacePanelKeptContext = createContext<{
  keptRecord: string | undefined;
  clearKeptRecord: () => void;
}>({
  keptRecord: undefined,
  clearKeptRecord: () => undefined,
});

export function useSpacePanelKept() {
  return useContext(SpacePanelKeptContext);
}

function decodeSegment(segment: string) {
  try {
    return decodeURIComponent(segment);
  } catch {
    return segment;
  }
}

function interceptedRecord(segments: readonly string[]) {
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
      label: name ? `File ${name}` : "File",
      kept: undefined,
    };
  }
  const key = rest[0];
  if (!key) return undefined;
  return {
    key: `task:${key}`,
    contentKey: key,
    label: `Task ${key}`,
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
  const router = useRouter();
  const segments = useSelectedLayoutSegments("panel");
  const active = interceptedRecord(segments);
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
      }}
    >
      <SidePanel
        pinned
        label={active?.label ?? "Record"}
        open={active !== undefined}
        onOpenChange={() => {
          // A second press before the panel closes would go back past the page behind it.
          if (leaving.current) return;
          leaving.current = true;
          router.back();
        }}
        contentKey={active?.contentKey}
        onExpand={() => {
          // Only a document navigation draws an intercepted address as a full page.
          window.location.assign(
            window.location.pathname + window.location.search,
          );
        }}
        list={children}
      >
        <Fragment key={active?.key}>{panel}</Fragment>
      </SidePanel>
    </SpacePanelKeptContext.Provider>
  );
}
