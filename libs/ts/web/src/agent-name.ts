import type { Translate } from "@lorebay/ui/messages";

export function agentName(
  t: Translate,
  name: string,
  sponsor: { id: string; name: string } | null | undefined,
  reader: string | undefined,
): string {
  return sponsor?.name && reader && sponsor.id !== reader
    ? t("web.shell.agent.forPerson", { person: sponsor.name, agent: name })
    : name;
}
