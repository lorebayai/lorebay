import { foldedWords, foldLetters, formats } from "@lorebay/ui/format";
import type { FilterField } from "@lorebay/ui/filter-bar";
import { useEffect, useMemo, useRef, useState } from "react";
import {
  order,
  type Task,
  type TaskGroup,
} from "../views/spaces/tasks/tasks-list/tasks-list-model";
import {
  orderedTasks,
  type TasksListAddress,
  type TasksListViewProps,
} from "../views/spaces/tasks/tasks-list/tasks-list-view";
import { englishTranslator } from "./translator";
import { peopleFind } from "../views/spaces/tasks/tasks-list/people-find";

const pageSize = 20;
const loadingMs = 120;

function personField(
  names: readonly string[],
  chosen: readonly string[],
): FilterField {
  return {
    id: "sponsor",
    label: "For",
    single: true,
    options: chosen.map((value) => ({ value })),
    find: peopleFind(englishTranslator, (query) => {
      const words = foldedWords(query);
      const compare = formats("en").compare;
      return Promise.resolve({
        items:
          query.trim() && !words.length
            ? []
            : [...new Set(names)]
                .filter((name) => {
                  const folded = foldLetters(name);
                  return words.every((word) => folded.includes(word));
                })
                .sort((a, b) => compare(a, b))
                .map((value) => ({ value })),
        hasMore: false,
      });
    }),
  };
}

function field(
  id: string,
  label: string,
  values: readonly string[],
): FilterField {
  return {
    id,
    label,
    single: true,
    options: [...new Set(values)].map((value) => ({ value })),
  };
}

/** Serves each group a page at a time, as the live list does. The first next page fails. */
export function usePagedTasks(
  tasks: readonly Task[],
  address: TasksListAddress,
  reader: string,
  readerId?: string,
): Pick<TasksListViewProps, "tasks" | "served" | "filterFields"> {
  const { query, sort, filters } = address;
  const matching = orderedTasks(
    tasks,
    { query, sort, filters: { ...filters, group: [] } },
    reader,
    readerId,
  );
  const totals = JSON.stringify(
    Object.fromEntries(
      order.map((key) => [
        key,
        matching.filter(({ group }) => group === key).length,
      ]),
    ),
  );
  // The view goes back to the first page whenever it gets another counts object.
  const counts = useMemo(
    () => JSON.parse(totals) as Record<TaskGroup, number>,
    [totals],
  );
  const [pages, setPages] = useState<Partial<Record<TaskGroup, number>>>({});
  const [paging, setPaging] = useState<{
    kind: "loading" | "failed";
    group: TaskGroup;
  }>();
  const hasFailed = useRef(false);
  const timer = useRef<number>(undefined);
  useEffect(
    () => () => {
      window.clearTimeout(timer.current);
    },
    [],
  );
  const loadedIn = (group: TaskGroup) => (pages[group] ?? 1) * pageSize;
  const loading = paging?.kind === "loading" ? paging.group : undefined;

  return {
    tasks: order.flatMap((key) =>
      matching.filter(({ group }) => group === key).slice(0, loadedIn(key)),
    ),
    served: {
      counts,
      more: new Set(
        order.filter(
          (key) => counts[key] > loadedIn(key) && (!loading || loading === key),
        ),
      ),
      filtered:
        query.trim() !== "" ||
        Object.values(filters).some((values) => values.length > 0),
      loading,
      failed: paging?.kind === "failed" ? paging.group : undefined,
      onMore: (group) => {
        if (loading) return;
        setPaging({ kind: "loading", group });
        timer.current = window.setTimeout(() => {
          if (!hasFailed.current) {
            hasFailed.current = true;
            setPaging({ kind: "failed", group });
            return;
          }
          setPages((value) => ({ ...value, [group]: (value[group] ?? 1) + 1 }));
          setPaging(undefined);
        }, loadingMs);
      },
    },
    filterFields: [
      field(
        "agent",
        "Agent",
        tasks.map(({ agent }) => agent),
      ),
      personField(
        tasks.map(({ sponsor }) => sponsor),
        filters.sponsor ?? [],
      ),
    ],
  };
}
