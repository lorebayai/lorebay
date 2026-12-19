import {
  joinPromptToolCodes,
  type JoinPromptAnswer,
  type JoinPromptTool,
} from "../../api/space-settings";
import { routePath } from "../../routes";
import { basedRouteHref } from "../../shell/route-navigation";
import { parseConnectStep } from "../../views/agents/join-prompt/connect-steps";
import type { JoinTool } from "../../views/agents/join-prompt/join-view";

const toolLabels: Readonly<Record<JoinPromptTool, string>> = {
  "claude-app": "Claude app",
  chatgpt: "ChatGPT",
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

function serverAddress(mcpAddress: string, server: string): string {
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

function namespaceSlugFromAddress(address: string): string {
  const parsed = URL.parse(address);
  if (!parsed) return "";
  const segments = parsed.pathname.split("/").filter(Boolean);
  return segments.at(-1) ?? "";
}

function shellCommand(step: string): string | undefined {
  const block = parseConnectStep(step).find(
    (entry) =>
      entry.kind === "code" &&
      ["bash", "sh", "shell"].includes(entry.lang) &&
      entry.text.trim() !== "",
  );
  return block?.kind === "code" ? block.text.trim() : undefined;
}

export function joinTool(
  code: JoinPromptTool,
  answer: JoinPromptAnswer,
  {
    namespaceName,
    webBase,
    server,
  }: { namespaceName: string; webBase: string; server: string },
): JoinTool {
  const label = toolLabels[code];
  const address = serverAddress(answer.mcp_address, server);
  const rawStep = answer.connect_step;
  const step = rawStep ? rawStep.split(answer.mcp_address).join(address) : null;
  if (code === "claude-app" || code === "chatgpt") {
    const app = code === "claude-app" ? "claude" : "chatgpt";
    const route =
      basedRouteHref(webBase, "connector", { tool: app }) ??
      routePath("connector", { tool: app });
    const namespaceSlug = encodeURIComponent(
      namespaceSlugFromAddress(answer.mcp_address),
    );
    return {
      id: code,
      label,
      kind: "chat",
      name: `Lorebay · ${namespaceName}`,
      address,
      adminHref: `${route}?namespace=${namespaceSlug}`,
    };
  }
  if (code === "other") {
    return {
      id: code,
      label,
      kind: "other",
      ...(step ? { steps: step } : {}),
    };
  }
  const command = step ? shellCommand(step) : undefined;
  if (command) {
    return { id: code, label, kind: "coding", command };
  }
  return {
    id: code,
    label,
    kind: "coding",
    ...(step ? { steps: step } : {}),
  };
}
