export type UnsentAnswerEntry = {
  id: string;
  words: string;
  title?: string;
};

/** Filters drafts down to non-blank words that have no live editor or accepted send from this page. */
export function listUnsentAnswers({
  drafts,
  titles,
  activeIds,
  heldId,
  sentIds,
}: {
  drafts: Readonly<Record<string, string>>;
  titles?: Readonly<Record<string, string>>;
  activeIds: ReadonlySet<string>;
  heldId?: string;
  sentIds: ReadonlySet<string>;
}): UnsentAnswerEntry[] {
  return Object.entries(drafts)
    .filter(
      ([id, text]) =>
        text.trim() !== "" &&
        !activeIds.has(id) &&
        id !== heldId &&
        !sentIds.has(id),
    )
    .map(([id, words]) => ({ id, words, title: titles?.[id] }));
}
