import type { KindActor } from "@lorebay/ui/kind-mark";
import { personInitials } from "@lorebay/ui/person-initials";
import type { Request } from "./request";

function agentTint(name: string): 1 | 2 | 3 {
  let sum = 0;
  for (const ch of name) sum += ch.codePointAt(0) ?? 0;
  const pick = sum % 3;
  return pick === 0 ? 1 : pick === 1 ? 2 : 3;
}

export function requestActor(
  request: Request,
  actors: Readonly<Record<string, KindActor>>,
): KindActor {
  const known = actors[request.asker];
  if (request.person || known?.type === "person") {
    return {
      ...known,
      name: request.who ?? known?.name ?? request.asker,
      type: "person",
    };
  }
  const isAgent =
    known?.type === "agent" || Boolean(request.askerId || request.askerHarness);
  return {
    ...known,
    name: request.who ?? known?.name ?? request.asker,
    type: known?.type ?? (isAgent ? "agent" : undefined),
    tint: known?.tint ?? (isAgent ? agentTint(request.asker) : undefined),
    harness: known?.harness ?? request.askerHarness,
  };
}

/** The mark of a row in the people list, where `actors` is keyed by recipient. */
export function askerActor(
  request: Request,
  actors: Readonly<Record<string, KindActor>>,
): KindActor {
  const name = request.who ?? request.askerLabel ?? request.asker;
  const known = actors[request.askerId ?? request.asker];
  if (request.person)
    return {
      ...(known?.type === "person" ? known : undefined),
      name,
      type: "person",
    };
  const agent = known?.type === "agent" ? known : undefined;
  return {
    ...agent,
    name,
    type: "agent",
    // `name` can open with the sponsor; the tile letter is the agent's.
    initial: agent?.initial ?? personInitials(request.asker, 1),
    tint: agent?.tint ?? agentTint(request.asker),
    harness: agent?.harness ?? request.askerHarness,
  };
}
