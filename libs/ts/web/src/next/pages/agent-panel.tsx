import type { AgentLayout, AgentParams } from "./agent";
import { AgentRoute } from "./agent";
import type { AgentsSearch } from "./agents-data";

export default function AgentPanelPage({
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
