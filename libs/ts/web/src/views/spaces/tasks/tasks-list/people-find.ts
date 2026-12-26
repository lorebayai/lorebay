import type { FilterFind } from "@lorebay/ui/filter-bar";
import type { Translate } from "@lorebay/ui/messages";

/** The people filter's search, with `load` reading the space's people. */
export function peopleFind(t: Translate, load: FilterFind["load"]): FilterFind {
  return {
    label: t("web.taskList.people.find"),
    loading: t("web.taskList.people.loading"),
    more: t("web.taskList.people.more"),
    none: (query) =>
      t("web.taskList.people.none", { query: `\u2068${query}\u2069` }),
    failed: t("web.taskList.people.failed"),
    load,
  };
}
