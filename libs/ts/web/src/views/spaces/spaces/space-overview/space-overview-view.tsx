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
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@lorebay/ui/dialog";
import { Dock } from "@lorebay/ui/dock";
import { IconButton } from "@lorebay/ui/icon-button";
import { Link } from "@lorebay/ui/link";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { Notice } from "@lorebay/ui/notice";
import { PageHeader } from "@lorebay/ui/page-header";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import { SetupCard, type SetupCardProps } from "@lorebay/ui/setup-card";
import { SidePanel } from "@lorebay/ui/side-panel";
import { Skeleton } from "@lorebay/ui/skeleton";
import { Tile, type TileProps } from "@lorebay/ui/tile";
import { WidgetFrame } from "@lorebay/ui/widget-frame";
import {
  CardGrid,
  CardGridItem,
  LayoutList,
  templateChanges,
  type LayoutListEntry,
  type PageWidget,
} from "@lorebay/ui/widget-grid";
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
import { Ellipsis, LayoutGrid, Tag } from "lucide-react";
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
  /** Stable namespace ID used for decision bindings (falls back to `namespace`). */
  namespaceId?: string;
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
  /** Failed task count and link for the red banner above/on At work now. */
  failedTasks?: { count: number; href: string };
  /** Loading/retry notice for mandatory reads (waiting or tasks) when their cards are switched off. */
  unansweredNotice?: ReactNode;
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
    href?: string;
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
}: Pick<SpaceOverviewViewProps, "title" | "mark" | "phone">) {
  return (
    <PageHeader
      className={css.header}
      title={
        <span className={css.title}>
          {!phone && <Tile {...mark} size="lg" />}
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
        <CardGrid count={loadingWidgets.length} phone={phone}>
          {loadingWidgets.map(({ id, kind }) => (
            <CardGridItem key={id}>
              <div data-section={phone ? undefined : kind}>
                <Skeleton className={css.loadingSheet} shape="sheet" />
              </div>
            </CardGridItem>
          ))}
        </CardGrid>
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
  const [undoFailure, setUndoFailure] = useState<{
    key: string;
    message: string;
  }>();
  const candidate = props.waiting;
  const subject =
    candidate &&
    overviewQuestionSubject(
      props.namespaceId ?? namespace,
      spaceId,
      candidate.request,
    );
  const outcome =
    candidate?.outcome &&
    matchedQuestion(
      subject,
      candidate.outcome.subject,
      candidate.outcome.optionId,
    )
      ? candidate.outcome
      : undefined;
  const canInlineAnswer = Boolean(
    canWrite &&
    candidate &&
    subject &&
    candidate.request.kind === "Question" &&
    candidate.request.answerVersion !== undefined &&
    candidate.request.options &&
    !needsStepUp(candidate.request),
  );
  const waiting =
    candidate &&
    candidate.request.target.spaceId === spaceId &&
    (candidate.href ||
      requestTargetHref(base, navigation, candidate.request.target) ||
      canInlineAnswer)
      ? {
          ...candidate,
          subject,
          outcome,
          canInlineAnswer,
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

  const activeUndoKey = waiting
    ? `${waiting.request.id}:${waiting.request.hold?.deadline ?? ""}`
    : "";
  const undoError =
    undoFailure && undoFailure.key === activeUndoKey
      ? undoFailure.message
      : undefined;
  const editing = Boolean(layout.edit);
  const editTriggerRef = useRef<HTMLButtonElement | null>(null);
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
  const canEditPhone = Boolean(props.phone && canWrite && layout.onEdit);
  const canDismissSetup = Boolean(
    setup &&
    lead &&
    isReleased("suggestions", navigation.released) &&
    props.onDismissSetup,
  );
  const setupMenu =
    !editing && (canDismissSetup || canEditPhone) ? (
      // The menu leaves with the card, once the server has answered.
      <span className={css.menuFocus} ref={keepFocus}>
        <Menu presentation={props.phone ? "sheet" : undefined}>
          <MenuTrigger
            render={
              <IconButton
                ref={props.phone ? editTriggerRef : undefined}
                icon={Ellipsis}
                label={t("web.spaceOverview.overview.spaceMenu")}
                size="touch"
              />
            }
          />
          <MenuContent aria-label={t("web.spaceOverview.overview.spaceMenu")}>
            {canEditPhone && layout.onEdit && (
              <MenuItem onSelect={layout.onEdit}>
                {t("web.spaceOverview.overview.editLayout")}
              </MenuItem>
            )}
            {canDismissSetup && props.onDismissSetup && (
              <MenuItem onSelect={props.onDismissSetup}>
                {t("web.spaceOverview.overview.dismissForEveryone")}
              </MenuItem>
            )}
          </MenuContent>
        </Menu>
      </span>
    ) : null;
  const line = props.waitingLine;
  const lineHref = line?.href;
  const heading = (
    <OverviewHeading
      title={props.title}
      mark={props.mark}
      phone={props.phone}
    />
  );
  const edit = layout.edit;
  const draftItems = edit ? edit.items : layout.items;
  const hasFailed = Boolean(props.failedTasks && props.failedTasks.count > 0);
  const failedHref = props.failedTasks?.href;
  const failedBanner =
    hasFailed && failedHref && props.failedTasks ? (
      <p className={css.failedLink}>
        <Link
          href={failedHref}
          onClick={(event) => {
            followRouteLink(event, failedHref, navigation.onNavigate);
          }}
        >
          {props.phone
            ? t("web.spaceOverview.overview.atWorkNowFailedPhone", {
                count: props.failedTasks.count,
              })
            : t("web.spaceOverview.overview.failedCount", {
                count: props.failedTasks.count,
              })}
        </Link>
      </p>
    ) : null;
  const displayedItems = (() => {
    const withAgents =
      hasFailed &&
      widgets.agents &&
      !draftItems.some(({ kind }) => kind === "agents")
        ? [
            { id: "agents-forced", kind: "agents", size: "M" as const },
            ...draftItems,
          ]
        : draftItems;
    return withAgents.filter((item) => {
      const widget = widgets[item.kind];
      if (!widget) return false;
      if (widget.loading || widget.retry) return true;
      if (item.kind === "agents" && hasFailed) return true;
      return !widget.empty;
    });
  })();
  const editorData = props.layout.editor;
  const editButton =
    canWrite && !editing && layout.onEdit && !props.phone ? (
      <Button
        ref={editTriggerRef}
        variant="secondary"
        size="page-action"
        leadingIcon={LayoutGrid}
        onClick={layout.onEdit}
      >
        {t("web.spaceOverview.overview.editLayout")}
      </Button>
    ) : null;
  const layoutEditorNode =
    edit &&
    editorData &&
    (() => {
      const catalog = editorData.catalog;
      const onIds = new Set(edit.items.map(({ kind }) => kind));
      const onEntries: LayoutListEntry[] = edit.items.map((item) => ({
        id: item.id,
        kind: item.kind,
        label: widgets[item.kind]?.title ?? item.kind,
        on: true,
      }));
      const offEntries: LayoutListEntry[] = (catalog?.groups ?? [])
        .flatMap((group) => group.widgets)
        .filter((item) => !onIds.has(item.id))
        .map((item) => ({
          id: `off:${item.id}`,
          kind: item.id,
          label: item.title,
          on: false,
        }));
      const sets = (catalog?.templates ?? []).map((entry) => ({
        id: entry.id,
        name: entry.name,
        description: entry.description,
        active: entry.id === layout.template,
        changes: templateChanges(
          edit.items.map((item) => ({
            key: item.id,
            id: item.kind,
            size: item.size,
          })),
          {
            id: entry.id,
            name: entry.name,
            items: entry.items.map((item) => ({
              id: item.kind,
              size: item.size,
            })),
          },
        ),
      }));
      return (
        <LayoutList
          open
          phone={props.phone}
          mode="manual"
          saving={edit.saving}
          saveDisabled={edit.saveDisabled}
          beforeSets={edit.afterToolbar}
          footerNotice={t("web.spaceOverview.overview.layoutUpdatesEveryone")}
          triggerRef={editTriggerRef}
          trigger={
            !props.phone ? (
              <Button
                ref={editTriggerRef}
                variant="secondary"
                size="page-action"
                leadingIcon={LayoutGrid}
              >
                {t("web.spaceOverview.overview.editLayout")}
              </Button>
            ) : undefined
          }
          entries={[...onEntries, ...offEntries]}
          sets={sets}
          onOpenChange={(next) => {
            if (!next && !edit.saving) edit.onCancel();
          }}
          onToggle={(id, on) => {
            layout.toggleWidget?.(id, on);
          }}
          onReorder={(orderedIds) => {
            const byId = new Map(edit.items.map((item) => [item.id, item]));
            const next = orderedIds.flatMap((id) => {
              const found = byId.get(id);
              return found ? [found] : [];
            });
            edit.onItemsChange(next);
          }}
          onApplySet={(id) => {
            layout.applyTemplate?.(id);
          }}
          onReset={layout.resetTemplate}
          onVersions={
            isReleased("layout_versions", navigation.released)
              ? editorData.onVersions
              : undefined
          }
          onCancel={edit.onCancel}
          onSave={edit.onSave}
        />
      );
    })();
  const conflict = edit?.conflict;
  const conflictDialog = conflict && (
    <Dialog
      open
      presentation={props.phone ? "dialog" : undefined}
      onOpenChange={(open) => {
        if (!open && !edit.saving) conflict.onDismiss();
      }}
    >
      <DialogBackdrop />
      <DialogContent
        layout={props.phone ? "full" : undefined}
        initialFocus="content"
        finalFocus={() => editTriggerRef.current}
      >
        <DialogHeader>
          <DialogTitle>{conflict.title}</DialogTitle>
          <DialogClose disabled={edit.saving} />
          <DialogDescription>
            {t("web.spaceOverview.overview.conflictDescription")}
          </DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <Button
            size="page-action"
            disabled={edit.saving}
            onClick={() => {
              conflict.onUseLatest();
            }}
          >
            {t("web.spaceOverview.overview.seeTheirs")}
          </Button>
          <Button
            size="page-action"
            variant="primary"
            loading={edit.saving}
            onClick={() => {
              conflict.onSaveMine();
            }}
          >
            {t("web.spaceOverview.overview.saveMine")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
  const canvas = (
    <div className={css.page} data-phone={props.phone || undefined}>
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
          {props.phone &&
            (invite && setupInvite.showInPeopleCount ? (
              <div className={css.setupInvite}>
                {props.counts}
                {invite}
              </div>
            ) : (
              props.counts
            ))}
          {!props.phone && (
            <div className={css.edit}>
              {invite && setupInvite.showInPeopleCount ? (
                <div className={css.setupInvite}>
                  {props.counts}
                  {invite}
                </div>
              ) : (
                props.counts
              )}
              {layoutEditorNode ?? editButton}
              {setupMenu}
            </div>
          )}
        </div>
        {props.spaceBanner}
        {!props.notice && <FrameOfflineNotice />}
        {props.headline && <p>{props.headline}</p>}
      </div>
      <SpaceNotice notice={props.notice} />
      {props.unansweredNotice}
      {lead &&
        canWrite &&
        isReleased("suggestions", navigation.released) &&
        props.suggestion}
      {props.footer}
      {!editing && (waiting || line) && (
        <>
          <div
            className={css.waitingFirst}
            ref={(node) => {
              keepFocus(node);
              if (props.phone) setWaitingAnchor(node);
            }}
          >
            <div className={css.waitingFirstRow}>
              <span className={css.waitingFirstTitle}>
                {waiting ? (
                  <>
                    {waiting.actor}
                    <span>
                      {waiting.request.fullTitle ?? waiting.request.question}
                    </span>
                    {waiting.request.blocking && (
                      <span className={css.waitingFirstMeta}>
                        {t("web.spaceOverview.overview.blocking")}
                      </span>
                    )}
                  </>
                ) : (
                  t("web.spaceOverview.overview.waitingOnYouCount", {
                    count: line?.count ?? 0,
                  })
                )}
              </span>
              {waiting && waiting.outcome ? (
                <Button
                  variant="secondary"
                  size={props.phone ? "touch" : "sm"}
                  onClick={() => {
                    waiting.onOpenChange(true);
                  }}
                >
                  {waiting.outcome.outcome.answer}
                </Button>
              ) : waiting && !waiting.outcome ? (
                waiting.canInlineAnswer ? (
                  <Button
                    variant="primary"
                    size={props.phone ? "touch" : "sm"}
                    onClick={() => {
                      waiting.onOpenChange(true);
                    }}
                  >
                    {t("web.spaceOverview.overview.answer")}
                  </Button>
                ) : waiting.href ? (
                  <Link
                    href={waiting.href}
                    onClick={(event) => {
                      if (waiting.href)
                        followRouteLink(
                          event,
                          waiting.href,
                          navigation.onNavigate,
                        );
                    }}
                  >
                    {t("web.spaceOverview.overview.open")}
                  </Link>
                ) : null
              ) : lineHref ? (
                <Link
                  href={lineHref}
                  onClick={(event) => {
                    followRouteLink(event, lineHref, navigation.onNavigate);
                  }}
                >
                  {t("web.spaceOverview.overview.open")}
                </Link>
              ) : line ? (
                <Link render={<button type="button" />} onClick={line.onOpen}>
                  {t("web.spaceOverview.overview.open")}
                </Link>
              ) : null}
            </div>
          </div>
          {line && line.count > 1 && (
            <p className={css.waitingFirstMore}>
              {lineHref ? (
                <Link
                  href={lineHref}
                  onClick={(event) => {
                    followRouteLink(event, lineHref, navigation.onNavigate);
                  }}
                >
                  {t("web.spaceOverview.overview.moreWaitingOnYou", {
                    count: line.count - 1,
                  })}
                </Link>
              ) : (
                <Link render={<button type="button" />} onClick={line.onOpen}>
                  {t("web.spaceOverview.overview.moreWaitingOnYou", {
                    count: line.count - 1,
                  })}
                </Link>
              )}
            </p>
          )}
        </>
      )}
      {!editing && props.phone && failedBanner}
      {!editing && setup}
      {props.sample && (
        <WidgetFrame
          title={t("web.spaceOverview.overview.sampleTitle")}
          icon={Tag}
        >
          <Rows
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
      <CardGrid count={displayedItems.length} phone={props.phone}>
        {displayedItems.map((item) => {
          const widget = widgets[item.kind];
          if (!widget) return null;
          const frame = {
            size: props.phone ? ("phone" as const) : undefined,
            headingLevel: 2 as const,
          };
          const node = (
            <OverviewWidgetFrame
              widget={
                item.kind === "agents" &&
                !props.phone &&
                !editing &&
                failedBanner
                  ? { ...widget, headerNotice: failedBanner }
                  : widget
              }
              frame={frame}
              phone={props.phone}
              navigation={navigation}
            />
          );
          return <CardGridItem key={item.id}>{node}</CardGridItem>;
        })}
      </CardGrid>
      {props.phone && layoutEditorNode}
      {conflictDialog}
    </div>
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
    waiting.canInlineAnswer &&
    !waiting.outcome &&
    !waiting.open &&
    !props.record &&
    !waitingVisible && (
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
      {waiting && waiting.subject && waiting.canInlineAnswer && (
        <OverlayPresence
          key={overviewAnswerKey(waiting.request)}
          selection={waiting.open ? waiting : undefined}
        >
          {(shown, lifecycle) => {
            const shownSubject = shown.subject;
            if (!shownSubject || !waiting.subject) return null;
            const waitingSubject = waiting.subject;
            return (
              <ActionDialog
                {...lifecycle}
                title={t("web.spaceOverview.overview.waitingOnYou")}
                backLabel={t("web.spaceOverview.overview.backToOverview")}
                phone={props.phone}
                onClose={() => {
                  setUndoFailure(undefined);
                  shown.onOpenChange(false);
                }}
              >
                <Card className={css.question}>
                  {shown.actor}
                  <h2>{shown.request.question}</h2>
                  {shown.request.meanwhile && (
                    <p dir="auto">{shown.request.meanwhile}</p>
                  )}
                  {undoError && (
                    <Notice tone="danger" role="alert">
                      {undoError}
                    </Notice>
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
                        !matchedQuestion(waitingSubject, shownSubject, optionId)
                      )
                        return;
                      setUndoFailure(undefined);
                      return questionActions.answer(shownSubject, () =>
                        shown.decide(shownSubject, text, optionId),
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
                                waitingSubject,
                                pick.subject,
                                pick.optionId,
                              )
                            ) {
                              const attemptKey = activeUndoKey;
                              setUndoFailure(undefined);
                              void Promise.resolve(
                                questionActions.undo(pick.subject, () =>
                                  undo(pick),
                                ),
                              ).catch((error: unknown) => {
                                setUndoFailure({
                                  key: attemptKey,
                                  message:
                                    error instanceof Error && error.message
                                      ? error.message
                                      : t(
                                          "web.spaceOverview.overview.undoFailed",
                                        ),
                                });
                              });
                            }
                          }
                        : undefined
                    }
                    chatHint={shown.chatHint}
                  />
                </Card>
              </ActionDialog>
            );
          }}
        </OverlayPresence>
      )}
    </div>
  );
}
