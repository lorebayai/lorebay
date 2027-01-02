"use client";

import { useTranslations } from "#translator";
import { SpaceNotice, type SpaceNoticeData } from "../../spaces/space-notice";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { Notice } from "@lorebay/ui/notice";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { copyText } from "../../../../shell/copy-text";
import { Button } from "@lorebay/ui/button";
import { EmptyState } from "@lorebay/ui/empty-state";
import {
  GoalHistoryList,
  type GoalHistoryChapter,
  type GoalHistoryListProps,
} from "@lorebay/ui/goal-history-list";
import { PageHeader } from "@lorebay/ui/page-header";
import { Skeleton } from "@lorebay/ui/skeleton";
import { Separator } from "@lorebay/ui/separator";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import type { StateChipTone } from "@lorebay/ui/state-chip";
import { Dot } from "@lorebay/ui/space-list";
import { ArrowLeft } from "lucide-react";
import { useContext, useState, type ReactNode, type Ref } from "react";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  followRouteLink,
  sceneScopeKey,
  sceneRouteHref,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import css from "./goal-history-view.module.css";

export type {
  ChapterActor,
  GoalHistoryChapter,
} from "@lorebay/ui/goal-history-list";

export type GoalHistoryViewProps = SceneNavigation & {
  goalKey: string;
  goalId: string;
  phone?: boolean;
  selection?: string;
  onSelect: (chapter?: string) => void;
  initialChapterRef?: Ref<HTMLButtonElement>;
  onCopyChapter: (href: string) => void;
  receipt?: string;
  notice?: SpaceNoticeData;
  spaceBanner?: ReactNode;
  onBack?: () => void;
} & (
    | { state: "loading" | "unknown" | "no-access" }
    | { state: "error"; onRetry: () => void }
    | ({
        state: "ready";
        onLoadMore?: () => void;
        loadingMore?: boolean;
        loadMoreError?: string;
        record: { id: string; spaceId: string; key: string };
        title: string;
        goalHref: string;
        status: { label: string; tone: StateChipTone | "quiet" };
      } & Pick<GoalHistoryListProps, "count" | "recent" | "earlier">)
  );

