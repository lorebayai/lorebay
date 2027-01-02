"use client";

import { personInitials } from "@lorebay/ui/person-initials";
import { useTranslations } from "#translator";
import { needsStepUp, type Request } from "../../requests/request";
import type { SpaceMemberRole } from "../../../../api/space-members";
import { requestTargetHref } from "../../requests/request-target";
import { isReleased } from "../../../../capabilities";
import { routePath, type RouteId } from "../../../../routes";
import {
  FrameWebBase,
  PhoneHeaderEnd,
  useAppFrameCompact,
} from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  basedRouteHref,
  followRouteLink,
  routeIsVisible,
  viewStateKey,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import { PeoplePanel } from "../../requests/waiting-on-people/waiting-on-people-view";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { AgentFace } from "@lorebay/ui/at-work-now";
import { Avatar, AvatarFallback } from "@lorebay/ui/avatar";
import { useFormats } from "@lorebay/ui/format";
import { healthWords, requestAddress } from "@lorebay/ui/widget-content";
import { Button } from "@lorebay/ui/button";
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
import { EmptyState } from "@lorebay/ui/empty-state";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import { Link } from "@lorebay/ui/link";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { PageHeader } from "@lorebay/ui/page-header";
import { PhoneSheet, PhoneSheetContent } from "@lorebay/ui/phone-sheet";
import {
  Popover,
  PopoverClose,
  PopoverContent,
  PopoverTitle,
  PopoverTrigger,
} from "@lorebay/ui/popover";
import { FrameOfflineRetry } from "../../../../shell/offline-retry";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import { SetupCard, type SetupCardProps } from "@lorebay/ui/setup-card";
import { SidePanel } from "@lorebay/ui/side-panel";
import { Skeleton } from "@lorebay/ui/skeleton";
import { Tile, type TileProps } from "@lorebay/ui/tile";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import {
  CardGrid,
  CardGridItem,
  CardSummaryList,
  CardSummaryRow,
  LayoutList,
  templateChanges,
  type CardSummaryFactTone,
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
import { ChevronRight, Ellipsis, LayoutGrid, X, XCircle } from "lucide-react";
import { SpaceNotice, type SpaceNoticeData } from "../space-notice";
import css from "./space-overview-view.module.css";

import { useSpaceLayout, type SpaceLayout } from "../space-layout-editor";
import {
  OverviewWidgetBody,
  OverviewWidgetFrame,
  scopeOverviewWidget,
  type OverviewWidget,
} from "./overview-widgets";
export type { OverviewWidget } from "./overview-widgets";

export type OverviewWaitingActor = {
  name: string;
  bareName?: string;
  harness?: string;
  isAgent?: boolean;
  tone?: Exclude<TileProps["tone"], "inverse">;
};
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
  > & {
    goalHref?: string;
    onHide?: () => void;
    hiding?: boolean;
    menuRef?: (node: HTMLButtonElement | null) => void;
  };
  spaceBanner?: ReactNode;
  setupCardLine?: ReactNode;
  setupInvite?: { href: string; showInPeopleCount: boolean };
  /** Stands directly above the card, and only with it, in place of `waiting`'s own line. */
  waitingLine?: { count: number } & (
    { href: string; onOpen?: never } | { href?: never; onOpen: () => void }
  );
  onDismissSetup?: () => void;
  suggestion?: ReactNode;
  waiting?: {
    request: Request;
    href?: string;
    inboxHref?: string;
    actor: OverviewWaitingActor;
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

const loadingWidgets = ["goals", "waiting", "agents", "results"];

function OverviewHeading({
  title,
  mark,
  phone,
}: Pick<SpaceOverviewViewProps, "title" | "mark" | "phone">) {
  const header = (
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
  return phone ? <div data-space-tab-heading="">{header}</div> : header;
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
          {loadingWidgets.map((id) => (
            <CardGridItem key={id}>
              <Skeleton className={css.loadingSheet} shape="sheet" />
            </CardGridItem>
          ))}
        </CardGrid>
      </Delayed>
    </div>
  );
}

function OverviewOptionTarget({
  id,
  register,
}: {
  id: string;
  register: (id: string, node: HTMLElement | null) => void;
}) {
  const target = useCallback(
    (node: HTMLSpanElement | null) => {
      register(id, node);
    },
    [id, register],
  );
  return <span ref={target} />;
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
  const format = useFormats();
  const compact = useAppFrameCompact();
  const phoneCompact = props.phone && compact;
  const { navigation, namespace, spaceId, spaceSlug, webBase: base } = props;
  const params = { namespace, space: spaceSlug };
  const lead = props.spaceRole
    ? props.spaceRole === "owner" || props.spaceRole === "admin"
    : navigation.spaces?.some(({ id, lead }) => id === spaceId && lead);
  const offlineRetry = useContext(FrameOfflineRetry);
  const offline = props.notice !== undefined || offlineRetry !== null;
  const hasWriteAccess =
    !props.readOnly &&
    (props.spaceRole
      ? props.spaceRole !== "viewer"
      : navigation.permissions?.has("write_content"));
  const canWrite = !offline && hasWriteAccess;
  const scope = {
    navigation,
    spaceId,
    params,
    base,
    canWrite: Boolean(canWrite),
    lead: Boolean(lead),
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
  const [homePicker, setHomePicker] = useState(false);
  const [optionTargets, setOptionTargets] = useState<
    ReadonlyMap<string, HTMLElement>
  >(() => new Map());
  const mountOptionTarget = useCallback(
    (id: string, node: HTMLElement | null) => {
      setOptionTargets((current) => {
        if (current.get(id) === (node ?? undefined)) return current;
        const next = new Map(current);
        if (node) next.set(id, node);
        else next.delete(id);
        return next;
      });
    },
    [],
  );
  const spaceMenuRef = useRef<HTMLButtonElement>(null);

  const candidate = props.waiting;
  const inboxBase = allowedRouteHref(
    base,
    navigation,
    basedRouteHref(base, "inbox"),
    "inbox",
    { selectNamespace: true },
  );
  const candidateInboxHref =
    candidate?.inboxHref ??
    (candidate && inboxBase
      ? requestAddress({
          id: candidate.request.id,
          target: { href: inboxBase },
        })
      : undefined);
  const canInlineAnswer = Boolean(
    canWrite &&
    candidate &&
    candidate.request.kind === "Question" &&
    candidate.request.answerVersion !== undefined &&
    candidate.request.options &&
    !needsStepUp(candidate.request),
  );
  const waitingHref =
    candidateInboxHref ??
    candidate?.href ??
    (candidate &&
      requestTargetHref(base, navigation, candidate.request.target));
  const waiting =
    candidate && candidate.request.target.spaceId === spaceId && waitingHref
      ? {
          ...candidate,
          href: waitingHref,
          canInlineAnswer,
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

  const waitingQuestion = waiting
    ? (waiting.request.fullTitle ?? waiting.request.question)
    : "";
  const waitingAskerLabel = waiting
    ? waiting.request.kind === "Question"
      ? props.phone || !waiting.request.blocking
        ? t("web.spaceOverview.overview.asksLabel", {
            name: waiting.actor.name,
          })
        : t("web.spaceOverview.overview.asksHoldsUpWork", {
            name: waiting.actor.name,
          })
      : props.phone || !waiting.request.blocking
        ? waiting.actor.name
        : t("web.spaceOverview.overview.actorHoldsUpWork", {
            name: waiting.actor.name,
          })
    : "";
  const renderWaitingTile = (actor: OverviewWaitingActor) => {
    const bareName = actor.bareName ?? actor.name;
    const letter = personInitials(bareName, 1);
    if (actor.isAgent === false) {
      return (
        <Avatar size="md" aria-hidden="true">
          <AvatarFallback>{letter}</AvatarFallback>
        </Avatar>
      );
    }
    return (
      <AgentFace
        agent={{
          name: bareName,
          harness: actor.harness,
          tone: actor.tone ?? "tint-1",
        }}
        size="home"
      />
    );
  };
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
  const emptyGoalsHref = visibleRoute("goals", params, spaceId);
  const emptyHref = emptyGoalsHref ?? visibleRoute("tasks", params, spaceId);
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
  const setupAvailable = hasWriteAccess && props.setup;
  const canDismissSetup = Boolean(
    setupAvailable &&
    lead &&
    isReleased("suggestions", navigation.released) &&
    props.onDismissSetup,
  );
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
          className={css.failedLinkAnchor}
          href={failedHref}
          onClick={(event) => {
            followRouteLink(event, failedHref, navigation.onNavigate);
          }}
        >
          <span className={css.failedLinkLead}>
            <span className={css.failedDot} aria-hidden="true" />
            {t("web.spaceOverview.overview.failedCount", {
              count: props.failedTasks.count,
            })}
          </span>
          <Icon icon={ChevronRight} className={css.failedChevron} />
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
      if (widget.retry) return true;
      if (widget.loading) return !setupAvailable || editing;
      if (item.kind === "agents" && hasFailed) return true;
      return !widget.empty;
    });
  })();
  const solo = Boolean(
    setupAvailable &&
    !editing &&
    !waiting &&
    !line &&
    !hasFailed &&
    displayedItems.length === 0,
  );
  const canEditMenu = (props.phone || solo) && canWrite && layout.onEdit;
  const canHideSetup = Boolean(setupAvailable && props.setup?.onHide);
  const homeCards = displayedItems.flatMap(({ id, kind }) => {
    const widget = widgets[kind];
    return widget &&
      !widget.empty &&
      !widget.loading &&
      !widget.retry &&
      (widget.addToHome || widget.addedToHome || widget.addingToHome)
      ? [{ id, widget }]
      : [];
  });

  const setupMenu =
    !editing &&
    (canDismissSetup || canEditMenu || canHideSetup || homeCards.length > 0) ? (
      // The menu leaves with the card, once the server has answered.
      <span className={css.menuFocus} ref={keepFocus}>
        <span className={css.homeCardAnchorWrap}>
          <Menu presentation={props.phone ? "sheet" : undefined}>
            <MenuTrigger
              render={
                <IconButton
                  ref={(node) => {
                    spaceMenuRef.current = node;
                    if (props.phone || solo) editTriggerRef.current = node;
                    props.setup?.menuRef?.(node);
                  }}
                  icon={Ellipsis}
                  label={t("web.spaceOverview.overview.spaceMenu")}
                  size="touch"
                />
              }
            />
            <MenuContent aria-label={t("web.spaceOverview.overview.spaceMenu")}>
              {homeCards.length > 0 && (
                <MenuItem
                  onSelect={() => {
                    setHomePicker(true);
                  }}
                >
                  {t("web.spaceOverview.overview.homeCardPicker")}
                </MenuItem>
              )}
              {canEditMenu && layout.onEdit && (
                <MenuItem onSelect={layout.onEdit}>
                  {t("web.spaceOverview.overview.editLayout")}
                </MenuItem>
              )}
              {canHideSetup && (
                <MenuItem
                  disabled={offline || props.setup?.hiding}
                  onSelect={props.setup?.onHide}
                >
                  {t("web.spaceOverview.overview.hideSetup")}
                </MenuItem>
              )}
              {canDismissSetup && props.onDismissSetup && (
                <MenuItem disabled={offline} onSelect={props.onDismissSetup}>
                  {t("web.spaceOverview.overview.dismissForEveryone")}
                </MenuItem>
              )}
            </MenuContent>
          </Menu>
          {!props.phone && homePicker && (
            <Popover open onOpenChange={setHomePicker}>
              <PopoverTrigger
                render={
                  <span
                    className={css.homeCardAnchor}
                    aria-hidden="true"
                    tabIndex={-1}
                  />
                }
              />
              <PopoverContent
                align="end"
                className={css.homeCardPopover}
                finalFocus={() => spaceMenuRef.current}
              >
                <div className={css.homeCardHead}>
                  <PopoverTitle className={css.homeCardHeadTitle}>
                    {t("web.spaceOverview.overview.homeCardPicker")}
                  </PopoverTitle>
                  <PopoverClose
                    render={
                      <IconButton
                        size="sm"
                        icon={X}
                        label={t("web.spaceOverview.overview.homeCardDone")}
                      />
                    }
                  />
                </div>
                <ul className={css.homeCardChoices}>
                  {homeCards.map(({ id, widget }) => (
                    <li key={id}>
                      <span className={css.homeCardLabel}>{widget.title}</span>
                      <Button
                        variant="secondary"
                        size="sm"
                        disabled={offline || !widget.addToHome}
                        loading={widget.addingToHome}
                        focusableWhenDisabled
                        onClick={widget.addToHome}
                      >
                        {widget.addedToHome
                          ? t("web.spaceOverview.overview.homeCardAdded")
                          : t("web.spaceOverview.overview.homeCardAdd")}
                      </Button>
                    </li>
                  ))}
                </ul>
                {props.receipt && (
                  <p className={css.homeCardReceipt} role="status">
                    {props.receipt}
                  </p>
                )}
              </PopoverContent>
            </Popover>
          )}
        </span>
      </span>
    ) : null;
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
        options: (
          <OverviewOptionTarget id={item.id} register={mountOptionTarget} />
        ),
      }));
      const offEntries: LayoutListEntry[] = (catalog?.widgets ?? [])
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
          key={editorData.session}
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
          onToggle={(id, on, index) => {
            layout.toggleWidget?.(id, on, index);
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
    <div
      className={css.page}
      data-phone={props.phone || undefined}
      data-solo={solo || undefined}
    >
      {phoneCompact ? (
        <>
          <VisuallyHidden render={<h1>{props.title}</h1>} />
          {setupMenu && <PhoneHeaderEnd>{setupMenu}</PhoneHeaderEnd>}
          {(props.spaceBanner || (invite && setupInvite.showInPeopleCount)) && (
            <div className={css.intro}>
              {invite && setupInvite.showInPeopleCount && (
                <div className={css.setupInvite}>{invite}</div>
              )}
              {props.spaceBanner}
            </div>
          )}
          {!props.notice && <FrameOfflineNotice />}
        </>
      ) : (
        <div className={css.intro}>
          {solo ? (
            setupMenu && <div className={css.setupMenu}>{setupMenu}</div>
          ) : (
            <div className={css.identity}>
              {heading}
              <div className={css.edit}>
                {invite && setupInvite.showInPeopleCount ? (
                  <div className={css.setupInvite}>
                    {props.counts}
                    {invite}
                  </div>
                ) : (
                  props.counts
                )}
                {!props.phone && (layoutEditorNode ?? editButton)}
                {setupMenu}
              </div>
            </div>
          )}
          {props.spaceBanner}
          {!props.notice && <FrameOfflineNotice />}
          {!solo && props.headline && <p>{props.headline}</p>}
        </div>
      )}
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
              {waiting ? (
                <div className={css.waitingFirstLead}>
                  {renderWaitingTile(waiting.actor)}
                  <div className={css.waitingFirstText}>
                    <span className={css.waitingFirstByline}>
                      {waitingAskerLabel}
                    </span>
                    {props.phone && waiting.request.blocking && (
                      <span className={css.waitingFirstMeta}>
                        {t("web.spaceOverview.overview.holdsUpWork")}
                      </span>
                    )}
                    {!props.phone && (
                      <strong className={css.waitingFirstQuestion} dir="auto">
                        {waitingQuestion}
                      </strong>
                    )}
                  </div>
                </div>
              ) : (
                <span className={css.waitingFirstTitle}>
                  {t("web.spaceOverview.overview.waitingOnYouCount", {
                    count: line?.count ?? 0,
                  })}
                </span>
              )}
              {waiting && props.phone && (
                <strong className={css.waitingFirstQuestion} dir="auto">
                  {waitingQuestion}
                </strong>
              )}
              {waiting && waiting.request.hold ? (
                <div className={css.waitingFirstHeld} role="status">
                  <span>
                    {t("web.spaceOverview.overview.answered", {
                      answer: `\u2068${waiting.request.hold.optionLabel}\u2069`,
                    })}
                  </span>
                  <Link
                    href={waiting.href}
                    onClick={(event) => {
                      followRouteLink(
                        event,
                        waiting.href,
                        navigation.onNavigate,
                      );
                    }}
                  >
                    {t("web.spaceOverview.overview.undoInInbox")}
                  </Link>
                </div>
              ) : waiting ? (
                <Button
                  variant={waiting.canInlineAnswer ? "primary" : "secondary"}
                  size={props.phone ? "touch" : "sm"}
                  render={<a href={waiting.href} />}
                  onClick={(event) => {
                    followRouteLink(event, waiting.href, navigation.onNavigate);
                  }}
                >
                  {waiting.canInlineAnswer
                    ? t("web.spaceOverview.overview.answer")
                    : t("web.spaceOverview.overview.open")}
                </Button>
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
                  className={css.waitingMoreLink}
                  href={lineHref}
                  onClick={(event) => {
                    followRouteLink(event, lineHref, navigation.onNavigate);
                  }}
                >
                  {t("web.spaceOverview.overview.moreWaitingOnYou", {
                    count: line.count - 1,
                  })}
                  <Icon icon={ChevronRight} className={css.failedChevron} />
                </Link>
              ) : (
                <Link
                  className={css.waitingMoreLink}
                  render={<button type="button" />}
                  onClick={line.onOpen}
                >
                  {t("web.spaceOverview.overview.moreWaitingOnYou", {
                    count: line.count - 1,
                  })}
                  <Icon icon={ChevronRight} className={css.failedChevron} />
                </Link>
              )}
            </p>
          )}
        </>
      )}
      {!editing && setupAvailable && (
        <div
          className={css.setup}
          data-solo={solo || undefined}
          ref={keepFocus}
          data-setup-card=""
        >
          <SetupCard
            {...setupAvailable}
            solo={solo}
            headingLevel={solo && !phoneCompact ? 1 : 2}
            title={solo && !props.phone ? props.title : undefined}
            description={
              solo
                ? props.phone
                  ? t("web.spaceOverview.overview.setupPhoneHint")
                  : t("web.spaceOverview.overview.emptySpaceSentence")
                : undefined
            }
            size={props.phone ? "S" : "L"}
            offline={offline}
            goalHref={goalHref}
            onSetGoal={goalHref ? undefined : goals?.onCreate}
            connectHref={connectHref}
            setupCardLine={props.setupCardLine}
          />
          {(!setupInvite?.showInPeopleCount || (solo && !phoneCompact)) &&
            invite}
        </div>
      )}
      {!editing &&
        !setupAvailable &&
        !waiting &&
        !line &&
        !hasFailed &&
        !props.unansweredNotice &&
        displayedItems.length === 0 && (
          <EmptyState
            className={css.emptyState}
            reason="seal"
            title={t("web.spaceOverview.overview.emptySpaceViewer")}
            description={t("web.spaceOverview.overview.emptySpaceViewerLine")}
            action={
              emptyHref && (
                <Button
                  variant="secondary"
                  render={<a href={emptyHref} />}
                  onClick={(event) => {
                    followRouteLink(event, emptyHref, navigation.onNavigate);
                  }}
                >
                  {emptyGoalsHref
                    ? t("web.spaceOverview.overview.openGoals")
                    : t("web.spaceOverview.overview.openTasks")}
                </Button>
              )
            }
          />
        )}
      {!homePicker && props.receipt && <p role="status">{props.receipt}</p>}
      {props.phone && !editing ? (
        (() => {
          const phoneItems = draftItems.filter((item) => {
            const widget = widgets[item.kind];
            if (!widget) return false;
            return (
              widget.retry || (widget.loading ? !setupAvailable : !widget.empty)
            );
          });
          const hasWaiting = Boolean(waiting || line);
          const hasAgentsRow = phoneItems.some(
            ({ kind }) =>
              kind === "agents" &&
              !widgets.agents?.retry &&
              !widgets.agents?.loading,
          );
          const showLeadingFailed =
            hasFailed &&
            Boolean(failedHref && props.failedTasks) &&
            (!hasWaiting || !hasAgentsRow);
          const leadingFailedRow =
            showLeadingFailed && failedHref && props.failedTasks ? (
              <CardSummaryRow
                key="agents-failed"
                icon={XCircle}
                label={t("web.spaceOverview.overview.phoneFailedTasks")}
                fact={t("web.spaceOverview.overview.failedCount", {
                  count: props.failedTasks.count,
                })}
                factTone="danger"
                href={failedHref}
                onClick={(event) => {
                  followRouteLink(event, failedHref, navigation.onNavigate);
                }}
                data-layout-kind="agents-failed"
              />
            ) : null;
          const words = healthWords(t);
          const troubleRank: Readonly<Record<string, number>> = {
            off: 0,
            blocked: 1,
            risk: 2,
            missing: 3,
          };
          const rows = phoneItems.map((item) => {
            const widget = widgets[item.kind];
            if (!widget) return null;
            const content = widget.content;
            let label = widget.title;
            let fact: string | undefined;
            let factTone: CardSummaryFactTone = "muted";
            if (widget.retry) {
              fact = t("web.spaceOverview.overview.phoneLoadFailed");
              factTone = "danger";
            } else if (!widget.loading) {
              if (content.type === "goals") {
                const troubled = content.goals
                  .filter((goal) => Object.hasOwn(troubleRank, goal.state))
                  .sort(
                    (a, b) =>
                      (troubleRank[a.state] ?? 9) - (troubleRank[b.state] ?? 9),
                  )[0];
                if (troubled) {
                  label = troubled.name;
                  fact = words[troubled.state];
                  factTone =
                    troubled.state === "off" || troubled.state === "blocked"
                      ? "danger"
                      : "muted";
                } else if (
                  content.goals.length > 0 &&
                  content.goals.every((goal) => goal.state === "on")
                ) {
                  fact = t("web.spaceOverview.overview.phoneGoalsOnTrack");
                  factTone = "success";
                }
              } else if (content.type === "agents") {
                const failedCount =
                  props.failedTasks?.count ??
                  content.data.records.filter(
                    (record) => record.state === "failed",
                  ).length;
                if (!showLeadingFailed && failedCount > 0) {
                  fact = t("web.spaceOverview.overview.failedCount", {
                    count: failedCount,
                  });
                  factTone = "danger";
                } else {
                  const workingCount =
                    content.data.counts?.working ??
                    content.data.records.filter(
                      (record) => record.state === "working",
                    ).length;
                  if (workingCount > 0) {
                    fact = t("web.spaceOverview.overview.phoneWorkingCount", {
                      count: workingCount,
                    });
                    factTone = "success";
                  }
                }
              } else if (content.type === "waiting") {
                if (content.waitCount > 0) {
                  fact = format.number(content.waitCount);
                  factTone = "muted";
                }
              } else if (content.type === "results") {
                const newCount = content.data.results.filter(
                  (result) => result.review === "to-review",
                ).length;
                if (newCount > 0) {
                  fact = t("web.spaceOverview.overview.phoneNewResultsCount", {
                    count: newCount,
                  });
                  factTone = "muted";
                }
              } else if (content.type === "knowledgeHealth") {
                const total = content.data.totalFlagged;
                if (total !== undefined && total > 0) {
                  fact = format.number(total);
                  factTone = "muted";
                }
              }
            }

            const target = (() => {
              if (widget.retry)
                return { kind: "action" as const, onClick: widget.retry };
              if (
                content.type === "agents" &&
                !showLeadingFailed &&
                hasFailed &&
                failedHref
              )
                return { kind: "href" as const, href: failedHref };
              if (widget.open)
                return { kind: "action" as const, onClick: widget.open };
              if (content.type === "goals" && content.listHref)
                return { kind: "href" as const, href: content.listHref };
              if (content.type === "rows" && content.seeAll) {
                return content.seeAll.href
                  ? { kind: "href" as const, href: content.seeAll.href }
                  : {
                      kind: "action" as const,
                      onClick: content.seeAll.onClick,
                    };
              }
              if (
                (content.type === "agents" ||
                  content.type === "results" ||
                  content.type === "since" ||
                  content.type === "live" ||
                  content.type === "returned" ||
                  content.type === "spend" ||
                  content.type === "pinned" ||
                  content.type === "knowledgeHealth") &&
                content.data.seeAll
              ) {
                return content.data.seeAll.href
                  ? { kind: "href" as const, href: content.data.seeAll.href }
                  : {
                      kind: "action" as const,
                      onClick: content.data.seeAll.onClick,
                    };
              }
              return undefined;
            })();

            if (target?.kind === "href") {
              return (
                <CardSummaryRow
                  key={item.id}
                  icon={widget.icon}
                  label={label}
                  fact={fact}
                  factTone={factTone}
                  href={target.href}
                  onClick={(event) => {
                    followRouteLink(event, target.href, navigation.onNavigate);
                  }}
                  data-layout-kind={item.kind}
                />
              );
            }
            return (
              <CardSummaryRow
                key={item.id}
                icon={widget.icon}
                label={label}
                fact={fact}
                factTone={factTone}
                onClick={target?.onClick}
                data-layout-kind={item.kind}
              />
            );
          });
          if (!leadingFailedRow && rows.every((row) => row === null)) {
            return null;
          }
          return (
            <CardSummaryList
              className={css.phoneSummaryList}
              aria-label={t("web.spaceOverview.overview.overviewLabel")}
            >
              {leadingFailedRow}
              {rows}
            </CardSummaryList>
          );
        })()
      ) : (
        <CardGrid count={displayedItems.length} phone={props.phone}>
          {[
            ...displayedItems,
            ...(layout.removed ?? []).filter(
              ({ id }) => !displayedItems.some((item) => item.id === id),
            ),
          ].map((item) => {
            const widget = widgets[item.kind];
            if (!widget) return null;
            const frame = {
              size: props.phone ? ("phone" as const) : undefined,
              headingLevel: 2 as const,
              plainHeading: true,
              optionsTarget: optionTargets.get(item.id) ?? null,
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
            return (
              <CardGridItem
                key={item.id}
                hidden={layout.removed?.some(({ id }) => id === item.id)}
              >
                {node}
              </CardGridItem>
            );
          })}
        </CardGrid>
      )}
      {props.phone && layoutEditorNode}
      {homePicker && props.phone && (
        <PhoneSheet open onOpenChange={setHomePicker}>
          <PhoneSheetContent
            title={t("web.spaceOverview.overview.homeCardPicker")}
            titleAction={
              <Button
                variant="ghost"
                size="sm"
                onClick={() => {
                  setHomePicker(false);
                }}
              >
                {t("web.spaceOverview.overview.homeCardDone")}
              </Button>
            }
            finalFocus={() => spaceMenuRef.current}
          >
            <div className={css.homeCardSheetBody}>
              <ul className={css.homeCardChoices}>
                {homeCards.map(({ id, widget }) => (
                  <li key={id}>
                    <span className={css.homeCardLabel}>{widget.title}</span>
                    <Button
                      variant="secondary"
                      size="touch"
                      disabled={offline || !widget.addToHome}
                      loading={widget.addingToHome}
                      focusableWhenDisabled
                      onClick={widget.addToHome}
                    >
                      {widget.addedToHome
                        ? t("web.spaceOverview.overview.homeCardAdded")
                        : t("web.spaceOverview.overview.homeCardAdd")}
                    </Button>
                  </li>
                ))}
              </ul>
              {props.receipt && (
                <p className={css.homeCardReceipt} role="status">
                  {props.receipt}
                </p>
              )}
            </div>
          </PhoneSheetContent>
        </PhoneSheet>
      )}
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
  const dock = props.phone && waiting && !props.record && !waitingVisible && (
    <Dock
      variant="workspace"
      label={t("web.spaceOverview.overview.waitingOnYou")}
      summary={
        <span className={css.dockCopy} tabIndex={0}>
          <span>{waitingAskerLabel}</span>
          <span>{waitingQuestion}</span>
        </span>
      }
    >
      <Button
        variant="primary"
        size="page-action"
        render={<a href={waiting.href} />}
        onClick={(event) => {
          followRouteLink(event, waiting.href, navigation.onNavigate);
        }}
      >
        {waiting.request.hold
          ? t("web.spaceOverview.overview.undoInInbox")
          : waiting.canInlineAnswer
            ? t("web.spaceOverview.overview.answer")
            : t("web.spaceOverview.overview.open")}
      </Button>
    </Dock>
  );
  return (
    <div
      className={css.page}
      ref={next}
      tabIndex={-1}
      data-overview-root=""
      data-solo={(solo && !record) || undefined}
    >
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
    </div>
  );
}
