import type { FilterFind, FilterOption } from "@lorebay/ui/filter-bar";
import { z } from "zod";

import type { SceneNavigation } from "../../shell/route-navigation";

export const spacePeople = z.object({
  items: z.array(
    z.object({ id: z.string(), username: z.string(), name: z.string() }),
  ),
  more: z.boolean(),
});

/** Reads a space's people for the filter, keeping each option in `known`. */
export function findSpacePeople(
  webBase: string,
  { namespace, spaceId }: SceneNavigation,
  chosen: string | undefined,
  known: Map<string, FilterOption>,
): FilterFind["load"] {
  return async (query, signal) => {
    const search = new URLSearchParams({ namespace, space: spaceId });
    // The route refuses a NUL and more than 200 characters.
    const q = Array.from(query.replaceAll("\0", "")).slice(0, 200).join("");
    if (q) search.set("q", q);
    const base = webBase.replace(/\/+$/u, "");
    const response = await fetch(
      `${base}/web/space-people?${search.toString()}`,
      { signal },
    );
    signal.throwIfAborted();
    // An ended session or a lost space; the field keeps loading while the page reloads.
    if (response.status === 401 || response.status === 404) {
      window.location.reload();
      return new Promise<never>(() => {});
    }
    if (!response.ok) throw new Error("Couldn’t load people.");
    const body: unknown = await response.json();
    signal.throwIfAborted();
    const { items, more } = spacePeople.parse(body);
    const names = items.map(({ name }) => name);
    const options = items.map(({ id, username, name }) => ({
      // An old address may name a person by username, which must still be checked.
      value: username === chosen ? username : id,
      label: name,
      detail:
        names.indexOf(name) === names.lastIndexOf(name) ? undefined : username,
    }));
    for (const option of options) known.set(option.value, option);
    return { items: options, hasMore: more };
  };
}
