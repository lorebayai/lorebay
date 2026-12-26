import {
  joinPromptToolCodes,
  type JoinPromptAnswer,
  type JoinPromptTool,
} from "../../api/space-settings";
import { isReleased } from "../../capabilities";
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
  antigravity: "Antigravity",
  other: "Other compatible tool",
};

export const joinToolCatalog = joinPromptToolCodes.map((code) => ({
  code,
  label: toolLabels[code],
})) as readonly { code: JoinPromptTool; label: string }[];

export function joinToolLabel(
  code: string,
  t?: (key: "web.connectAi.otherTool") => string,
): string {
  if (code === "other" && t) return t("web.connectAi.otherTool");
  return joinPromptToolCodes.find((entry) => entry === code)
    ? toolLabels[code as JoinPromptTool]
    : code;
}

const skillAddress = /https?:\/\/\S+\/v1\/skill(?=$|\s)/u;

/** Whether what was typed under "Use another server" still names this one. */
export function namesThisServer(mcpAddress: string, server: string): boolean {
  const input = server.trim();
  if (!input) return true;
  const withScheme = /^https?:\/\//iu.test(input);
  const own = URL.parse(mcpAddress);
  const named = URL.parse(withScheme ? input : `https://${input}`);
  if (!own || !named) return false;
  if (named.username || named.password || named.search || named.hash)
    return false;
  const path = named.pathname.replace(/\/+$/u, "");
  const base = own.pathname.split("/").slice(0, -2).join("/");
  return (
    (withScheme ? named.origin === own.origin : named.host === own.host) &&
    (path === "" || path === base || path === own.pathname)
  );
}

export function joinTool(
  code: JoinPromptTool,
  answer: Pick<
    JoinPromptAnswer,
    "mcp_address" | "connect_message" | "connect_step"
  >,
  {
    namespaceSlug,
    webBase,
    released,
    t,
  }: {
    namespaceSlug: string;
    webBase: string;
    released?: ReadonlySet<string>;
    t?: (key: "web.connectAi.otherTool") => string;
  },
): JoinTool {
  const label = joinToolLabel(code, t);
  const address = answer.mcp_address;
  const step = answer.connect_step ?? undefined;
  if (code === "claude-code" || code === "codex" || code === "antigravity")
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
      adminHref: `${route}?namespace=${encodeURIComponent(namespaceSlug)}&id=${address.slice(address.lastIndexOf("/") + 1)}`,
      // Whatever follows the address in the server's step is the server's own.
      note: step?.split(`MCP address: ${address}`)[1]?.trim() || undefined,
    };
  }
  return {
    id: code,
    label,
    kind: "other",
    address,
    skillHref:
      released && !isReleased("web", released)
        ? undefined
        : step?.match(skillAddress)?.[0],
  };
}
