"use client";

import { useTranslations } from "#translator";
import { ActionDialog } from "../../../../shell/dialog-parts";
import { OverlayPresence } from "../../../../shell/overlay-presence";
import { needsStepUp, type Request } from "../../requests/request";
import type { SpaceMemberRole } from "../../../../api/space-members";
import { matchedQuestion } from "../../tasks/task-page/model";
import { useQuestionAcceptance } from "../../tasks/task-page/use-task";
import { requestTargetHref } from "../../requests/request-target";
import { isReleased } from "../../../../capabilities";
import { routePath, type RouteId } from "../../../../routes";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  followRouteLink,
  routeIsVisible,
  viewStateKey,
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
import { Delayed } from "@lorebay/ui/delayed";
import { Dock } from "@lorebay/ui/dock";
import { IconButton } from "@lorebay/ui/icon-button";
import { Link } from "@lorebay/ui/link";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { PageHeader } from "@lorebay/ui/page-header";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import { SetupCard, type SetupCardProps } from "@lorebay/ui/setup-card";
import { SidePanel } from "@lorebay/ui/side-panel";
import { Skeleton } from "@lorebay/ui/skeleton";
import { Tray } from "@lorebay/ui/tray";
import { Tile, type TileProps } from "@lorebay/ui/tile";
import { WidgetFrame } from "@lorebay/ui/widget-frame";
import { WidgetPage, type PageWidget } from "@lorebay/ui/widget-grid";
import {
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
  type ComponentProps,
  type ReactNode,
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
  overviewQuestionSubject,
  type OverviewAnswer,
  type OverviewQuestionReceipt,
  type OverviewUndo,
  type OverviewWidget,
} from "./overview-widgets";
export type { OverviewWidget } from "./overview-widgets";
export type SpaceOverviewViewProps = {
  navigation: RouteNavigation;
  webBase?: string;
  /** The reader's role in this space. Without it, the organization's permission says who writes. */
  spaceRole?: SpaceMemberRole;
  readOnly?: boolean;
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
  /** The sizes each widget's editor offers; every size where absent. */
  controls?: ComponentProps<typeof WidgetPage>["controls"];
  widgets: Readonly<Record<string, OverviewWidget | undefined>>;
  setup?: Omit<
    SetupCardProps,
    "size" | "goalHref" | "connectHref" | "setupCardLine"
  > & { goalHref?: string };
  spaceBanner?: ReactNode;
  setupCardLine?: ReactNode;
  setupInvite?: { href: string; showInPeopleCount: boolean };
  /** Stands directly above the card, and only with it, in place of `waiting`'s own line. */
  waitingLine?: { count: number } & (
    { href: string; onOpen?: never } | { href?: never; onOpen: () => void }
  );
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
    decide: OverviewAnswer;
    outcome?: OverviewQuestionReceipt;
    onUndo?: OverviewUndo;
  };
  record?: {
    title: string;
    widgetKind?: string;
    people?: Pick<
      ComponentProps<typeof PeoplePanel>,
      "records" | "spaces" | "actors" | "readerId" | "view" | "failure"
    >;
    body?: ReactNode;
    footer?: ReactNode;
  };
  onCloseRecord: () => void;
  receipt?: string;
  footer?: ReactNode;
  phoneFooter?: HTMLElement | null;
};

const loadingWidgets: readonly PageWidget[] = [
  { id: "goals", kind: "goals", size: "M" },
  { id: "deadlines", kind: "deadlines", size: "S" },
  { id: "waiting", kind: "waiting", size: "M" },
  { id: "changes", kind: "changes", size: "S" },
  { id: "agents", kind: "agents", size: "M" },
  { id: "feed", kind: "feed", size: "S" },
];

function OverviewHeading({
  title,
  mark,
  phone,
  navigation,
}: Pick<SpaceOverviewViewProps, "title" | "mark" | "phone" | "navigation">) {
  return (
    <PageHeader
      className={css.header}
      title={
        <span className={css.title}>
          {!phone && isReleased("space_looks", navigation.released) && (
            <Tile {...mark} size="sm" />
          )}
          {title}
        </span>
      }
    />
  );
}

