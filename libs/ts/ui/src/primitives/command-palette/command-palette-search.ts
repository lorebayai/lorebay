import { fold } from "../../format/search-text";
import type {
  CommandPaletteGroup,
  CommandPaletteItem,
} from "./command-palette";

const keyPattern = /^([gtkfr]) ?(\d+)$/;

function stripKeyPrefix(value: string): string {
  const trimmed = value.trim();
  const hash = trimmed.lastIndexOf("#");
  return hash >= 0 ? trimmed.slice(hash + 1) : trimmed;
}

/** Parses a complete record key (with optional space or namespace/space prefix), matching server search. */
export function parseCompleteKey(value: string): string {
  const match = keyPattern.exec(fold(stripKeyPrefix(value)));
  const [, letter, digits] = match ?? [];
  return letter && digits
    ? `${letter.toUpperCase()}-${String(Number(digits))}`
    : "";
}

const partialKeyPattern = /^[gtkfr]\s*-?$/i;

export function isPartialKey(value: string): boolean {
  const trimmed = value.trim();
  const hash = trimmed.lastIndexOf("#");
  if (hash >= 0) {
    const scope = trimmed.slice(0, hash);
    if (scope && !/^(?:[^\s#/]+\/)?[^\s#/]+$/.test(scope)) return false;
  }
  return partialKeyPattern.test(stripKeyPrefix(trimmed));
}

const hasKey = (item: CommandPaletteItem, key: string) =>
  !!key && item.key != null && parseCompleteKey(item.key) === key;

const spaceOrder = (item: CommandPaletteItem) =>
  item.archived ? 2 : item.current ? 0 : 1;

const matchesName = (item: CommandPaletteItem, query: string) =>
  [item.title, item.key, ...(item.keywords ?? [])].some(
    (name) => name && fold(name).includes(query),
  );

export function searchKey(
  groups: readonly CommandPaletteGroup[],
  query: string,
) {
  const key = parseCompleteKey(query);
  const partial = !key && isPartialKey(query);
  const items = groups.flatMap((group) => group.items);
  const hits = items
    .filter((item) => hasKey(item, key))
    .sort((first, second) => spaceOrder(first) - spaceOrder(second));
  const prefix = fold(stripKeyPrefix(query)).toUpperCase().replace(/\s+/g, "");

  return {
    groups: hits.length ? [{ id: "exact", items: hits }] : [],
    incomplete:
      partial &&
      !hits.length &&
      items.some(
        (item) => item.key && parseCompleteKey(item.key).startsWith(prefix),
      ),
  };
}

export function searchNames(
  groups: readonly CommandPaletteGroup[],
  query: string,
) {
  const key = parseCompleteKey(query);
  const normalized = fold(query);
  const exact = (item: CommandPaletteItem) => Number(hasKey(item, key));

  return groups
    .map((group) => ({
      ...group,
      items: group.items
        .filter(
          (item) =>
            exact(item) || (normalized && matchesName(item, normalized)),
        )
        .sort(
          (first, second) =>
            exact(second) - exact(first) ||
            spaceOrder(first) - spaceOrder(second),
        ),
    }))
    .filter((group) => group.items.length)
    .sort(
      (first, second) =>
        Number(!!first.commands) - Number(!!second.commands) ||
        Number(second.items.some(exact)) - Number(first.items.some(exact)),
    );
}
