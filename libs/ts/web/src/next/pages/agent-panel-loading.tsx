"use client";

import { useSidePanelPhone } from "@lorebay/ui/side-panel";
import { useContext } from "react";

import { FrameContext } from "../../shell/frame-context";
import { AgentView } from "../../views/agents/agent-view/agent-view";

const emptyReleased = new Set<string>();

/** Client loading fallback rendered inside the `@panel` agent side panel. */
export default function AgentPanelLoading() {
  const frame = useContext(FrameContext);
  return (
    <AgentView
      phone={useSidePanelPhone()}
      layout="panel"
      state="loading"
      released={frame?.frame.released ?? emptyReleased}
      navigation={{
        released: frame?.frame.released ?? emptyReleased,
        restrictedTo: frame?.frame.restrictedTo,
        spaces: frame?.frame.spaces,
        onNavigate: frame
          ? (href) => {
              void frame.navigate?.(href);
            }
          : undefined,
      }}
    />
  );
}
