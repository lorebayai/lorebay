import { withAreas } from "../messages";
import type { AgentLayout, AgentParams } from "./agent";
import { AgentRoute } from "./agent";
import type { AgentsSearch } from "./agents-data";

function AgentPanelPage({
  params,
  searchParams,
}: {
  params: Promise<AgentParams>;
  searchParams?: Promise<AgentsSearch>;
}) {
  return (
    <AgentRoute
      params={params}
      searchParams={searchParams}
      layout={"panel" satisfies AgentLayout}
    />
  );
}

export default withAreas(
  ["web.agentPages", "agents", "web.connectAi", "requests", "ui.widgets"],
  AgentPanelPage,
);
