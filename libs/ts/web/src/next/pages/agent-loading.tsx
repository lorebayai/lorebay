"use client";

import { useContext } from "react";

import { FrameContext } from "../../shell/frame-context";
import { AgentView } from "../../views/agents/agent-view/agent-view";
import { usePhone } from "./use-phone";

const emptyReleased = new Set<string>();

/** Client loading fallback for the standalone `/agents/[name]` route. */
export default function AgentLoading() {
  const frame = useContext(FrameContext);
  return (
    <AgentView
      phone={usePhone()}
      layout="page"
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
