import "server-only";

import { WebApiError } from "../../server/caller";

export async function readLiveChapter<
  T extends { objects: unknown[]; next_cursor: string | null },
>(read: (cursor?: string) => Promise<T>) {
  try {
    const first = await read();
    let cursor = first.next_cursor;
    while (cursor !== null) {
      const page = await read(cursor);
      first.objects.push(...page.objects);
      cursor = page.next_cursor;
    }
    return { ...first, next_cursor: null };
  } catch (error) {
    if (
      error instanceof WebApiError &&
      error.fieldErrors?.some(({ field }) => field === "chapter")
    )
      return null;
    throw error;
  }
}
