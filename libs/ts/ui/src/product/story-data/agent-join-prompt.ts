import { exampleServerOrigin, namespaceMcpAddress } from "./agent-connection";

export const exampleJoinCodes = {
  crew: "crew-48q",
  research: "research-92m",
  longNamespaceCrew: "crew-57t",
};

type NamedAddress = { name: string; slug: string };

export function exampleAgentJoinPrompt(
  space: NamedAddress,
  namespace: NamedAddress,
  code: string,
) {
  const address = namespaceMcpAddress(exampleServerOrigin, namespace.slug);
  const page = `${exampleServerOrigin}/${namespace.slug}/${space.slug}`;
  const cli = `lorebay space join-prompt ${space.slug}`;
  const tools =
    "the Claude app, ChatGPT, Claude Code, Codex, Cursor, Copilot CLI, Gemini CLI and other compatible tools";
  return [
    `Join ${space.name} in ${namespace.name}. Call join_space at ${address} with code ${code}. Keep ${namespace.name}'s material out of other organizations.`,
    "Replace <space> with the space's name above.",
    `If unsupported, stop and say: “Lorebay doesn't work here. Use ${tools}. Get <space>'s connect step at ${page} or run ${cli}. Connect, then paste this in that tool.”`,
    `If unconnected to that MCP address, stop. Use its --tool name for <tool> and say: “Lorebay isn't connected in <tool>. Get <space>'s connect step at ${page} or run ${cli} --tool <tool>. Connect, then paste this again.”`,
  ].join("\n\n");
}
