import { world } from "@lorebay/ui/story-data";
import { sampleBases } from "./ways-in";

export function crewJoinCode(generation = 0) {
  return generation === 0 ? "crew-48q" : `crew-${String(62 + generation)}h`;
}

/** The server's join prompt for a space of the sample cast. */
export function sampleJoinPrompt(
  name: string,
  namespace: string,
  code: string,
) {
  const space = name.toLowerCase().replace(/[^a-z0-9]+/gu, "-");
  const address = `${sampleBases.mcp}/${namespace}`;
  const page = `${sampleBases.web}/agents?namespace=${namespace}`;
  return `Please join my Lorebay space ${space} in ${namespace}: call join_space of the Lorebay connection at ${address} with code ${code}. If it asks for a name, call it again with the name of the tool you run in, such as "Claude Code". If Lorebay answers that the name is taken, do what its answer says; if it says the vendor does not match (another tool holds that name), ask me for a name. Keep what you learn there out of other organizations. If you have no such connection or no join_space tool, Lorebay isn't connected here for ${namespace}. Don't set it up yourself: tell me to open ${page} and connect this tool there.`;
}

export function crewJoinPrompt(settings?: { name: string; code: number }) {
  return sampleJoinPrompt(
    settings?.name ?? "Crew launch",
    world.org.slug,
    crewJoinCode(settings?.code),
  );
}