function LoadingOverview({
  phone,
  ...heading
}: ComponentProps<typeof OverviewHeading>) {
  const t = useTranslations();
  return (
    <div
      className={css.loading}
      data-phone={phone || undefined}
      role="status"
      aria-busy="true"
      aria-label={t("web.spaceOverview.overview.loading")}
    >
      <div className={css.intro}>
        <div className={css.identity} data-phone={phone || undefined}>
          <OverviewHeading {...heading} phone={phone} />
        </div>
      </div>
      <Delayed aria-hidden="true">
        <WidgetPage
          variant="configurable"
          phone={phone}
          items={loadingWidgets}
          name={(kind) => kind}
          header={() => null}
          renderWidget={({ kind }) => (
            <Tray data-section={phone ? undefined : kind}>
              <Skeleton className={css.loadingTrayTitle} />
              <Skeleton className={css.loadingSheet} shape="sheet" />
            </Tray>
          )}
        />
      </Delayed>
    </div>
  );
}

export function SpaceOverviewView(props: SpaceOverviewViewProps) {
  const t = useTranslations();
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
        backLabel={t("web.spaceOverview.overview.backToSpaces")}
        backHref={backHref}
        onNavigate={navigation.onNavigate}
      />
    );
  if (props.state === "loading")
    return (
      <LoadingOverview
        title={props.title}
        mark={props.mark}
        phone={props.phone}
        navigation={navigation}
      />
    );
  return (
    <ReadyOverview
      key={viewStateKey(namespace, spaceId)}
      {...props}
      webBase={base}
    />
  );
}

