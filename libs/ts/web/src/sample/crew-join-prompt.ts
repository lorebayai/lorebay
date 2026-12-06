import { world } from "@lorebay/ui/story-data";
import { routePath } from "../routes";
import { sampleBases } from "./ways-in";

const annualPlans =
  sampleBases.web.replace(/^https:\/\//u, "") +
  routePath("space", { namespace: "acme", space: "annual-plans" });

export function crewJoinCode(generation = 0) {
  return generation === 0 ? "crew-48q" : `crew-${String(62 + generation)}h`;
}

export function crewJoinPrompt(settings?: { name: string; code: number }) {
  const address = `${sampleBases.mcp}/${world.org.slug}`;
  return [
    `Join ${settings?.name ?? "Crew launch"} in ${world.org.name}. Use ${address} with join code ${crewJoinCode(settings?.code)}. Keep Rowanfield's material out of other organizations.`,
    `If this tool is unsupported, stop and say: “Lorebay doesn't work in this tool; it works in the Claude app, ChatGPT, Claude Code, Codex, Cursor, Copilot CLI, Gemini CLI and other compatible tools. Get Annual plans' join prompt with the connect step for one of them at ${annualPlans} or with \`lorebay space join-prompt annual-plans\`, connect that tool, then paste the prompt there.”`,
    `If Lorebay isn't connected in a supported tool, stop and say: “Lorebay isn't connected in this tool yet. Get Annual plans' join prompt with its connect step at ${annualPlans} or with \`lorebay space join-prompt annual-plans --tool codex\`, connect this tool, then paste the prompt again.”`,
  ].join("\n\n");
}
