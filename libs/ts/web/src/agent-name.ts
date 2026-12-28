import type { Translate } from "@lorebay/ui/messages";
import { personLabel } from "@lorebay/ui/person-label";

export function agentName(
  t: Translate,
  name: string,
  sponsor: { id: string; name: string; former?: boolean } | null | undefined,
  reader: string | undefined,
): string {
  return sponsor?.name && reader && sponsor.id !== reader
    ? t("web.shell.agent.forPerson", {
        person: personLabel(t, sponsor),
        agent: name,
      })
    : name;
}

export function feedAgentName(
  t: Translate,
  lineKind: string,
  name: string,
  sponsor: { id: string; name: string; former?: boolean } | null | undefined,
  reader: string | undefined,
): string {
  return lineKind === "answer" && reader && sponsor?.id === reader
    ? t("web.shell.agent.forYou", { agent: name })
    : agentName(t, name, sponsor, reader);
}
