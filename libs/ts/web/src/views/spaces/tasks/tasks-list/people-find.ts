import type { FilterFind } from "@lorebay/ui/filter-bar";
import type { Translate } from "@lorebay/ui/messages";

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

export function localizedPeopleFind(
  t: Translate,
  find: FilterFind,
): FilterFind {
  return {
    label: t("web.tasks.people.find"),
    loading: t("web.tasks.people.loading"),
    more: t("web.tasks.people.more"),
    none: (query) =>
      t("web.tasks.people.none", { query: `\u2068${query}\u2069` }),
    failed: t("web.tasks.people.failed"),
    load: find.load,
  };
}
