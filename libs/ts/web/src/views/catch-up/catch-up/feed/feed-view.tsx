"use client";

import { useTranslations } from "#translator";
import { ActionDialog } from "../../../../shell/dialog-parts";
import { OverlayPresence } from "../../../../shell/overlay-presence";
import type {
  Decide,
  Outcome,
  Request,
} from "../../../spaces/requests/request";
import { InlineDecision } from "../../../spaces/requests/waiting-on-you/inline-decision";
import {
  SpaceNotice,
  type SpaceNoticeData,
} from "../../../spaces/spaces/space-notice";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { PageListState } from "../../../../shell/state-view";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { Button } from "@lorebay/ui/button";
import { Card, CardTitle } from "@lorebay/ui/card";
import { EmptyState } from "@lorebay/ui/empty-state";
import {
  FeedEntry,
  FeedEntryDetails,
  type FeedEntryProps,
} from "@lorebay/ui/feed-card";
import {
  FilterBar,
  type FilterField,
  type FilterSelections,
} from "@lorebay/ui/filter-bar";
import { Menu, MenuTrigger, MenuContent, MenuItem } from "@lorebay/ui/menu";
import { IconButton } from "@lorebay/ui/icon-button";
import { LoadMore } from "@lorebay/ui/load-more";
import { PageHeader } from "@lorebay/ui/page-header";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import { SidePanel } from "@lorebay/ui/side-panel";
import { Skeleton } from "@lorebay/ui/skeleton";
import { Dot } from "@lorebay/ui/space-list";
import { isReleased } from "../../../../capabilities";
import { FrameSpaceScope, FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  followRouteLink,
  routeIsVisible,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import { ChevronRight, Ellipsis } from "lucide-react";
import {
  useContext,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  type ReactNode,
} from "react";
import { useFeedArrivals } from "./feed-arrivals";
import css from "./feed-view.module.css";

export type FeedItem = Omit<FeedEntryProps, "onOpen" | "actions"> & {
  id: string;
  readingVersion?: string;
};
export type FeedDay = { day: string; cards: readonly FeedItem[] };
export type FeedRecord = FeedItem & {
  recordByline: ReactNode;
  decision?: {
    request: Request;
    decide?: Decide;
    outcome?: Outcome;
    onUndo?: () => void;
    waitingLabel: string;
  };
  actions: readonly { label: string; activate: () => void }[];
  target: { href?: string; label: string };
  history?: string;
};
export type FeedViewProps = {
  navigation: RouteNavigation;
  webBase?: string;
  phone: boolean;
  state: "ready" | "loading" | "unknown" | "no-access";
  backLabel: string;
  backHref?: string;
  onBack?: () => void;
  notice?: SpaceNoticeData;
  spaceBanner?: ReactNode;
  scope?: string;
  filter: {
    fields: readonly FilterField[];
    value: FilterSelections;
    onChange: (value: FilterSelections) => void;
    getCount?: (value: FilterSelections) => number;
    phoneOpen?: boolean;
    onOpenChange?: (open: boolean) => void;
    onMore: () => void;
    expanded: boolean;
  };
  days: readonly FeedDay[];
  earlierDays: readonly FeedDay[];
  spaces?: readonly {
    id: string;
    name: string;
    active: boolean;
    mark?: ReactNode;
    unseen: boolean;
    select: () => void;
  }[];
  onSelect: (id?: string) => void;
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
  muted?: {
    label: string;
    open: boolean;
    onOpenChange: (open: boolean) => void;
    items: readonly { id: string; identity: ReactNode; onUnmute: () => void }[];
  };
  selected?: FeedRecord;
  listState?: "empty" | "caught-up" | "no-match";
  receipt?: string;
};

type FeedContinuation =
  { kind: "more" | "loading" | "failed"; load: () => void } | { kind: "end" };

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
      onLoad={() => {
        if (continuation.kind === "end") return;
        beforeLoad?.();
        continuation.load();
      }}
    />
  );
}

export function FeedLoading() {
  const t = useTranslations();
  return (
    <>
      <PageHeader title={t("web.catchUp.feed.title")} />
      <div
        className={css.loading}
        role="status"
        aria-label={t("web.catchUp.feed.loading")}
        aria-busy="true"
      >
        <Skeleton className={css.loadingDate} />
        {[1, 2].map((card) => (
          <Card key={card} className={css.loadingCard} aria-hidden="true">
            <div className={css.loadingHeading}>
              <Skeleton className={css.loadingTile} shape="block" />
              <div>
                <Skeleton className={css.loadingTitle} />
                <Skeleton className={css.loadingDate} />
              </div>
            </div>
            <div className={css.loadingQuote}>
              <Skeleton />
              <Skeleton />
            </div>
            {[1, 2].map((row) => (
              <div className={css.loadingRow} key={row}>
                <Skeleton className={css.loadingActor} shape="block" />
                <Skeleton />
              </div>
            ))}
          </Card>
        ))}
      </div>
    </>
  );
}

