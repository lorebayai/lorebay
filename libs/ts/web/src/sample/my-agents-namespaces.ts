import { world } from "@lorebay/ui/story-data";
import type { AgentRecord } from "../views/agents/my-agents/model";
import type { MyAgentsViewProps } from "../views/agents/my-agents/my-agents-view";
import { personalSpaceNamespace } from "./personal-space";
import type { PersonalSpaceScope } from "./personal-space-route";

export function personalAgentRoster({
  space,
  listed,
  holder,
  agents,
}: PersonalSpaceScope) {
  return holder.agents.map(({ id, name, reason, harness }): AgentRecord => {
    const membership = listed && agents.find((agent) => agent.id === id);
    return {
      id,
      name,
      harness: "claude-code",
      vendor: harness ?? "Claude Code",
      tone: "tint-1",
      status: "Idle",
      line: reason,
      connection: "live",
      spaces: membership ? [{ ...space, role: membership.role }] : [],
      signsIn: [{ id: "claude-code", tool: "Claude Code", used: "yesterday" }],
    };
  });
}

type NamespaceCounts = NonNullable<MyAgentsViewProps["otherNamespaces"]>;

export function storyNamespaceCounts(
  currentId: string,
  organizationCount: number,
  personalCount: number,
): NamespaceCounts {
  return [
    { slug: world.org.slug, name: world.org.name, count: organizationCount },
    {
      slug: world.me.personal,
      name: personalSpaceNamespace.name,
      count: personalCount,
    },
  ].filter(({ slug }) => slug !== currentId);
}
