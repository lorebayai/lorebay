type Identified = { id: string };

/**
 * Moves a person's unsaved order onto a layout saved elsewhere: a save never removes
 * what the person didn't remove, nor brings back what someone else removed.
 */
export function rebase<T extends Identified>(
  base: readonly T[],
  draft: readonly T[],
  current: readonly T[],
  same: (a: T, b: T) => boolean = (a, b) => a === b,
): T[] {
  const before = new Map(base.map((item) => [item.id, item]));
  const now = new Map(current.map((item) => [item.id, item]));
  const kept = draft.flatMap((item) => {
    const old = before.get(item.id);
    if (!old) return [item];
    const saved = now.get(item.id);
    if (!saved) return [];
    return [same(old, item) ? saved : item];
  });
  const drafted = new Set(draft.map(({ id }) => id));
  return [
    ...kept,
    ...current.filter(({ id }) => !before.has(id) && !drafted.has(id)),
  ];
}
