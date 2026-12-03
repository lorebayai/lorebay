import type {
  CommandPaletteGroup,
  CommandPaletteItem,
} from "./command-palette";

const normalizeKey = (value: string) => {
  const [, prefix, number = ""] =
    /^([a-z]+)\s*-?\s*(\d*)$/i.exec(value.trim()) ?? [];
  return prefix ? `${prefix.toUpperCase()}-${number}` : "";
};

const hasKey = (item: CommandPaletteItem, key: string) =>
  /\d$/.test(key) && item.key != null && normalizeKey(item.key) === key;

const spaceOrder = (item: CommandPaletteItem) =>
  item.archived ? 2 : item.current ? 0 : 1;

const words = (text: string) =>
  text
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, " ")
    .trim();

const matchesName = (item: CommandPaletteItem, query: string) =>
  [item.title, item.key, ...(item.keywords ?? [])].some(
    (name) => name && words(name).includes(query),
  );

export function searchKey(
  groups: readonly CommandPaletteGroup[],
  query: string,
) {
  const key = normalizeKey(query);
  const items = groups.flatMap((group) => group.items);
  const hits = items
    .filter((item) => hasKey(item, key))
    .sort((first, second) => spaceOrder(first) - spaceOrder(second));

  return {
    groups: hits.length ? [{ id: "exact", items: hits }] : [],
    incomplete:
      !!key &&
      !hits.length &&
      items.some((item) => item.key && normalizeKey(item.key).startsWith(key)),
  };
}

export function searchNames(
  groups: readonly CommandPaletteGroup[],
  query: string,
) {
  const key = normalizeKey(query);
  const normalized = words(query);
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
