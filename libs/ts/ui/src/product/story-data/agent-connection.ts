export const exampleServerOrigin = "https://lorebay.example.com";

const marketplace = "https://github.com/lorebayai/lorebay.git";
const exampleServerBuildRef = "main";

export function namespaceMcpAddress(origin: string, slug: string) {
  return `${origin}/mcp/${slug}`;
}

export function examplePluginCommands(address: string) {
  return {
    "claude-code": [
      `claude plugin marketplace add ${marketplace}#${exampleServerBuildRef}`,
      "claude plugin install lorebay@lorebay",
      `claude mcp add --scope user --transport http lorebay '${address}'`,
      "claude mcp login lorebay",
    ].join(" && "),
    codex: [
      `codex plugin marketplace add ${marketplace} --ref ${exampleServerBuildRef}`,
      "codex plugin add lorebay@lorebay",
      `codex mcp add lorebay --url '${address}'`,
    ].join(" && "),
  };
}
