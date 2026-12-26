"use client";

import { useSidePanelPhone } from "@lorebay/ui/side-panel";
import { useContext } from "react";

import { FrameContext } from "../../shell/frame-context";
import { AgentView } from "../../views/agents/agent-view/agent-view";
import { usePhone } from "./use-phone";

const emptyReleased = new Set<string>();

function AgentLoadingFrame({
  layout,
  phone,
}: {
  layout: "page" | "panel";
  phone: boolean;
}) {
  const frame = useContext(FrameContext);
  return (
    <AgentView
      phone={phone}
      layout={layout}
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

export function AgentPageLoadingClient() {
  return <AgentLoadingFrame layout="page" phone={usePhone()} />;
}

export function AgentPanelLoadingClient() {
  return <AgentLoadingFrame layout="panel" phone={useSidePanelPhone()} />;
}
