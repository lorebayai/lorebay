"use client";

import { useTranslations } from "#translator";
import { useState, useTransition } from "react";
import type { GoalHistory, GoalRead } from "../../api/goals";
import { useAppNavigate, useAppRefresh } from "../../shell/navigation";
import {
  sceneRouteHref,
  type SceneNavigation,
} from "../../shell/route-navigation";
import { GoalHistoryView } from "../../views/spaces/goals/goal-page/goal-history-view";
import { readGoalHistoryPageAction } from "../actions/goal";
import { projectGoalHistory } from "./goal-history-projection";
import { projectGoalStatus } from "./goal-projection";
import { usePhone } from "./use-phone";
import { useReadOnReturn } from "./use-read-on-return";

export function GoalHistoryClient({
  namespaceId,
  scene,
  webBase,
  goal,
  history,
  locale,
  timeZone,
}: {
  namespaceId: string;
  scene: SceneNavigation;
  webBase: string;
  goal: GoalRead;
  history: GoalHistory;
  locale: string;
  timeZone: string;
}) {
  const t = useTranslations();
  const navigate = useAppNavigate();
  const refresh = useAppRefresh();
  const phone = usePhone();
  const [selection, setSelection] = useState<string>();
  const [receipt, setReceipt] = useState<string>();
  const [older, setOlder] = useState<GoalHistory>();
  const [failed, setFailed] = useState(false);
  const [pending, startTransition] = useTransition();
  useReadOnReturn(true, refresh);

  const first = history.items;
  const lastNumber = first.at(-1)?.number;
  // Keep older pages only when the refreshed head still joins the loaded history.
  const joined =
    older &&
    lastNumber !== undefined &&
    older.items.some(({ number }) => number === lastNumber)
      ? older
      : undefined;
  const items =
    joined && lastNumber !== undefined
      ? first.concat(joined.items.filter(({ number }) => number < lastNumber))
      : first;
  const cursor = joined ? joined.next_cursor : history.next_cursor;
  const goalHref = sceneRouteHref(webBase, scene, "goal", goal.key);
  const liveHref = sceneRouteHref(webBase, scene, "goal_live", goal.key);
  const spaceHref = sceneRouteHref(webBase, scene, "space");
  const status = projectGoalStatus(t, goal, locale, timeZone);

  function loadMore() {
    if (!cursor || pending) return;
    setFailed(false);
    startTransition(async () => {
      const result = await readGoalHistoryPageAction({
        namespace: namespaceId,
        space: scene.spaceId,
        goal: goal.id,
        cursor,
      }).catch(() => undefined);
      if (
        !result?.ok ||
        result.value.id !== goal.id ||
        result.value.key !== goal.key
      ) {
        setFailed(true);
        if (result && !result.ok && result.code === "not_found.generic")
          refresh();
        return;
      }
      setOlder({ ...result.value, items: items.concat(result.value.items) });
    });
  }

  return (
    <GoalHistoryView
      {...scene}
      navigation={{ ...scene.navigation, onNavigate: navigate }}
      {...projectGoalHistory(t, items, locale, timeZone, {
        hasMore: Boolean(cursor),
        liveHref,
      })}
      webBase={webBase}
      state="ready"
      goalId={goal.id}
      goalKey={goal.key}
      record={{ id: goal.id, key: goal.key, spaceId: scene.spaceId }}
      title={goal.title}
      goalHref={goalHref ?? ""}
      status={{ label: status.word, tone: status.tone ?? "quiet" }}
      phone={phone}
      selection={selection}
      onSelect={(chapter) => {
        setSelection(chapter);
        setReceipt(undefined);
      }}
      onBack={
        spaceHref
          ? () => {
              navigate(spaceHref);
            }
          : undefined
      }
      onCopyChapter={() => {
        setReceipt(t("web.goalPages.history.copied"));
      }}
      receipt={receipt}
      onLoadMore={cursor ? loadMore : undefined}
      loadingMore={pending}
      loadMoreError={failed ? t("web.goalPages.history.loadFailed") : undefined}
    />
  );
}
