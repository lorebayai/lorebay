import type { FilterFind } from "@lorebay/ui/filter-bar";

/** The people filter's search, with `load` reading the space's people. */
export function peopleFind(load: FilterFind["load"]): FilterFind {
  return {
    label: "Find a person",
    loading: "Loading people…",
    more: "Type a name to find others",
    none: (query) => `No one called “${query}” in this space`,
    failed: "Couldn’t load people.",
    load,
  };
}
