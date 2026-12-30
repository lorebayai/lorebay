"use client";

import { useLocale, useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { formats } from "@lorebay/ui/format";
import { LoadMore, type LoadMoreState } from "@lorebay/ui/load-more";
import { LtrValue } from "@lorebay/ui/ltr-value";
import type { Translate } from "@lorebay/ui/messages";
import { PageHeader } from "@lorebay/ui/page-header";
import { Row, RowGroup, type Tone } from "@lorebay/ui/space-list";
import { Tag } from "@lorebay/ui/tag";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import type { ReactNode } from "react";

import {
  taskDeclineReasons,
  taskReturnTags,
  type TaskOutcomeItem,
} from "../../../../api/tasks";
import {
  sceneRouteHref,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { PageListState } from "../../../../shell/state-view";
import css from "./task-outcomes-view.module.css";

function outcomeMeta(
  kind: TaskOutcomeItem["kind"],
  t: Translate,
): { label: string; tone: Tone } {
  if (kind === "returned")
    return { label: t("web.tasks.outcomes.kindReturned"), tone: "attention" };
  if (kind === "declined")
    return { label: t("web.tasks.outcomes.kindDeclined"), tone: "quiet" };
  return { label: t("web.tasks.outcomes.kindFailed"), tone: "risk" };
}

function verdictCodeLabel(
  item: TaskOutcomeItem,
  t: Translate,
): string | undefined {
  const returnTag = taskReturnTags.find((tag) => tag === item.reason_code);
  if (item.kind === "returned" && returnTag) {
    return t("web.tasks.taskReview.returnTag", { tag: returnTag });
  }
  const declineReason = taskDeclineReasons.find(
    (reason) => reason === item.reason_code,
  );
  if (item.kind === "declined" && declineReason) {
    return t("web.tasks.taskReview.declineReason", { reason: declineReason });
  }
  return undefined;
}

function ageLabel(locale: string, at: string, now: number): string | undefined {
  const parsed = Date.parse(at);
  if (!Number.isFinite(parsed)) return undefined;
  return formats(locale).age(Math.max(0, Math.floor((now - parsed) / 60_000)));
}

export function TaskOutcomesView({
  scene,
  webBase,
  items,
  readAt,
  phone,
  spaceBanner,
  loadState,
  onLoadMore,
  onOpenTask,
}: {
  scene: SceneNavigation;
  webBase: string;
  items: readonly TaskOutcomeItem[];
  readAt: number;
  phone: boolean;
  spaceBanner?: ReactNode;
  loadState?: LoadMoreState;
  onLoadMore?: () => void;
  onOpenTask?: (key: string) => void;
}) {
  const locale = useLocale();
  const t = useTranslations();
  const allTasksHref = sceneRouteHref(webBase, scene, "tasks") ?? "";
  return (
    <div className={css.page} data-space-phone={phone || undefined}>
      {spaceBanner}
      <PageHeader
        title={t("web.tasks.outcomes.title")}
        actions={
          <Button
            variant="secondary"
            size="sm"
            render={<a href={allTasksHref} />}
          >
            {t("web.tasks.outcomes.allTasks")}
          </Button>
        }
      />
      {items.length === 0 ? (
        <PageListState
          title={t("web.tasks.outcomes.emptyTitle")}
          line={t("web.tasks.outcomes.emptyLine")}
          action={
            allTasksHref
              ? { label: t("web.tasks.outcomes.allTasks"), href: allTasksHref }
              : undefined
          }
        />
      ) : (
        <RowGroup>
          <ul className={css.list}>
            {items.map((item) => {
              const meta = outcomeMeta(item.kind, t);
              const code = verdictCodeLabel(item, t);
              const age = ageLabel(locale, item.at, readAt);
              const href = sceneRouteHref(
                webBase,
                scene,
                "task",
                item.task.key,
              );
              const hasReason = Boolean(code || item.reason);
              return (
                <li key={item.id}>
                  <Row
                    leading={null}
                    wrapReason
                    wholeReason
                    status={meta.label}
                    tone={meta.tone}
                    age={age}
                    href={href}
                    onOpen={
                      onOpenTask && href
                        ? () => {
                            onOpenTask(item.task.key);
                          }
                        : undefined
                    }
                    title={
                      <span className={css.rowTitle}>
                        <VisuallyHidden>
                          <LtrValue>{item.task.key}</LtrValue>{" "}
                        </VisuallyHidden>
                        <bdi>{item.task.title}</bdi>
                        {item.agent && (
                          <span className={css.agent}>
                            <bdi>{item.agent.name}</bdi>
                          </span>
                        )}
                      </span>
                    }
                    reason={
                      <span className={css.reasonBlock}>
                        {code && <Tag truncate={false}>{code}</Tag>}
                        {item.reason ? (
                          <span className={css.reasonText} dir="auto">
                            {item.reason}
                          </span>
                        ) : !hasReason ? (
                          <span className={css.emptyReason}>
                            {t("web.tasks.outcomes.noReason")}
                          </span>
                        ) : null}
                      </span>
                    }
                  />
                </li>
              );
            })}
          </ul>
        </RowGroup>
      )}
      {loadState && onLoadMore && (
        <div className={css.footer}>
          <LoadMore
            state={loadState}
            onLoad={onLoadMore}
            label={t("web.tasks.outcomes.loadMore")}
            loadingLabel={t("web.tasks.outcomes.loadingMore")}
            failedLabel={t("web.tasks.outcomes.loadFailed")}
          />
        </div>
      )}
    </div>
  );
}
