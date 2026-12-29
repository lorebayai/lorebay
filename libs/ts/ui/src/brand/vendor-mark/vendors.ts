import type { ImportedAsset } from "../../imported-asset";
// Provider brand guidelines call for the official marks, unchanged apart from cropping.
import githubBlack from "./github-invertocat-black.svg";
import githubWhite from "./github-invertocat-white.svg";
import googleG from "./google-g.png";
import type { ToolMark } from "./tool-marks";

interface Provider {
  id: string;
  name: string;
  mark: ImportedAsset | { light: ImportedAsset; dark: ImportedAsset };
}

const providers: Readonly<Record<string, Provider>> = {
  google: { id: "google", name: "Google", mark: googleG },
  github: {
    id: "github",
    name: "GitHub",
    mark: { light: githubBlack, dark: githubWhite },
  },
};

interface Tool {
  id: string;
  name: string;
  mark?: ToolMark;
  aliases: readonly string[];
}

const tools: readonly Tool[] = [
  { id: "claude-code", name: "Claude Code", mark: "claude", aliases: [] },
  { id: "claude-app", name: "Claude", mark: "claude", aliases: [] },
  { id: "codex", name: "Codex", mark: "openai", aliases: ["codex cli"] },
  { id: "chatgpt", name: "ChatGPT", mark: "openai", aliases: [] },
  { id: "cursor", name: "Cursor", mark: "cursor", aliases: [] },
  { id: "gemini-cli", name: "Gemini CLI", mark: "gemini", aliases: ["gemini"] },
  { id: "antigravity", name: "Antigravity", mark: "antigravity", aliases: [] },
  {
    id: "copilot-cli",
    name: "Copilot CLI",
    mark: "copilot",
    aliases: ["copilot"],
  },
  { id: "devin", name: "Devin", mark: "devin", aliases: [] },
];

export function findProvider(id: string): Provider | undefined {
  return Object.hasOwn(providers, id) ? providers[id] : undefined;
}

export function findTool(nameOrCode: string): Tool | undefined {
  const key = nameOrCode.trim().toLowerCase();
  const exact = tools.find(
    (entry) =>
      key === entry.id ||
      key === entry.name.toLowerCase() ||
      entry.aliases.some((alias) => key === alias),
  );
  return (
    exact ??
    tools.find((entry) => key.startsWith(`${entry.name.toLowerCase()} `)) ??
    tools.find((entry) =>
      entry.aliases.some((alias) => key.startsWith(`${alias} `)),
    )
  );
}
