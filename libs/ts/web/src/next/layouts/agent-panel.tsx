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

const AgentPanelKeptContext = createContext<{
  keptRecord: string | undefined;
  clearKeptRecord: () => void;
}>({
  keptRecord: undefined,
  clearKeptRecord: () => {},
});

/** Tracks the most recently closed intercepted agent panel segment for focus restoration. */
export function useAgentPanelKept() {
  return useContext(AgentPanelKeptContext);
}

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
  const router = useRouter();
  const segments = useSelectedLayoutSegments("panel");
  const record = agentPanelRecord(segments);
  const label = record ? decodeAgentName(record) : undefined;
  const leaving = useRef(false);
  const [previousRecord, setPreviousRecord] = useState(record);
  const [keptRecord, setKeptRecord] = useState<string>();
  if (record !== previousRecord) {
    setPreviousRecord(record);
    setKeptRecord(record ? undefined : previousRecord);
  }
  useEffect(() => {
    leaving.current = false;
  }, [record]);

  return (
    <AgentPanelKeptContext.Provider
      value={{
        keptRecord: record ? undefined : keptRecord,
        clearKeptRecord: () => {
          setKeptRecord(undefined);
        },
      }}
    >
      {children}
      <SidePanel
        variant="record"
        open={record !== undefined}
        label={label ?? "Agent"}
        closeLabel="Close agent"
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
    </AgentPanelKeptContext.Provider>
  );
}
