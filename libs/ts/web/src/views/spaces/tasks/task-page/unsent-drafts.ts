export type UnsentAnswerEntry = {
  id: string;
  words: string;
  title?: string;
};

/** True when a resolved request's own decision ID and trimmed text match the reader's draft. */
export function matchesOwnAnswerResolution(
  resolution:
    | {
        by: { id: string } | null;
        decision: string;
        outcome: string;
      }
    | null
    | undefined,
  reader: string | undefined,
  draft: string,
): boolean {
  return Boolean(
    reader &&
    resolution &&
    resolution.by?.id === reader &&
    resolution.decision === "answer_request" &&
    resolution.outcome.trim() === draft.trim(),
  );
}

/** Filters drafts down to non-blank words that have no live editor, pending write, or confirmed send. */
export function listUnsentAnswers({
  drafts,
  titles,
  activeIds,
  pendingId,
  heldId,
  sentIds,
  reconcilingIds,
}: {
  drafts: Readonly<Record<string, string>>;
  titles?: Readonly<Record<string, string>>;
  activeIds: ReadonlySet<string>;
  pendingId?: string;
  heldId?: string;
  sentIds: ReadonlySet<string>;
  reconcilingIds?: ReadonlySet<string>;
}): UnsentAnswerEntry[] {
  return Object.entries(drafts)
    .filter(
      ([id, text]) =>
        text.trim() !== "" &&
        !activeIds.has(id) &&
        id !== pendingId &&
        id !== heldId &&
        !sentIds.has(id) &&
        !reconcilingIds?.has(id),
    )
    .map(([id, words]) => ({ id, words, title: titles?.[id] }));
}
