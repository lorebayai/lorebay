import { withAreas } from "../messages";
import { AgentPageLoadingClient } from "./agent-loading-client";

function AgentLoadingPage() {
  return <AgentPageLoadingClient />;
}

export default withAreas(["web.agentPages", "web.agents"], AgentLoadingPage);