function Decision({
  decision,
  phone,
  navigation,
}: {
  decision: NonNullable<FeedRecord["decision"]>;
  phone: boolean;
  navigation: RouteNavigation;
}) {
  const t = useTranslations();
  const { request, decide, outcome, onUndo, waitingLabel } = decision;
  return (
    <Card className={css.decision}>
      <h3>{waitingLabel}</h3>
      <p className={css.asker}>
        <AgentMark name={request.asker} harness={request.askerHarness} nested />
        <span>
          {t.rich("web.catchUp.feed.asksAge", {
            age: request.age,
            value: (chunks) => <bdi>{chunks}</bdi>,
          })}
        </span>
      </p>
      <CardTitle level={3} variant="record">
        {request.question}
      </CardTitle>
      {request.meanwhile && <p dir="auto">{request.meanwhile}</p>}
      {(decide || request.requiresStepUp || request.stepUpHref || outcome) && (
        <InlineDecision
          request={request}
          phone={phone}
          shortcuts={false}
          onDecision={decide ?? (() => undefined)}
          navigation={navigation}
          held={outcome}
          onUndo={onUndo}
        />
      )}
    </Card>
  );
}

export function FeedView(props: FeedViewProps) {
  const t = useTranslations();
  const opener = useRef<HTMLElement>(null);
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
    seen && !!props.onMarkCard && !props.selected,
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
      stream.current?.querySelector<HTMLButtonElement>(
        `[data-feed-card="${CSS.escape(loaded.id)}"] h3 button`,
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
  if (props.state === "loading") return <FeedLoading />;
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

  const { days, earlierDays, earlier, scope, selected, filter } = props;
  const hasCards =
    days.some(({ cards }) => cards.length > 0) ||
    earlierDays.some(({ cards }) => cards.length > 0);
  const rail = !props.phone && hasCards && !selected ? props.spaces : undefined;
  const muted = isReleased("mutes", navigation.released)
    ? props.muted
    : undefined;
  const markAll = seen ? props.onMarkAll : undefined;
  const targetHref = allowedRouteHref(base, navigation, selected?.target.href);
  const historyHref = allowedRouteHref(
    base,
    navigation,
    selected?.history,
    "goal_history",
  );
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
        {cards.map((card) => (
          <div
            key={card.id}
            className={css.streamCard}
            data-feed-card={card.id}
            data-reading-version={card.readingVersion}
            data-unseen={seen && card.unseen ? "" : undefined}
          >
            <FeedEntry
              {...card}
              unseen={seen && card.unseen}
              actions={
                props.onMarkCard && {
                  markSeen: () => {
                    props.onMarkCard?.(card.id);
                  },
                }
              }
              onOpen={(trigger) => {
                opener.current = trigger;
                props.onSelect(card.id);
              }}
            />
          </div>
        ))}
      </section>
    ));
  }

  const list = (
    <div
      className={css.columns}
      data-has-cards={hasCards || undefined}
      data-with-rail={rail ? "" : undefined}
    >
      <div className={css.stream} ref={stream} tabIndex={-1}>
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
        {(props.overflow || !!related?.length) && (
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
              <Button
                variant="ghost"
                size="page-action"
                onClick={() => {
                  filter.onChange({});
                }}
              >
                {t("web.catchUp.feed.clear")}
              </Button>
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
      {rail && (
        <aside
          className={css.rail}
          aria-label={t("web.catchUp.feed.spacesAria")}
        >
          <CardTitle>{t("web.catchUp.feed.spacesToday")}</CardTitle>
          {rail.map(({ id, name, active, mark, unseen, select }) => (
            <Button
              key={id}
              className={css.railAction}
              variant={active ? "secondary" : "ghost"}
              aria-pressed={active}
              onClick={select}
            >
              {mark}
              {name}
              {seen && unseen && (
                <Dot tone="good" word={t("web.catchUp.feed.newDot")} />
              )}
            </Button>
          ))}
        </aside>
      )}
    </div>
  );
  const footer = selected && (targetHref || historyHref) && (
    <div className={css.actions}>
      {targetHref && (
        <Button
          size="page-action"
          variant={
            historyHref || selected.decision?.decide ? "secondary" : "primary"
          }
          render={<a href={targetHref} />}
          onClick={(event) => {
            followRouteLink(event, targetHref, navigation.onNavigate);
          }}
        >
          {selected.target.label}
        </Button>
      )}
      {historyHref && (
        <Button
          size="page-action"
          variant={
            selected.decision?.decide && !selected.decision.outcome
              ? "secondary"
              : "primary"
          }
          render={<a href={historyHref} />}
          onClick={(event) => {
            followRouteLink(event, historyHref, navigation.onNavigate);
          }}
          trailingIcon={ChevronRight}
        >
          {t("web.catchUp.feed.goalHistory")}
        </Button>
      )}
    </div>
  );

  const recordActions = !!selected?.actions.length && (
    <Menu>
      <MenuTrigger
        render={
          <IconButton
            icon={Ellipsis}
            label={t("web.catchUp.feed.changeActions")}
          />
        }
      />
      <MenuContent>
        {selected.actions.map(({ label, activate }) => (
          <MenuItem key={label} onSelect={activate}>
            {label}
          </MenuItem>
        ))}
      </MenuContent>
    </Menu>
  );

  const record = (
    <>
      {selected && (
        <div className={css.record}>
          {!props.phone && (
            <div className={css.recordHeader}>
              <CardTitle variant="record">{selected.title}</CardTitle>
              {recordActions}
            </div>
          )}
          <p>{selected.recordByline}</p>
          <FeedEntryDetails
            {...selected}
            decision={
              selected.decision && (
                <FrameWebBase.Provider value={base}>
                  <Decision
                    decision={selected.decision}
                    phone={props.phone}
                    navigation={navigation}
                  />
                </FrameWebBase.Provider>
              )
            }
          />
        </div>
      )}
    </>
  );
  const pane = {
    open: !!selected,
    onOpenChange: (open: boolean) => {
      if (!open) props.onSelect();
    },
    contentKey: selected?.id,
    label: selected?.title ?? t("web.catchUp.feed.change"),
    closeLabel: t("web.catchUp.feed.closeChange"),
    returnFocus: opener,
    footer,
  };
  return (
    <div className={css.page}>
      <PageHeader
        className={css.header}
        title={t("web.catchUp.feed.title")}
        actions={
          props.phone &&
          markAll && (
            <Button
              variant="ghost"
              size="page-action"
              onClick={markAll}
              disabled={props.markAllDisabled}
            >
              {t("web.catchUp.feed.markAllSeen")}
            </Button>
          )
        }
      />
      {props.spaceBanner}
      {!props.notice && <FrameOfflineNotice />}
      <SpaceNotice notice={props.notice} />
      <div className={css.tools}>
        {props.phone ? (
          <FilterBar
            variant="staged"
            fields={filter.fields}
            value={filter.value}
            onValueChange={filter.onChange}
            defaultOpen={filter.phoneOpen}
            onOpenChange={filter.onOpenChange}
            getResultCount={filter.getCount}
            labels={{
              results: (count) =>
                t("web.catchUp.feed.filterResults", { count }),
            }}
          />
        ) : (
          <>
            <FilterBar
              fields={filter.fields}
              value={filter.value}
              onValueChange={filter.onChange}
              onOpenChange={filter.onOpenChange}
            />
            <Button
              variant="ghost"
              size="sm"
              aria-expanded={filter.expanded}
              onClick={filter.onMore}
            >
              {t("web.catchUp.feed.moreFilters")}
            </Button>
          </>
        )}
        {muted && muted.items.length > 0 && (
          <Button
            size="sm"
            variant="ghost"
            onClick={() => {
              muted.onOpenChange(true);
            }}
          >
            {muted.label}
          </Button>
        )}
        {(arrivals || (!props.phone && markAll)) && (
          <div className={css.readingActions}>
            {arrivals && (
              <div className={css.arrivalSlot}>
                {pending && (
                  <Button
                    size="page-action"
                    disabled={pending.disabled}
                    onClick={(event) => {
                      show(event, pending.show);
                    }}
                  >
                    {pending.label}
                  </Button>
                )}
              </div>
            )}
            {!props.phone && markAll && (
              <Button
                variant="ghost"
                onClick={markAll}
                disabled={props.markAllDisabled}
              >
                {t("web.catchUp.feed.markAllSeen")}
              </Button>
            )}
          </div>
        )}
      </div>
      {props.receipt && <p role="status">{props.receipt}</p>}
      {props.retryRefresh && (
        <div>
          <span role="status">{t("web.catchUp.feed.refreshFailed")}</span>{" "}
          <Button size="sm" variant="ghost" onClick={props.retryRefresh}>
            {t("web.catchUp.feed.tryAgain")}
          </Button>
        </div>
      )}
      {props.phone ? (
        <>
          {list}
          <SidePanel
            {...pane}
            variant="record"
            phoneActions={recordActions || undefined}
          >
            {record}
          </SidePanel>
        </>
      ) : (
        <SidePanel {...pane} className={css.panel} list={list}>
          {record}
        </SidePanel>
      )}
      <OverlayPresence selection={muted?.open ? muted : undefined}>
        {(shown, lifecycle) => (
          <ActionDialog
            {...lifecycle}
            backLabel={t("web.catchUp.feed.backToFeed")}
            title={t("web.catchUp.feed.mutedTitle")}
            phone={props.phone}
            onClose={() => {
              shown.onOpenChange(false);
            }}
          >
            {shown.items.length === 0 && <p>{t("web.catchUp.feed.noMuted")}</p>}
            {shown.items.map(({ id, identity, onUnmute }) => (
              <div className={css.mute} key={id}>
                {identity}
                <Button size="page-action" variant="ghost" onClick={onUnmute}>
                  {t("web.catchUp.feed.unmute")}
                </Button>
              </div>
            ))}
          </ActionDialog>
        )}
      </OverlayPresence>
    </div>
  );
}
