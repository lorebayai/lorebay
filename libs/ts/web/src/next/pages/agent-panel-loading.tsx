import { withAreas } from "../messages";
import { AgentPanelLoadingClient } from "./agent-loading-client";

function AgentPanelLoadingPage() {
  return <AgentPanelLoadingClient />;
}

export default withAreas(
  ["web.agentPages", "web.agents"],
  AgentPanelLoadingPage,
);
