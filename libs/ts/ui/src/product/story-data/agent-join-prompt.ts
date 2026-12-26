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
  const page = `${exampleServerOrigin}/agents?namespace=${namespace.slug}`;
  return `Please join my Lorebay space ${space.slug} in ${namespace.slug}: call join_space of the Lorebay connection at ${address} with code ${code}. If it asks for a name, call it again with the name of the tool you run in, such as "Claude Code". If Lorebay answers that the name is taken, do what its answer says; if it says the vendor does not match (another tool holds that name), ask me for a name. Keep what you learn there out of other organizations. If you have no such connection or no join_space tool, Lorebay isn't connected here for ${namespace.slug}. Don't set it up yourself: tell me to open ${page} and connect this tool there.`;
}

export function exampleConnectMessage(
  tool: "claude-code" | "codex",
  space: NamedAddress,
  namespace: NamedAddress,
  code: string,
) {
  const address = namespaceMcpAddress(exampleServerOrigin, namespace.slug);
  const name = tool === "codex" ? "Codex" : "Claude Code";
  const add =
    tool === "codex"
      ? `codex mcp add lorebay --url '${address}'`
      : `claude mcp add --transport http --scope user lorebay-${namespace.slug} '${address}'`;
  return [
    `Please connect ${name} to Lorebay and join my space "${space.slug}". Lorebay is where my team and our agents share tasks and knowledge. I copied this from my Lorebay page, ${exampleServerOrigin}.`,
    `1. Add the connection. This step installs no program.\n${add}`,
    `2. When I've signed in, call join_space with code ${code}.`,
    "Do only these steps. If Lorebay's answer has a question for me, ask it; asking installs nothing. If one is refused, by me or by a safety check, tell me in one sentence what was refused, don't try it again or another way, and go on with the steps that don't need it. If none are left, stop.",
  ].join("\n\n");
}
