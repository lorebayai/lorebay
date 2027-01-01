export type ChangeSummaryPerson = {
  id: string;
  name: string;
  username?: string;
  organization?: string;
  photo?: string | null;
  isYou?: boolean;
};

export type ChangeSummaryItem = {
  id: string;
  kind: "space" | "private_spaces" | "goal" | "requests";
  label: string;
  count?: number;
  href?: string;
  spaceId?: string;
  spaceName?: string;
  isPrivate?: boolean;
  gainsAccess?: boolean;
};

export type ChangeSummaryRecipient = {
  person: ChangeSummaryPerson;
  items: readonly ChangeSummaryItem[];
};

export function groupChangeRecipients(
  entries: Iterable<readonly [ChangeSummaryPerson, ChangeSummaryItem]>,
) {
  const groups = new Map<
    string,
    { person: ChangeSummaryPerson; items: ChangeSummaryItem[] }
  >();
  for (const [person, item] of entries) {
    const group = groups.get(person.id);
    if (group) group.items.push(item);
    else groups.set(person.id, { person, items: [item] });
  }
  return [...groups.values()];
}
