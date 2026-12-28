"use client";

import { useTranslations } from "#translator";
import type { LoadMoreState } from "@lorebay/ui/load-more";
import { useRouter } from "next/navigation";
import { useRef, useState, type ReactNode } from "react";

import { listTaskOutcomes, type TaskOutcomeItem } from "../../api/tasks";
import {
  sceneRouteHref,
  type SceneNavigation,
} from "../../shell/route-navigation";
import { TaskOutcomesView } from "../../views/spaces/tasks/task-outcomes/task-outcomes-view";
import { usePhone } from "./use-phone";

type OutcomesWindow = {
  source: readonly TaskOutcomeItem[];
  items: TaskOutcomeItem[];
  cursor: string | null;
  readAt: number;
  status: "idle" | "loading" | "failed" | "ended";
};

function initialWindow(
  items: readonly TaskOutcomeItem[],
  cursor: string | null,
  readAt: number,
): OutcomesWindow {
  return {
    source: items,
    items: [...items],
    cursor,
    readAt,
    status: "idle",
  };
}

export function TaskOutcomesClient({
  scene,
  webBase,
  initialItems,
  initialCursor,
  readAt,
  spaceBanner,
}: {
  scene: SceneNavigation;
  webBase: string;
  initialItems: readonly TaskOutcomeItem[];
  initialCursor: string | null;
  readAt: number;
  spaceBanner?: ReactNode;
}) {
  const router = useRouter();
  const t = useTranslations();
  const phone = usePhone();
  const pending = useRef<OutcomesWindow["source"] | undefined>(undefined);
  const [stored, setWindow] = useState(() =>
    initialWindow(initialItems, initialCursor, readAt),
  );
  const current =
    stored.source === initialItems
      ? stored
      : initialWindow(initialItems, initialCursor, readAt);
  if (current !== stored) setWindow(current);

  async function onLoadMore() {
    const { cursor, source } = current;
    if (!cursor || pending.current === source) return;
    pending.current = source;
    setWindow({ ...current, status: "loading" });
    const url = new URL(webBase.replace(/\/+$/u, "") + "/web/task-outcomes");
    url.searchParams.set(
      "namespace",
      scene.navigation.namespaceId ?? scene.namespace,
    );
    url.searchParams.set("space", scene.spaceId);
    url.searchParams.set("cursor", cursor);
    try {
      const response = await fetch(url);
      if (!response.ok) throw new Error(t("web.tasks.outcomes.loadFailed"));
      const page = listTaskOutcomes.answer.parse(await response.json());
      const now = Date.now();
      setWindow((value) => {
        if (value.source !== source) return value;
        const ids = new Set(value.items.map(({ id }) => id));
        return {
          ...value,
          items: [
            ...value.items,
            ...page.items.filter(({ id }) => !ids.has(id)),
          ],
          cursor: page.next_cursor,
          readAt: now,
          status: page.next_cursor ? "idle" : "ended",
        };
      });
    } catch {
      setWindow((value) =>
        value.source === source ? { ...value, status: "failed" } : value,
      );
    } finally {
      if (pending.current === source) pending.current = undefined;
    }
  }

  function onOpenTask(key: string) {
    const href = sceneRouteHref(webBase, scene, "task", key);
    if (href) router.push(href, { scroll: false });
  }

  const loadState: LoadMoreState | undefined =
    current.status === "loading"
      ? "loading"
      : current.status === "failed"
        ? "failed"
        : current.status === "ended"
          ? "end"
          : current.cursor
            ? "more"
            : undefined;

  return (
    <TaskOutcomesView
      scene={scene}
      webBase={webBase}
      items={current.items}
      readAt={current.readAt}
      phone={phone}
      spaceBanner={spaceBanner}
      loadState={loadState}
      onLoadMore={() => {
        void onLoadMore();
      }}
      onOpenTask={onOpenTask}
    />
  );
}
