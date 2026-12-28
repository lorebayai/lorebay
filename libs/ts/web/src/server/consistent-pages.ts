import "server-only";

export async function readConsistentPages<
  Page extends { items: unknown[]; next_cursor: string | null },
>(
  read: (cursor?: string) => Promise<Page>,
  same: (a: Page, b: Page) => boolean,
) {
  const attempt = async () => {
    const first = await read();
    const items = [...first.items] as Page["items"];
    let cursor = first.next_cursor;
    while (cursor !== null) {
      const next = await read(cursor);
      if (!same(first, next)) return null;
      items.push(...next.items);
      cursor = next.next_cursor;
    }
    return { first, items };
  };
  return (await attempt()) ?? (await attempt());
}