function ReadyOverview(props: SpaceOverviewViewProps & { webBase: string }) {
  const t = useTranslations();
  const questionActions = useQuestionAcceptance();
  const { navigation, namespace, spaceId, spaceSlug, webBase: base } = props;
  const params = { namespace, space: spaceSlug };
  const lead = props.spaceRole
    ? props.spaceRole === "owner" || props.spaceRole === "admin"
    : navigation.spaces?.some(({ id, lead }) => id === spaceId && lead);
  const canWrite =
    !props.notice &&
    !props.readOnly &&
    (props.spaceRole
      ? props.spaceRole !== "viewer"
      : navigation.permissions?.has("write_content"));
  const scope = {
    navigation,
    spaceId,
    params,
    base,
    canWrite: Boolean(canWrite),
    lead: Boolean(lead),
    questionActions,
  };
  const widgets = Object.fromEntries(
    Object.entries(props.widgets).map(([kind, widget]) => [
      kind,
      widget && scopeOverviewWidget(widget, scope, kind),
    ]),
  );
  const layout = useSpaceLayout(
    // An open editor stays when the right is lost, so its draft isn't thrown away.
    props.layout.editor || (lead && canWrite)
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
  // The card leaves with the button that had focus, so the page takes it.
  const keepFocus = useCallback((part: HTMLElement | null) => {
    if (!part) return;
    return () => {
      if (part.contains(document.activeElement))
        next.current?.focus({ preventScroll: true });
    };
  }, []);
  const [waitingAnchor, setWaitingAnchor] = useState<HTMLDivElement | null>(
    null,
  );
  const [waitingVisible, setWaitingVisible] = useState(true);
  const candidate = props.waiting;
  const subject =
    candidate && overviewQuestionSubject(namespace, spaceId, candidate.request);
  const outcome =
    candidate?.outcome &&
    matchedQuestion(
      subject,
      candidate.outcome.subject,
      candidate.outcome.optionId,
    )
      ? candidate.outcome
      : undefined;
  const waiting =
    canWrite &&
    candidate &&
    subject &&
    candidate.request.kind === "Question" &&
    candidate.request.target.spaceId === spaceId &&
    !needsStepUp(candidate.request) &&
    requestTargetHref(base, navigation, candidate.request.target)
      ? {
          ...candidate,
          subject,
          outcome,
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
  const goals =
    widgets.goals?.content.type === "goals" ? widgets.goals.content : undefined;
  const goalHref =
    allowedRouteHref(base, navigation, props.setup?.goalHref, "goals", {
      spaceId,
      params,
    }) ?? goals?.create;
  const goalAction = !goalHref && goals?.onCreate && (
    <Link render={<button type="button" />} onClick={goals.onCreate}>
      {t("web.spaceOverview.overview.setGoal")}
    </Link>
  );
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
      {t("web.spaceOverview.overview.inviteTeam")}
    </Link>
  );
  const setup = canWrite && props.setup && (
    <div className={css.setup} ref={keepFocus} data-setup-card="">
      <SetupCard
        {...props.setup}
        size={props.phone ? "S" : "L"}
        goalHref={goalHref ?? ""}
        connectHref={connectHref ?? ""}
        setupCardLine={props.setupCardLine}
      />
      {goalAction}
      {!setupInvite?.showInPeopleCount && invite}
    </div>
  );
  const setupMenu = setup &&
    !editing &&
    lead &&
    isReleased("suggestions", navigation.released) &&
    props.onDismissSetup && (
      // The menu leaves with the card, once the server has answered.
      <span className={css.menuFocus} ref={keepFocus}>
        <Menu presentation={props.phone ? "sheet" : undefined}>
          <MenuTrigger
            render={
              <IconButton
                icon={Ellipsis}
                label={t("web.spaceOverview.overview.spaceMenu")}
                size="touch"
              />
            }
          />
          <MenuContent aria-label={t("web.spaceOverview.overview.spaceMenu")}>
            <MenuItem onSelect={props.onDismissSetup}>
              {t("web.spaceOverview.overview.dismissForEveryone")}
            </MenuItem>
          </MenuContent>
        </Menu>
      </span>
    );
  const line = props.waitingLine;
  const lineHref = line?.href;
  const heading = (
    <OverviewHeading
      title={props.title}
      mark={props.mark}
      phone={props.phone}
      navigation={navigation}
    />
  );
  const canvas = (
    <WidgetPage
      {...layout}
      phone={props.phone}
      variant="configurable"
      controls={props.controls}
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
            {props.phone && editAction && (
              <div className={css.phoneEdit}>{editAction}</div>
            )}
            {!props.phone && (editAction || setupMenu) && (
              <div className={css.edit}>
                {editAction}
                {setupMenu}
              </div>
            )}
          </div>
          {props.spaceBanner}
          {!props.notice && <FrameOfflineNotice />}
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
            !line &&
            waiting &&
            !waiting.inLayout &&
            !waiting.outcome &&
            !props.phone && (
              <p className={css.waitingLine}>
                {t("web.spaceOverview.overview.waitingOnYouCount", {
                  count: 1,
                })}{" "}
                ·{" "}
                <Link
                  render={<button type="button" />}
                  onClick={() => {
                    waiting.onOpenChange(true);
                  }}
                >
                  {t("web.spaceOverview.overview.open")}
                </Link>
              </p>
            )}
          {!editing && setup && line && (
            <p className={css.waitingLine} ref={keepFocus}>
              {t("web.spaceOverview.overview.waitingOnYouCount", {
                count: line.count,
              })}{" "}
              ·{" "}
              {lineHref ? (
                <Link
                  href={lineHref}
                  onClick={(event) => {
                    followRouteLink(event, lineHref, navigation.onNavigate);
                  }}
                >
                  {t("web.spaceOverview.overview.open")}
                </Link>
              ) : (
                <Link render={<button type="button" />} onClick={line.onOpen}>
                  {t("web.spaceOverview.overview.open")}
                </Link>
              )}
            </p>
          )}
          {!editing && setup}
          {props.sample && (
            <WidgetFrame
              title={t("web.spaceOverview.overview.sampleTitle")}
              icon={Tag}
              size="L"
            >
              <Rows
                inlineMarks
                rows={[
                  {
                    id: "sample-goal",
                    title: props.sample.title,
                    note: t("web.spaceOverview.overview.sampleGoalNote", {
                      health: props.sample.health,
                    }),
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
            <OverviewWidgetFrame
              widget={widget}
              frame={frame}
              phone={props.phone}
              navigation={navigation}
            />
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
  const asked = props.record?.widgetKind
    ? widgets[props.record.widgetKind]
    : undefined;
  const record =
    props.record?.people ||
    (props.record?.widgetKind && (!asked || asked.loading))
      ? undefined
      : props.record;
  const detail = record?.widgetKind ? widgets[record.widgetKind] : undefined;
  const detailType = detail?.content.type;
  const framedDetail =
    detailType === "live" ||
    detailType === "results" ||
    detailType === "since" ||
    detailType === "pinned";
  const dock = props.phone &&
    waiting &&
    !waiting.outcome &&
    !waiting.open &&
    !props.record &&
    (!waiting.inLayout || !waitingVisible) && (
      <Dock
        variant="workspace"
        label={t("web.spaceOverview.overview.waitingOnYou")}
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
          {t("web.spaceOverview.overview.answer")}
        </Button>
      </Dock>
    );
  return (
    <div className={css.page} ref={next} tabIndex={-1} data-overview-root="">
      <SidePanel
        open={!!record}
        list={canvas}
        label={record?.title ?? t("web.spaceOverview.overview.overviewLabel")}
        contentKey={record?.title}
        onOpenChange={(open) => {
          if (!open) props.onCloseRecord();
        }}
        footer={record?.footer}
        phoneBackLabel={t("web.spaceOverview.overview.backToOverview")}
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
      {props.record?.people && !widgets.waiting?.loading && (
        <PeoplePanel
          mode="waiting-on-people"
          phone={props.phone}
          close={props.onCloseRecord}
          navigation={navigation}
          webBase={base}
          spaceId={spaceId}
          mayAct={Boolean(canWrite)}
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
              title={t("web.spaceOverview.overview.waitingOnYou")}
              backLabel={t("web.spaceOverview.overview.backToOverview")}
              phone={props.phone}
              onClose={() => {
                shown.onOpenChange(false);
              }}
            >
              <Card className={css.question}>
                {shown.actor}
                <h2>{shown.request.question}</h2>
                {shown.request.meanwhile && (
                  <p dir="auto">{shown.request.meanwhile}</p>
                )}
                <InlineDecision
                  navigation={navigation}
                  request={shown.request}
                  phone={props.phone}
                  shortcuts={false}
                  dialog
                  onDecision={(_verb, text, _pointer, details) => {
                    const optionId = details?.pickedOptionId;
                    if (
                      !lifecycle.open ||
                      shown.outcome ||
                      !text.trim() ||
                      !matchedQuestion(waiting.subject, shown.subject, optionId)
                    )
                      return;
                    return questionActions.answer(shown.subject, () =>
                      shown.decide(shown.subject, text, optionId),
                    );
                  }}
                  held={shown.outcome?.outcome}
                  onUndo={
                    shown.outcome &&
                    shown.outcome.state !== "settled" &&
                    shown.onUndo
                      ? () => {
                          const pick = shown.outcome;
                          const undo = shown.onUndo;
                          if (
                            lifecycle.open &&
                            pick &&
                            pick.state !== "settled" &&
                            undo &&
                            waiting.outcome?.state !== "settled" &&
                            pick.optionId === waiting.outcome?.optionId &&
                            matchedQuestion(
                              waiting.subject,
                              pick.subject,
                              pick.optionId,
                            )
                          )
                            void questionActions.undo(pick.subject, () =>
                              undo(pick),
                            );
                        }
                      : undefined
                  }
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
