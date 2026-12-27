import type { AgentPromptKind } from "../../api/agents";
import { basedRouteHref } from "../../shell/route-navigation";

export function fetchAgentPrompt(
  webBase: string,
  namespace: string,
  agent: string,
  kind: AgentPromptKind,
  params?: { task?: string; name?: string },
) {
  const path =
    basedRouteHref(webBase, "home") !== undefined
      ? `${webBase.replace(/\/+$/u, "")}/web/agent-prompt`
      : "/web/agent-prompt";
  const url = new URL(path, window.location.origin);
  url.search = new URLSearchParams({
    namespace,
    agent,
    kind,
    ...params,
  }).toString();
  return fetch(url.href, {
    cache: "no-store",
    headers: { accept: "application/json" },
  });
}