export function GoalHistoryView(props: GoalHistoryViewProps) {
  const t = useTranslations();
  const frameBase = useContext(FrameWebBase);
  const scope = sceneScopeKey(props, props.goalId);
  const [manual, setManual] = useState<{
    scope: string;
    href: string;
    value: string;
  }>();
  const [manualAttempt, setManualAttempt] = useState(0);
  const base = props.webBase ?? frameBase;
  const { navigation, spaceId, goalKey } = props;
  if (!sceneRouteHref(base, props, "goal_history", goalKey))
    return <AddressStateView state="no-access" phone={props.phone} />;
  const back = sceneRouteHref(base, props, "space") ? props.onBack : undefined;
  if (props.state === "loading")
    return <GoalHistoryLoading phone={props.phone} />;
  if (props.state === "error")
    return (
      <AddressStateView
        state="error"
        phone={props.phone}
        onRetry={props.onRetry}
      />
    );
  if (props.state !== "ready") {
    return (
      <AddressStateView
        state={props.state}
        phone={props.phone}
        backLabel={t("web.goalPages.history.backToSpaces")}
        onBack={back}
      />
    );
  }

  if (
    props.record.id !== props.goalId ||
    props.record.spaceId !== spaceId ||
    props.record.key !== goalKey
  )
    return (
      <AddressStateView state="no-access" phone={props.phone} onBack={back} />
    );
  const chapterHref = (href: string) =>
    allowedRouteHref(base, navigation, href, "goal_live", {
      spaceId,
      params: { key: goalKey },
    });
  const eventHref = (href: string) =>
    allowedRouteHref(base, navigation, href, undefined, { spaceId });
  const project = (chapter: GoalHistoryChapter): GoalHistoryChapter => ({
    ...chapter,
    href: chapterHref(chapter.href) ?? "",
    events: chapter.events.map((event) => ({
      ...event,
      href: eventHref(event.href) ?? "",
    })),
  });
  const recent = props.recent.map(project);
  const earlier = props.earlier.map((group) => ({
    ...group,
    chapters: group.chapters.map(project),
  }));
  const hasChapters =
    recent.length > 0 || earlier.some(({ chapters }) => chapters.length > 0);
  const copyFallback = (chapter: GoalHistoryChapter) =>
    manual && manual.scope === scope && manual.href === chapter.href ? (
      <ManualCopy
        key={manualAttempt}
        className={css.manualCopy}
        hidden={chapter.id !== props.selection}
        label={t("web.goalPages.history.chapterLinkManual")}
        value={manual.value}
      />
    ) : undefined;
  const goalHref = allowedRouteHref(base, navigation, props.goalHref, "goal", {
    spaceId,
    params: { key: goalKey },
  });
  const backToGoal = goalHref && (
    <Button
      className={hasChapters ? css.back : undefined}
      variant={hasChapters ? "ghost" : "primary"}
      size={hasChapters ? (props.phone ? "touch" : "page-action") : "lg"}
      leadingIcon={hasChapters ? ArrowLeft : undefined}
      render={<a href={goalHref} />}
      onClick={(event) => {
        followRouteLink(event, goalHref, navigation.onNavigate);
      }}
    >
      {t("web.goalPages.history.backToGoal")}
    </Button>
  );
  return (
    <div className={css.page} data-phone-header={props.phone ? "" : undefined}>
      {hasChapters && (
        <>
          {backToGoal}
          <PageHeader
            title={props.title}
            description={
              <Dot
                tone={
                  props.status.tone === "off" || props.status.tone === "risk"
                    ? "attention"
                    : props.status.tone === "on"
                      ? "good"
                      : undefined
                }
                word={props.status.label}
              />
            }
          />
        </>
      )}
      {props.spaceBanner}
      {props.notice && (
        <div className={css.notice}>
          <SpaceNotice notice={props.notice} />
        </div>
      )}
      {hasChapters ? (
        <GoalHistoryList
          count={props.count}
          recent={recent}
          earlier={earlier}
          selected={props.selection}
          onSelect={props.onSelect}
          renderCopyFallback={copyFallback}
          onCopyChapter={(address) => {
            const href = chapterHref(address);
            if (!href) return;
            const value = new URL(href, document.baseURI).href;
            void copyText(value).then(
              () => {
                setManual(undefined);
                props.onCopyChapter(href);
              },
              () => {
                setManualAttempt((attempt) => attempt + 1);
                setManual({ scope, href, value });
              },
            );
          }}
          initialChapterRef={props.initialChapterRef}
        />
      ) : (
        <EmptyState
          className={css.empty}
          reason="seal"
          headingLevel={1}
          title={t("web.goalPages.history.emptyTitle")}
          description={t("web.goalPages.history.emptyLine")}
          action={backToGoal}
        />
      )}
      {props.loadMoreError && (
        <Notice role="alert" tone="warning">
          {props.loadMoreError}
        </Notice>
      )}
      {props.onLoadMore && (
        <Button
          className={css.loadMore}
          variant="secondary"
          size="touch"
          onClick={props.onLoadMore}
          aria-disabled={props.loadingMore}
        >
          {props.loadingMore
            ? t("web.goalPages.history.loadingLabel")
            : t("web.goalPages.history.loadEarlier")}
        </Button>
      )}
      <span role="status">
        {manual?.scope === scope ? undefined : props.receipt}
      </span>
    </div>
  );
}

export function GoalHistoryLoading({ phone }: { phone?: boolean }) {
  const t = useTranslations();
  return (
    <div
      className={css.page}
      data-loading=""
      data-phone-header-pending={phone ? "" : undefined}
      aria-busy="true"
      role="status"
      aria-label={t("web.goalPages.history.loadingLabel")}
    >
      <VisuallyHidden render={<h1 />}>
        {t("web.goalPages.history.heading")}
      </VisuallyHidden>
      <Skeleton className={css.titlePlaceholder} />
      <div className={css.loadingChapters}>
        <Skeleton className={css.chapterTitle} />
        {[1, 2, 3].map((index) => (
          <div className={css.chapterPlaceholder} key={index}>
            <Separator className={css.chapterRule} aria-hidden="true" />
            <Skeleton className={css.chapterLine} />
          </div>
        ))}
      </div>
    </div>
  );
}
