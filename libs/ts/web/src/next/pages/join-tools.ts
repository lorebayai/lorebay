import {
  joinPromptToolCodes,
  type JoinPromptAnswer,
  type JoinPromptTool,
} from "../../api/space-settings";
import { routePath } from "../../routes";
import { basedRouteHref } from "../../shell/route-navigation";
import type { JoinTool } from "../../views/agents/join-prompt/join-view";

const toolLabels: Readonly<Record<JoinPromptTool, string>> = {
  "claude-app": "Claude",
  "claude-code": "Claude Code",
  codex: "Codex",
  cursor: "Cursor",
  "copilot-cli": "Copilot CLI",
  "gemini-cli": "Gemini CLI",
  other: "Other compatible tool",
};

export const joinToolCatalog = joinPromptToolCodes.map((code) => ({
  code,
  label: toolLabels[code],
})) as readonly { code: JoinPromptTool; label: string }[];

export function joinToolLabel(code: string): string {
  return joinPromptToolCodes.find((entry) => entry === code)
    ? toolLabels[code as JoinPromptTool]
    : code;
}

const skillAddress =
  /https:\/\/github\.com\/lorebayai\/lorebay\/tree\/\S+\/skill/u;

export function serverAddress(mcpAddress: string, server: string): string {
  const input = server.trim();
  if (!input) return mcpAddress;
  const original = URL.parse(mcpAddress);
  if (!original) return mcpAddress;
  const explicitScheme = /^https?:\/\//iu.test(input);
  const parsed = URL.parse(explicitScheme ? input : `https://${input}`);
  if (!parsed) return mcpAddress;
  if (!explicitScheme && parsed.host === original.host) return mcpAddress;
  return `${parsed.origin}${original.pathname}${original.search}${original.hash}`;
}

export function joinTool(
  code: JoinPromptTool,
  answer: JoinPromptAnswer,
  { namespaceSlug, webBase }: { namespaceSlug: string; webBase: string },
): JoinTool {
  const label = toolLabels[code];
  const address = answer.mcp_address;
  const step = answer.connect_step ?? undefined;
  if (code === "claude-code" || code === "codex")
    return {
      id: code,
      label,
      kind: "message",
      message: answer.connect_message ?? undefined,
      byHand: step,
    };
  if (code === "claude-app") {
    const route =
      basedRouteHref(webBase, "connector", { tool: "claude" }) ??
      routePath("connector", { tool: "claude" });
    return {
      id: code,
      label,
      kind: "chat",
      name: `Lorebay · ${namespaceSlug}`,
      address,
      adminHref: `${route}?namespace=${encodeURIComponent(namespaceSlug)}`,
      // Whatever follows the address in the server's step is the server's own.
      note: step?.split(`MCP address: ${address}`)[1]?.trim() || undefined,
    };
  }
  return {
    id: code,
    label,
    kind: "other",
    address,
    skillHref: step?.match(skillAddress)?.[0],
  };
}
