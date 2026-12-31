"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { CardTitle } from "@lorebay/ui/card";
import { DisplayMenu, type DisplayFilterGroup } from "@lorebay/ui/display-menu";
import { EmptyState } from "@lorebay/ui/empty-state";
import { FeedEntry, type FeedEntryProps } from "@lorebay/ui/feed-card";
import { LoadMore } from "@lorebay/ui/load-more";
import { PageHeader } from "@lorebay/ui/page-header";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { ChevronRight, Ellipsis } from "lucide-react";
import { useContext, useEffectEvent, useLayoutEffect, useRef } from "react";
import { isReleased } from "../../../../capabilities";
import {
  FrameSpaceScope,
  FrameWebBase,
  PhoneHeaderActions,
  PhoneHeaderEnd,
} from "../../../../shell/app-frame";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import {
  allowedRouteHref,
  followRouteLink,
  routeIsVisible,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import { PageListState } from "../../../../shell/state-view";
import {
  SpaceNotice,
  type SpaceNoticeData,
} from "../../../spaces/spaces/space-notice";
import { useFeedArrivals } from "./feed-arrivals";
import { FeedLoading, feedTitle } from "./feed-loading";
import css from "./feed-view.module.css";

export type FeedItem = Omit<
  FeedEntryProps,
  "onOpen" | "actions" | "phone" | "onNavigate"
> & {
  id: string;
  readingVersion?: string;
};
export type FeedDay = { day: string; cards: readonly FeedItem[] };

type FeedContinuation =
  { kind: "more" | "loading" | "failed"; load: () => void } | { kind: "end" };

export type FeedViewProps = {
  navigation: RouteNavigation;
  webBase?: string;
  phone: boolean;
  hidePhoneTitle?: boolean;
  state: "ready" | "loading" | "unknown" | "no-access";
  backLabel: string;
  backHref?: string;
  onBack?: () => void;
  notice?: SpaceNoticeData;
  spaceBanner?: React.ReactNode;
  scope?: string;
  display: {
    filters: readonly DisplayFilterGroup[];
    changed?: boolean;
    onReset?: () => void;
    onOpenChange?: (open: boolean) => void;
  };
  days: readonly FeedDay[];
  earlierDays: readonly FeedDay[];
  onOpenCard?: (id: string) => void;
  onMarkCard?: (id: string) => void;
  onMarkAll?: () => void;
  markAllDisabled?: boolean;
  overflow?: boolean;
  retryRefresh?: () => void;
  emptyAction?: Parameters<typeof PageListState>[0]["action"];
  pending?: {
    label: string;
    show: () => void;
    disabled?: boolean;
    recovery?: boolean;
  };
  earlier?: FeedContinuation;
  more?: FeedContinuation;
  related?: readonly { href: string; label: string }[];
  listState?: "empty" | "caught-up" | "no-match";
  receipt?: string;
};

function FeedMore({
  continuation,
  earlier = false,
  beforeLoad,
}: {
  continuation: FeedContinuation;
  earlier?: boolean;
  beforeLoad?: () => void;
}) {
  const t = useTranslations();
  return (
    <LoadMore
      state={continuation.kind}
      label={
        earlier ? t("web.catchUp.feed.earlier") : t("web.catchUp.feed.loadMore")
      }
      loadingLabel={
        earlier
          ? t("web.catchUp.feed.loadingEarlier")
          : t("web.catchUp.feed.loadingMore")
      }
      failedLabel={
        earlier
          ? t("web.catchUp.feed.earlierFailed")
          : t("web.catchUp.feed.moreFailed")
      }
      endLabel={earlier ? t("web.catchUp.feed.noEarlier") : undefined}
      onLoad={() => {
        if (continuation.kind === "end") return;
        beforeLoad?.();
        continuation.load();
      }}
    />
  );
}

export function FeedView(props: FeedViewProps) {
  const t = useTranslations();
  const inheritedBase = useContext(FrameWebBase);
  const frameSpace = useContext(FrameSpaceScope);
  const base = props.webBase ?? inheritedBase;
  const { navigation } = props;
  const seen = isReleased("seen_state", navigation.released);
  const arrivals =
    isReleased("live", navigation.released) || props.pending?.recovery;
  const pending = arrivals ? props.pending : undefined;
  const { list: stream, show } = useFeedArrivals(
    Boolean(pending),
    seen && Boolean(props.onMarkCard),
    props.phone,
    props.onMarkCard,
  );
  const moreState = props.more?.kind;
  const pagedCards = useRef<ReadonlySet<string>>(undefined);
  const currentCards = useEffectEvent(() =>
    props.days.flatMap(({ cards }) => cards),
  );
  useLayoutEffect(() => {
    if (moreState === "loading") return;
    const before = pagedCards.current;
    pagedCards.current = undefined;
    if (!before || moreState || document.activeElement !== document.body)
      return;
    const cards = currentCards();
    const loaded = cards.find(({ id }) => !before.has(id)) ?? cards.at(-1);
    const title =
      loaded &&
      stream.current?.querySelector<HTMLElement>(
        `[data-feed-card="${CSS.escape(loaded.id)}"] h3 a, [data-feed-card="${CSS.escape(loaded.id)}"] h3 button`,
      );
    (title ?? stream.current)?.focus();
  }, [moreState, stream]);

  if (
    !routeIsVisible(
      navigation,
      props.scope !== undefined || frameSpace ? "space_feed" : "feed",
    )
  )
    return null;
  if (props.state === "loading")
    return <FeedLoading hidePhoneTitle={props.hidePhoneTitle} />;
  if (props.state !== "ready") {
    return (
      <AddressStateView
        state={props.state}
        phone={props.phone}
        backLabel={props.backLabel}
        backHref={allowedRouteHref(base, navigation, props.backHref)}
        onBack={props.backHref === undefined ? props.onBack : undefined}
        onNavigate={props.onBack ?? navigation.onNavigate}
      />
    );
  }

  const { days, earlierDays, earlier, scope, display } = props;
  const hasCards =
    days.some(({ cards }) => cards.length > 0) ||
    earlierDays.some(({ cards }) => cards.length > 0);
  const markAll = seen ? props.onMarkAll : undefined;
  const related = props.related?.flatMap(({ href, label }) => {
    const links = allowedRouteHref(base, navigation, href, [
      "feed",
      "space_feed",
    ]);
    return links ? [{ href: links, label }] : [];
  });

  function dayGroups(groups: readonly FeedDay[]) {
    return groups.map(({ day, cards }) => (
      <section key={day} className={css.day} aria-label={day}>
        <CardTitle>{day}</CardTitle>
        {cards.map((card) => {
          const targetHref = allowedRouteHref(
            base,
            navigation,
            card.targetHref,
          );
          const question =
            card.question &&
            (() => {
              const href = allowedRouteHref(
                base,
                navigation,
                card.question.href,
              );
              return href ? { label: card.question.label, href } : undefined;
            })();
          const results = card.results?.map((result) => ({
            ...result,
            href: allowedRouteHref(base, navigation, result.href),
          }));
          return (
            <div
              key={card.id}
              className={css.streamCard}
              data-feed-card={card.id}
              data-reading-version={card.readingVersion}
              data-unseen={seen && card.unseen ? "" : undefined}
            >
              <FeedEntry
                {...card}
                phone={props.phone}
                targetHref={targetHref}
                question={question}
                results={results}
                unseen={seen && card.unseen}
                onOpen={() => {
                  props.onOpenCard?.(card.id);
                }}
                onNavigate={navigation.onNavigate}
                actions={
                  props.onMarkCard
                    ? {
                        markSeen: () => {
                          props.onMarkCard?.(card.id);
                        },
                      }
                    : undefined
                }
              />
            </div>
          );
        })}
      </section>
    ));
  }

  const displayMenu = (
    <DisplayMenu
      presentation={props.phone ? "sheet" : "popover"}
      iconOnly={props.phone}
      triggerIcon={props.phone ? Ellipsis : undefined}
      triggerLabel={t("web.catchUp.feed.display")}
      filters={display.filters}
      changed={display.changed}
      onReset={display.onReset}
      onOpenChange={display.onOpenChange}
      onMarkAllRead={markAll}
      markAllLabel={markAll ? t("web.catchUp.feed.markAllSeen") : undefined}
      markAllDisabled={props.markAllDisabled}
    />
  );

  const emptyPage =
    (props.listState === "empty" || props.listState === "caught-up") &&
    !hasCards &&
    !props.overflow &&
    !related?.length &&
    !props.more &&
    !pending;

  const showDisplay = display.filters.length > 0 || Boolean(markAll);
  const arrivalsButton = arrivals && !emptyPage && pending && (
    <Button
      size="page-action"
      disabled={pending.disabled}
      onClick={(event) => {
        show(event, pending.show);
      }}
    >
      {pending.label}
    </Button>
  );

  return (
    <div className={css.page} data-empty={emptyPage || undefined}>
      {props.hidePhoneTitle ? (
        <VisuallyHidden render={<h1 />}>{feedTitle(t)}</VisuallyHidden>
      ) : (
        <PageHeader
          className={css.header}
          title={feedTitle(t)}
          actions={
            !props.phone && (arrivalsButton || showDisplay) ? (
              <div className={css.headerActions}>
                {arrivalsButton}
                {showDisplay && displayMenu}
              </div>
            ) : undefined
          }
        />
      )}
      {props.phone &&
        showDisplay &&
        (props.scope !== undefined ? (
          <PhoneHeaderActions>{displayMenu}</PhoneHeaderActions>
        ) : (
          <PhoneHeaderEnd>{displayMenu}</PhoneHeaderEnd>
        ))}
      {props.phone && arrivalsButton && (
        <div className={css.phoneArrivals}>{arrivalsButton}</div>
      )}
      {props.spaceBanner}
      {!props.notice && <FrameOfflineNotice />}
      <SpaceNotice notice={props.notice} />
      {props.receipt && <p role="status">{props.receipt}</p>}
      {props.retryRefresh && (
        <div className={css.retryRow}>
          <span role="status">{t("web.catchUp.feed.refreshFailed")}</span>
          <Button size="sm" variant="ghost" onClick={props.retryRefresh}>
            {t("web.catchUp.feed.tryAgain")}
          </Button>
        </div>
      )}
      <div
        className={css.stream}
        ref={stream}
        tabIndex={-1}
        data-list-keys="[data-feed-card]"
        data-list-opener="h3 a, h3 button"
      >
        {dayGroups(days)}
        {props.more && (
          <FeedMore
            continuation={props.more}
            beforeLoad={() => {
              pagedCards.current = new Set(
                days.flatMap(({ cards }) => cards.map(({ id }) => id)),
              );
            }}
          />
        )}
        {(props.overflow || Boolean(related?.length)) && (
          <section aria-label={t("web.catchUp.feed.moreInSpaces")}>
            <CardTitle>{t("web.catchUp.feed.moreInSpaces")}</CardTitle>
            <div className={css.relatedLinks}>
              {related?.map(({ href, label }) => (
                <Button
                  key={href}
                  render={<a href={href} />}
                  onClick={(event) => {
                    followRouteLink(event, href, navigation.onNavigate);
                  }}
                  variant="ghost"
                  size="page-action"
                  trailingIcon={ChevronRight}
                >
                  {label}
                </Button>
              ))}
            </div>
          </section>
        )}
        {props.listState === "no-match" && (
          <EmptyState
            reason="filtered"
            title={<span role="status">{t("web.catchUp.feed.noMatch")}</span>}
            description={null}
            action={
              display.onReset && (
                <Button
                  variant="ghost"
                  size="page-action"
                  onClick={display.onReset}
                >
                  {t("web.catchUp.feed.clear")}
                </Button>
              )
            }
          />
        )}
        {props.listState === "empty" && (
          <PageListState
            title={t("web.catchUp.feed.emptyTitle")}
            line={t("web.catchUp.feed.emptyLine")}
            action={props.emptyAction}
          />
        )}
        {props.listState === "caught-up" && (
          <div
            className={css.stream}
            data-earlier-adjacent={
              earlier && !earlierDays.length ? "" : undefined
            }
          >
            <EmptyState
              className={earlierDays.length ? css.caughtWithEarlier : undefined}
              reason="seal"
              sealPose="approved"
              title={
                scope
                  ? t.rich("web.catchUp.feed.caughtUpScope", {
                      scope,
                      value: (chunks) => <bdi>{chunks}</bdi>,
                    })
                  : t("web.catchUp.feed.caughtUp")
              }
              description={null}
            />
            {dayGroups(earlierDays)}
            {earlier && <FeedMore continuation={earlier} earlier />}
          </div>
        )}
      </div>
    </div>
  );
}
