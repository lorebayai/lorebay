"use client";

import { ActionDialog } from "../../../../shell/dialog-parts";
import { OverlayPresence } from "../../../../shell/overlay-presence";
import {
  needsStepUp,
  type Decide,
  type Outcome,
  type Request,
} from "../../requests/request";
import { requestTargetHref } from "../../requests/request-target";
import { isReleased } from "../../../../release";
import { routePath, type RouteId } from "../../../../routes";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  motionDuration,
  motionReduced,
  observeMotionReduction,
} from "../../../../shell/list-motion";
import {
  allowedRouteHref,
  followRouteLink,
  routeIsVisible,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import { PeoplePanel } from "../../requests/waiting-on-people/waiting-on-people-view";
import { InlineDecision } from "../../requests/waiting-on-you/inline-decision";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { Avatar, AvatarFallback } from "@lorebay/ui/avatar";
import { CheckPipsTrack, type CheckPipState } from "@lorebay/ui/check-pips";
import { Rows } from "@lorebay/ui/widget-content";
import { Button } from "@lorebay/ui/button";
import { Card } from "@lorebay/ui/card";
import { Dock } from "@lorebay/ui/dock";
import { IconButton } from "@lorebay/ui/icon-button";
import { Link } from "@lorebay/ui/link";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { PageHeader } from "@lorebay/ui/page-header";
import { SetupCard, type SetupCardProps } from "@lorebay/ui/setup-card";
import { SidePanel } from "@lorebay/ui/side-panel";
import { Skeleton } from "@lorebay/ui/skeleton";
import { Tray } from "@lorebay/ui/tray";
import { Tile, type TileProps } from "@lorebay/ui/tile";
import { WidgetFrame } from "@lorebay/ui/widget-frame";
import { WidgetPage } from "@lorebay/ui/widget-grid";
import {
  useContext,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ComponentProps,
  type ReactNode,
  type RefObject,
} from "react";
import { createPortal } from "react-dom";
import { Ellipsis, Tag } from "lucide-react";
import { SpaceNotice, type SpaceNoticeData } from "../space-notice";
import css from "./space-overview-view.module.css";

import { useSpaceLayout, type SpaceLayout } from "../space-layout-editor";
import {
  OverviewWidgetBody,
  OverviewWidgetFrame,
  scopeOverviewWidget,
  overviewAnswerKey,
  type OverviewWidget,
} from "./overview-widgets";
export type { OverviewWidget } from "./overview-widgets";
export type SpaceOverviewViewProps = {
  navigation: RouteNavigation;
  webBase?: string;
  namespace: string;
  spaceId: string;
  spaceSlug: string;
  revision?: string | number;
  phone: boolean;
  state: "ready" | "loading" | "unknown" | "no-access";
  title: string;
  mark: TileProps;
  counts?: ReactNode;
  headline?: string;
  notice?: SpaceNoticeData;
  layout: SpaceLayout;
  widgets: Readonly<Record<string, OverviewWidget | undefined>>;
  setup?: Omit<
    SetupCardProps,
    "focusAfterExit" | "setupCardLine" | "goalHref" | "connectHref"
  >;
  setupInvite?: { href: string; showInPeopleCount: boolean };
  onDismissSetup?: () => void;
  sample?: {
    title: string;
    owner: { name: string; initial: string };
    health: string;
    checks: readonly CheckPipState[];
  };
  suggestion?: ReactNode;
  waiting?: {
    request: Request;
    chatHint?: string;
    actor: ReactNode;
    inLayout: boolean;
    open: boolean;
    onOpenChange: (open: boolean) => void;
    decide: Decide;
    outcome?: Outcome;
    onUndo?: () => void;
  };
  record?: {
    title: string;
    widgetKind?: string;
    people?: Pick<
      ComponentProps<typeof PeoplePanel>,
      "records" | "spaces" | "actors" | "view"
    >;
    body?: ReactNode;
    footer?: ReactNode;
  };
  onCloseRecord: () => void;
  receipt?: string;
  footer?: ReactNode;
  phoneFooter?: HTMLElement | null;
};

const loadingSections = [
  "goals",
  "waiting",
  "agents",
  "results",
  "knowledge",
  "feed",
];

function LoadingOverview({ title, phone }: { title: string; phone: boolean }) {
  const placeholder = (kind: string) => (
    <Tray key={kind} className={css.loadingTray} data-section={kind}>
      <Skeleton className={css.loadingTrayTitle} />
      <Skeleton className={css.loadingSheet} shape="sheet" />
    </Tray>
  );
  return (
    <div
      className={css.loading}
      role="status"
      aria-busy="true"
      aria-label="Loading Overview"
    >
      <PageHeader title={title} variant="list" />
      <Skeleton className={css.loadingSummary} />
      <div className={css.loadingGrid} data-phone={phone || undefined}>
        {phone
          ? loadingSections.map(placeholder)
          : [0, 1].map((column) => (
              <div className={css.loadingColumn} key={column}>
                {loadingSections
                  .filter((_, index) => index % 2 === column)
                  .map(placeholder)}
              </div>
            ))}
      </div>
    </div>
  );
}

function OverviewSetup({
  setup,
  goalHref,
  connectHref,
  invite,
  focusAfterExit,
}: {
  setup: NonNullable<SpaceOverviewViewProps["setup"]>;
  goalHref: string;
  connectHref: string;
  invite?: ReactNode;
  focusAfterExit: RefObject<HTMLElement | null>;
}) {
  const box = useRef<HTMLDivElement>(null);
  const expanded = useRef(false);
  const complete = setup.step === "complete";
  const [hidden, setHidden] = useState(setup.defaultHidden ?? false);
  useLayoutEffect(() => {
    const element = box.current;
    if (!element) return;
    if (!complete) {
      expanded.current = true;
      delete element.dataset.complete;
      return;
    }
    const settle = () => {
      element.dataset.complete = "";
    };
    const duration =
      expanded.current && !hidden && !motionReduced()
        ? motionDuration(getComputedStyle(element), "--duration-slow")
        : 0;
    if (!duration) {
      settle();
      return;
    }
    const timer = window.setTimeout(finish, duration);
    const stopWatching = observeMotionReduction(finish);
    function cancel() {
      window.clearTimeout(timer);
      stopWatching();
    }
    function finish() {
      cancel();
      settle();
    }
    return cancel;
  }, [complete, hidden]);

  return (
    <div className={css.setupSlot} ref={box} data-hidden={hidden || undefined}>
      <SetupCard
        {...setup}
        goalHref={goalHref}
        connectHref={connectHref}
        focusAfterExit={focusAfterExit}
        onHiddenChange={(hidden) => {
          setHidden(hidden);
          setup.onHiddenChange?.(hidden);
        }}
      />
      {!hidden && !complete && invite}
    </div>
  );
}

export function SpaceOverviewView(props: SpaceOverviewViewProps) {
  const inheritedBase = useContext(FrameWebBase);
  const base = props.webBase ?? inheritedBase;
  const { navigation, namespace, spaceId, spaceSlug } = props;
  if (
    !isReleased("overview", navigation.released) ||
    !routeIsVisible(navigation, "space") ||
    navigation.namespace !== namespace
  )
    return null;
  const params = { namespace, space: spaceSlug };
  const allowed = allowedRouteHref(
    base,
    navigation,
    routePath("space", params),
    "space",
    { spaceId, params },
  );
  const backHref = allowedRouteHref(
    base,
    navigation,
    routePath("namespace", { namespace }),
    "namespace",
    { params: { namespace } },
  );
  if (!allowed || props.state === "unknown" || props.state === "no-access")
    return (
      <AddressStateView
        state={props.state === "unknown" ? "unknown" : "no-access"}
        phone={props.phone}
        backLabel="Back to Spaces"
        backHref={backHref}
        onNavigate={navigation.onNavigate}
      />
    );
  if (props.state === "loading")
    return <LoadingOverview title={props.title} phone={props.phone} />;
  return (
    <ReadyOverview
      key={JSON.stringify([namespace, spaceId])}
      {...props}
      webBase={base}
    />
  );
}

function ReadyOverview(props: SpaceOverviewViewProps & { webBase: string }) {
  const { navigation, namespace, spaceId, spaceSlug, webBase: base } = props;
  const params = { namespace, space: spaceSlug };
  const lead = navigation.spaces?.some(
    ({ id, lead }) => id === spaceId && lead,
  );
  const canWrite =
    !props.notice && navigation.permissions?.has("write_content");
  const scope = {
    navigation,
    spaceId,
    params,
    base,
    canWrite: Boolean(canWrite),
  };
  const widgets = Object.fromEntries(
    Object.entries(props.widgets).map(([kind, widget]) => [
      kind,
      widget && scopeOverviewWidget(widget, scope, kind),
    ]),
  );
  const layout = useSpaceLayout(
    lead && canWrite && !props.phone
      ? props.layout
      : { items: props.layout.items },
    (kind) => {
      const widget = widgets[kind];
      return widget ? (
        <OverviewWidgetFrame
          widget={widget}
          frame={{ size: "S", headingLevel: 2 }}
          phone={props.phone}
          navigation={navigation}
          preview
        />
      ) : null;
    },
    isReleased("layout_versions", navigation.released),
  );
  const next = useRef<HTMLDivElement>(null);
  const [waitingAnchor, setWaitingAnchor] = useState<HTMLDivElement | null>(
    null,
  );
  const [waitingVisible, setWaitingVisible] = useState(true);
  const candidate = props.waiting;
  const waiting =
    canWrite &&
    candidate &&
    candidate.request.kind === "Question" &&
    candidate.request.target.spaceId === spaceId &&
    !needsStepUp(candidate.request) &&
    requestTargetHref(base, navigation, candidate.request.target)
      ? {
          ...candidate,
          inLayout:
            candidate.inLayout &&
            Boolean(widgets.waiting) &&
            layout.items.some(({ kind }) => kind === "waiting"),
        }
      : undefined;
  useEffect(() => {
    if (!waitingAnchor) return;
    const observer = new IntersectionObserver(([entry]) => {
      setWaitingVisible(!!entry?.isIntersecting);
    });
    observer.observe(waitingAnchor);
    return () => {
      observer.disconnect();
    };
  }, [waitingAnchor]);

  const editing = layout.edit && !props.phone;
  const visibleRoute = (
    route: RouteId,
    routeParams?: Readonly<Record<string, string>>,
    targetId?: string,
  ) =>
    allowedRouteHref(base, navigation, routePath(route, routeParams), route, {
      params: routeParams,
      spaceId: targetId,
      selectNamespace: route === "my_agents",
    });
  const goalHref = routeIsVisible(navigation, "goals")
    ? visibleRoute("namespace", { namespace })
    : undefined;
  const connectHref = visibleRoute("my_agents");
  const setupInvite = props.setupInvite;
  const inviteHref =
    canWrite &&
    setupInvite &&
    (allowedRouteHref(base, navigation, setupInvite.href, "space_members", {
      spaceId,
      params,
    }) ??
      allowedRouteHref(base, navigation, setupInvite.href, "members", {
        params: { namespace },
      }));
  const invite = inviteHref && (
    <Link
      href={inviteHref}
      onClick={(event) => {
        followRouteLink(event, inviteHref, navigation.onNavigate);
      }}
    >
      Invite your team
    </Link>
  );
  const setup = canWrite && props.setup && goalHref && connectHref && (
    <OverviewSetup
      setup={props.setup}
      goalHref={goalHref}
      connectHref={connectHref}
      invite={!setupInvite?.showInPeopleCount && invite}
      focusAfterExit={next}
    />
  );
  const setupMenu = setup &&
    lead &&
    isReleased("suggestions", navigation.released) &&
    props.onDismissSetup && (
      <Menu presentation={props.phone ? "sheet" : undefined}>
        <MenuTrigger
          render={
            <IconButton icon={Ellipsis} label="Space menu" size="touch" />
          }
        />
        <MenuContent aria-label="Space menu">
          <MenuItem
            onSelect={() => {
              props.onDismissSetup?.();
              requestAnimationFrame(() =>
                next.current?.focus({ preventScroll: true }),
              );
            }}
          >
            Dismiss for everyone
          </MenuItem>
        </MenuContent>
      </Menu>
    );
  const heading = (
    <PageHeader
      className={css.header}
      title={
        <span className={css.title}>
          {!props.phone && isReleased("space_looks", navigation.released) && (
            <Tile {...props.mark} size="sm" />
          )}
          {props.title}
        </span>
      }
    />
  );
  const canvas = (
    <WidgetPage
      {...layout}
      phone={props.phone}
      variant="configurable"
      header={(editAction) => (
        <div className={css.intro}>
          <div className={css.identity} data-phone={props.phone || undefined}>
            {props.phone && setupMenu ? (
              <div className={css.titleRow}>
                {heading}
                <div className={css.setupMenu}>{setupMenu}</div>
              </div>
            ) : (
              heading
            )}
            {invite && setupInvite.showInPeopleCount ? (
              <div className={css.setupInvite}>
                {props.counts}
                {invite}
              </div>
            ) : (
              props.counts
            )}
            {!props.phone && (editAction || setupMenu) && (
              <div className={css.edit}>
                {editAction}
                {setupMenu}
              </div>
            )}
          </div>
          {props.headline && <p>{props.headline}</p>}
        </div>
      )}
      before={
        <>
          <SpaceNotice notice={props.notice} />
          {lead &&
            canWrite &&
            isReleased("suggestions", navigation.released) &&
            props.suggestion}
          {props.footer}
          {!editing &&
            waiting &&
            !waiting.inLayout &&
            !waiting.outcome &&
            !props.phone && (
              <p className={css.waitingLine}>
                1 waiting on you ·{" "}
                <Link
                  render={<button type="button" />}
                  onClick={() => {
                    waiting.onOpenChange(true);
                  }}
                >
                  Open
                </Link>
              </p>
            )}
          {!editing && !waiting?.inLayout && setup}
          {props.sample && (
            <WidgetFrame title="Sample" icon={Tag} size="L">
              <Rows
                rows={[
                  {
                    id: "sample-goal",
                    title: props.sample.title,
                    note: "Goal · " + props.sample.health,
                    icon: (
                      <Avatar
                        size="md"
                        role="img"
                        aria-label={props.sample.owner.name}
                      >
                        <AvatarFallback>
                          {props.sample.owner.initial}
                        </AvatarFallback>
                      </Avatar>
                    ),
                    mark: (
                      <CheckPipsTrack
                        variant="compact"
                        states={props.sample.checks}
                      />
                    ),
                  },
                ]}
              />
            </WidgetFrame>
          )}
          {props.receipt && <p role="status">{props.receipt}</p>}
        </>
      }
      name={(kind) => widgets[kind]?.title ?? kind}
      renderWidget={(item, isEditing) => {
        const widget = widgets[item.kind];
        if (!widget) return null;
        const frame = {
          size: props.phone ? ("phone" as const) : item.size,
          headingLevel: 2 as const,
        };
        return item.kind === "waiting" && waiting?.inLayout && !isEditing ? (
          <div ref={setWaitingAnchor}>
            {
              <OverviewWidgetFrame
                widget={widget}
                frame={frame}
                phone={props.phone}
                navigation={navigation}
              />
            }
            {setup}
          </div>
        ) : (
          <OverviewWidgetFrame
            widget={widget}
            frame={frame}
            phone={props.phone}
            navigation={navigation}
          />
        );
      }}
    />
  );
  const record =
    props.record?.people ||
    (props.record?.widgetKind && !widgets[props.record.widgetKind])
      ? undefined
      : props.record;
  const detail = record?.widgetKind ? widgets[record.widgetKind] : undefined;
  const detailType = detail?.content.type;
  const framedDetail =
    detailType === "live" ||
    detailType === "results" ||
    detailType === "pinned";
  const dock = props.phone &&
    waiting &&
    !waiting.outcome &&
    !waiting.open &&
    !props.record &&
    (!waiting.inLayout || !waitingVisible) && (
      <Dock
        variant="workspace"
        label="Waiting on you"
        summary={
          <span className={css.dockCopy} tabIndex={0}>
            {waiting.actor}
            <span>{waiting.request.question}</span>
          </span>
        }
      >
        <Button
          variant="primary"
          size="page-action"
          onClick={() => {
            waiting.onOpenChange(true);
          }}
        >
          Answer
        </Button>
      </Dock>
    );
  return (
    <div className={css.page} ref={next} tabIndex={-1}>
      <SidePanel
        open={!!record}
        list={canvas}
        label={record?.title ?? "Overview"}
        contentKey={record?.title}
        onOpenChange={(open) => {
          if (!open) props.onCloseRecord();
        }}
        footer={record?.footer}
      >
        {record && (
          <>
            {!framedDetail && <PageHeader title={record.title} />}
            {detail ? (
              <OverviewWidgetBody
                data={detail.content}
                phone={props.phone}
                navigation={navigation}
                full
              />
            ) : (
              record.body
            )}
          </>
        )}
      </SidePanel>
      {props.record?.people && (
        <PeoplePanel
          mode="waiting-on-people"
          phone={props.phone}
          close={props.onCloseRecord}
          navigation={navigation}
          webBase={base}
          spaceId={spaceId}
          {...props.record.people}
        />
      )}
      {dock &&
        (props.phoneFooter ? createPortal(dock, props.phoneFooter) : dock)}
      {waiting && (
        <OverlayPresence
          key={overviewAnswerKey(waiting.request)}
          selection={waiting.open ? waiting : undefined}
        >
          {(shown, lifecycle) => (
            <ActionDialog
              {...lifecycle}
              title="Waiting on you"
              backLabel="Back to Overview"
              phone={props.phone}
              onClose={() => {
                shown.onOpenChange(false);
              }}
            >
              <Card className={css.question}>
                {shown.actor}
                <h2>{shown.request.question}</h2>
                {shown.request.meanwhile && <p>{shown.request.meanwhile}</p>}
                <InlineDecision
                  navigation={navigation}
                  request={shown.request}
                  phone={props.phone}
                  shortcuts={false}
                  onDecision={shown.decide}
                  held={shown.outcome}
                  onUndo={shown.onUndo}
                  chatHint={shown.chatHint}
                />
              </Card>
            </ActionDialog>
          )}
        </OverlayPresence>
      )}
    </div>
  );
}
