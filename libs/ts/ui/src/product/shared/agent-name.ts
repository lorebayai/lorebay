import type { Translate } from "../../../messages";

export interface NamedPerson {
  readonly id?: string | null;
  readonly name?: string | null;
}

export function agentNameForReader(
  t: Translate,
  agent: string,
  person?: NamedPerson | string | null,
  reader?: NamedPerson | string | null,
): string {
  const personId = typeof person === "string" ? undefined : person?.id;
  const personName = (
    typeof person === "string" ? person : person?.name
  )?.trim();
  if (!personName) return agent;
  const readerId = typeof reader === "string" ? undefined : reader?.id;
  const readerName = (
    typeof reader === "string" ? reader : reader?.name
  )?.trim();
  if (personId) {
    if (readerId && personId === readerId) return agent;
  } else if (readerName && personName === readerName) {
    return agent;
  }
  if (agent.startsWith(`${personName}'s `)) return agent;
  return t("ui.shared.agentOf", { person: personName, agent });
}
