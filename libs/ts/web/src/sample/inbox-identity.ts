import type { KindActor } from "@lorebay/ui/kind-mark";
import type { ProvenanceSegment } from "@lorebay/ui/provenance-line";
import { agent, world } from "@lorebay/ui/story-data";
import type { Request } from "../views/spaces/requests/request";
import { byline, updates } from "./inbox";

const people = Object.fromEntries(
  world.people.map(({ name }) => [name, { name, type: "person" } as const]),
);

export function inboxStoryIdentity<T extends Request>(
  requests: readonly T[],
  reader: string = world.me.name,
  assignmentNote?: (request: T) => string | undefined,
) {
  const actors: Record<string, KindActor> = {
    ...people,
    Rowanfield: { name: world.org.name, type: "org" },
    Lorebay: { name: "Lorebay", type: "org" },
    You: { name: reader, type: "person" },
  };
  for (const { actor: name } of updates) {
    const entry = name && agent(name);
    if (name && entry)
      actors[name] = {
        name,
        type: "agent",
        tint: entry.tint,
        harness: entry.harness,
      };
  }
  const provenance: Record<string, readonly ProvenanceSegment[]> = {};
  for (const request of requests) {
    const actor = agent(request.asker);
    let author: ProvenanceSegment = { kind: "text", text: request.asker };
    if (actor) {
      actors[request.asker] = {
        name: request.asker,
        type: "agent",
        tint: actor.tint,
        harness: actor.harness,
      };
      const by = byline(request.asker);
      author = { ...by, forName: request.askerSponsor ?? by.forName };
    }
    const note = assignmentNote?.(request);
    provenance[request.id] = note
      ? [author, { kind: "text", text: note }]
      : [author];
  }
  return { actors, provenance };
}
