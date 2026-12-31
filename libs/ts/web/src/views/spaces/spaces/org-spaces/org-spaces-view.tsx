"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { DisplayMenu, useDisplayChoice } from "@lorebay/ui/display-menu";
import { EmptyState } from "@lorebay/ui/empty-state";
import { matchesFoldedText, useFormats } from "@lorebay/ui/format";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import { Pagination, type PaginationLabels } from "@lorebay/ui/pagination";
import { PhoneSheet, PhoneSheetContent } from "@lorebay/ui/phone-sheet";
import { SearchField } from "@lorebay/ui/search-field";
import {
  ArchiveCredit,
  PeopleFacts,
  SpaceLedger,
  SpaceTile,
  byAttention,
  type DirectorySpace,
} from "@lorebay/ui/space-card";
import { Tile } from "@lorebay/ui/tile";
import {
  ArrowLeft,
  ChevronRight,
  Ellipsis,
  LockKeyhole,
  Plus,
} from "lucide-react";
import {
  useContext,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { isReleased } from "../../../../capabilities";
import { routePath } from "../../../../routes";
import {
  FrameSingleKeys,
  FrameWebBase,
  PhoneHeaderEnd,
} from "../../../../shell/app-frame";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import { motionReduced } from "../../../../shell/list-motion";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { OverlayPresence } from "../../../../shell/overlay-presence";
import {
  allowedRouteHref,
  followRouteLink,
  routeIsVisible,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import { OfflineNotice, PageListState } from "../../../../shell/state-view";
import { useWebSettings } from "../../../../shell/web-settings";
import {
  CreateASpaceView,
  type CreateASpaceViewProps,
  type SpaceDraft,
} from "../create-a-space/create-a-space-view";
import css from "./org-spaces-view.module.css";
import { OwnerJoin, SpaceRecord } from "./space-record";

const filterKeys = {
  open: "web.spaces.orgSpaces.open",
  private: "web.spaces.orgSpaces.private",
  archived: "web.spaces.orgSpaces.archived",
} as const;
export type SpaceFilter = "all" | keyof typeof filterKeys;
export type DirectoryDialogState =
  { kind: "space" | "owner"; id: string } | { kind: "create" };

const displayDefaults = {
  facts: {
    peopleAndAgents: false,
    about: false,
  },
} as const;

export interface OrgSpacesViewProps {
  organization: string;
  namespace: string;
  viewerId?: string;
  navigation: RouteNavigation;
  webBase?: string;
  phone: boolean;
  spaces: readonly DirectorySpace[];
  state?:
    | "ready"
    | "loading"
    | "offline"
    | "offline-empty"
    | "error"
    | "unknown"
    | "no-access";
  query: string;
  filter: SpaceFilter;
  /** `page` and `morePage` count from 0. */
  page: number;
  morePage: number;
  /**
   * Each space's latest Join, by space ID: `pending` from the press, then a refusal if there is one.
   * Keep `pending` until `spaces` and the frame's links show the space as joined, then remove the entry and set `receipt` in that same update.
   */
  joins?: Readonly<Partial<Record<string, WriteOutcome>>>;
  dialog?: DirectoryDialogState;
  canJoin: boolean;
  canJoinAsOwner: boolean;
  /** Takes the place of "Private" on a Private space the person isn't in. */
  privateSpaceReach?: ReactNode;
  restorable?: ReadonlySet<string>;
  restores?: Readonly<Partial<Record<string, WriteOutcome>>>;
  showVisibility?: boolean;
  showArchivedFilter?: boolean;
  create?: Omit<
    CreateASpaceViewProps,
    | "phone"
    | "navigation"
    | "namespace"
    | "webBase"
    | "organization"
    | "origin"
    | "onClose"
    | "onCreate"
    | "lifecycle"
  >;
  /** Says what a write did. A Join sets it in the same update that removes its `joins` entry. */
  receipt?: string;
  onQuery: (value: string) => void;
  onFilter: (value: SpaceFilter) => void;
  onPage: (value: number) => void;
  onMorePage: (value: number) => void;
  onDialog: (dialog?: DirectoryDialogState) => void;
  backHref?: string;
  onRetry: () => void;
  onJoin: (space: DirectorySpace) => void;
  onRestore: (space: DirectorySpace) => void;
  onCreate: (draft: SpaceDraft) => void;
}

type DirectorySelection =
  | { kind: "space" | "owner"; space: DirectorySpace }
  | { kind: "create"; create: NonNullable<OrgSpacesViewProps["create"]> };

function isSpaceFilter(value: unknown): value is SpaceFilter {
  return (
    value === "all" ||
    (typeof value === "string" && Object.hasOwn(filterKeys, value))
  );
}

function pageOf<T>(items: readonly T[], page: number, pageSize: number) {
  const last = Math.max(0, Math.ceil(items.length / pageSize) - 1);
  const shown = Math.max(0, Math.min(page, last));
  return {
    rows: items.slice(shown * pageSize, (shown + 1) * pageSize),
    shown,
  };
}

function SpacePages({
  label,
  total,
  page,
  pageSize,
  onPage,
}: {
  label: string;
  total: number;
  page: number;
  pageSize: number;
  onPage: (value: number) => void;
}) {
  const t = useTranslations();
  if (total <= pageSize) return null;
  const paginationLabels: PaginationLabels = {
    previous: t("web.spaces.orgSpaces.previous"),
    previousPage: t("web.spaces.orgSpaces.previousPage"),
    next: t("web.spaces.orgSpaces.next"),
    nextPage: t("web.spaces.orgSpaces.nextPage"),
    page: (number) => t("web.spaces.orgSpaces.pageLabel", { page: number }),
    range: (range, count) =>
      t.rich("web.spaces.orgSpaces.pageRange", {
        range: () => range,
        total: () => count,
      }),
  };
  return (
    <Pagination
      className={css.pager}
      aria-label={label}
      size="regular"
      rangeTypography="body"
      page={page + 1}
      total={total}
      pageSize={pageSize}
      labels={paginationLabels}
      onPageChange={(next) => {
        onPage(next - 1);
      }}
    />
  );
}

export function OrgSpacesView({
  organization,
  namespace,
  viewerId,
  navigation,
  webBase,
  phone,
  spaces,
  state = "ready",
  query,
  filter,
  page,
  morePage,
  joins = {},
  dialog,
  canJoin,
  canJoinAsOwner,
  privateSpaceReach,
  restorable,
  restores = {},
  showVisibility = true,
  showArchivedFilter = true,
  create,
  receipt,
  onQuery,
  onFilter,
  onPage,
  onMorePage,
  onDialog,
  backHref,
  onRetry,
  onJoin,
  onRestore,
  onCreate,
}: OrgSpacesViewProps) {
  const t = useTranslations();
  const inheritedBase = useContext(FrameWebBase);
  const singleKeys = useContext(FrameSingleKeys);
  const base = webBase ?? inheritedBase;
  const titleId = useId();
  const moreId = useId();
  const offlineId = useId();
  const more = useRef<HTMLHeadingElement>(null);
  const directory = useRef<HTMLElement>(null);
  const origin = useRef<HTMLElement>(null);
  const receiptLine = useRef<HTMLDivElement>(null);
  const joining = useRef(new Set<string>());
  const dialogShown = useRef(false);
  const openedHere = useRef(false);
  const scrollToReceipt = useRef(false);
  const [phoneActionSheetOpen, setPhoneActionSheetOpen] = useState(false);
  const [choice, updateChoice, resetChoice] = useDisplayChoice({
    listKind: "org-spaces",
    person: viewerId,
    defaults: displayDefaults,
  });
  const showPeopleAndAgents = Boolean(choice.facts.peopleAndAgents);
  const showAbout = Boolean(choice.facts.about);
  const webSettings = useWebSettings();
  const searchAfter = webSettings.lists.searchAfter;
  const pageSize = webSettings.lists.cards;
  const loading = state === "loading";
  const offline = state === "offline";
  const unavailable =
    state === "unknown" || state === "no-access" || state === "offline-empty";
  const directoryHref = allowedRouteHref(
    base,
    navigation,
    routePath("namespace", { namespace }),
    "namespace",
    { params: { namespace } },
  );
  const back = allowedRouteHref(base, navigation, backHref);
  const format = useFormats();
  const openHref = (space: DirectorySpace) =>
    allowedRouteHref(base, navigation, space.href, "space", {
      spaceId: space.id,
    });
  const looks = isReleased("space_looks", navigation.released);
  const readable = spaces.flatMap((space) => {
    const href = openHref(space);
    return space.joined && href
      ? [
          {
            ...space,
            href,
            icon: looks ? space.icon : "",
            tint: looks ? space.tint : (1 as const),
          },
        ]
      : [];
  });
  const matches = (space: DirectorySpace) =>
    (filter === "archived"
      ? Boolean(space.archived)
      : !space.archived &&
        (filter === "all" || space.visibility.toLowerCase() === filter)) &&
    matchesFoldedText(space.name, query);
  const yours = readable
    .filter(matches)
    .sort((a, b) => byAttention(a, b, format.compare));
  const ledgerIds = new Set(readable.map(({ id }) => id));
  const others = spaces.filter(
    (space) => !ledgerIds.has(space.id) && matches(space),
  );
  const yourPages = pageOf(yours, page, pageSize);
  const morePages = pageOf(others, morePage, pageSize);
  const rows = yourPages.rows;
  const selectedId = dialog && "id" in dialog ? dialog.id : undefined;
  const selected = spaces.find(({ id }) => id === selectedId);
  const size = phone ? "touch" : "lg";
  const moreTitle = t("web.spaces.orgSpaces.youCanJoin");
  const empty = !loading && state !== "error" && spaces.length === 0;
  const showSearchField =
    spaces.length > searchAfter || query.trim().length > 0;
  const mayCreate = Boolean(
    create &&
    (!create.personal || isReleased("personal_spaces", navigation.released)),
  );
  const showCreate = mayCreate && (state === "ready" || offline);
  const canChangeMembership =
    canJoin && state === "ready" && routeIsVisible(navigation, "space");
  const mayJoin = (space: DirectorySpace) =>
    canJoin &&
    routeIsVisible(navigation, "space") &&
    !space.joined &&
    !space.archived &&
    (space.visibility === "Open" ? space.joinable !== false : canJoinAsOwner);
  const selection: DirectorySelection | undefined =
    !dialog || unavailable || loading || state === "error"
      ? undefined
      : dialog.kind === "create"
        ? state === "ready" && mayCreate && create
          ? { kind: "create", create }
          : undefined
        : selected &&
            (dialog.kind === "space" ||
              (canChangeMembership &&
                selected.visibility === "Private" &&
                mayJoin(selected)))
          ? { kind: dialog.kind, space: selected }
          : undefined;
  // Each opened dialog gets a number, so an answer shown in it ends with it.
  const openId =
    selection && "space" in selection ? selection.space.id : undefined;
  const dialogKey =
    selection && `${namespace}:${selection.kind}:${openId ?? ""}`;
  const [opening, setOpening] = useState({ dialogKey, number: 1 });
  const [answeredIn, setAnsweredIn] = useState<
    Readonly<Partial<Record<string, number>>>
  >(openId ? { [openId]: 1 } : {});
  if (opening.dialogKey !== dialogKey) {
    const number = dialogKey ? opening.number + 1 : opening.number;
    setOpening({ dialogKey, number });
    // A waiting Join is answered in its space's open dialog, or else in its row.
    const waiting = Object.keys(joins).filter(
      (id) => joins[id]?.kind === "pending",
    );
    setAnsweredIn((places) => ({
      ...places,
      ...Object.fromEntries(
        waiting.map((id) => [id, id === openId ? number : undefined]),
      ),
    }));
  }
  const joinPending = ({ id }: DirectorySpace) => joins[id]?.kind === "pending";
  const dialogOutcome = ({ id }: DirectorySpace) =>
    answeredIn[id] === opening.number ? joins[id] : undefined;
  const close = () => {
    onDialog();
  };
  useLayoutEffect(() => {
    const dialogClosed = dialogShown.current && !dialog;
    const dialogOpened = Boolean(dialog) && !dialogShown.current;
    dialogShown.current = Boolean(dialog);
    // A dialog the frame opened has no recorded opener; null makes it return to its real one.
    if (dialogOpened && !openedHere.current) origin.current = null;
    if (dialog) openedHere.current = false;
    for (const id of joining.current) {
      const joined = spaces.some((space) => space.id === id && space.joined);
      const outcome = joins[id];
      if (outcome?.kind === "pending" || (!joined && !outcome)) continue;
      joining.current.delete(id);
      // An outcome means this Join gave no new line.
      if (!joined || outcome || !receiptLine.current) continue;
      // Focus elsewhere means the reader moved on, unless a closing dialog put it there.
      const focusNow = dialogClosed || document.activeElement === document.body;
      // An open dialog whose opener has left returns focus to the line.
      const focusLater = dialog && origin.current?.isConnected === false;
      if (!focusNow && !focusLater) continue;
      origin.current = receiptLine.current;
      scrollToReceipt.current = true;
      if (focusNow) receiptLine.current.focus({ preventScroll: true });
    }
  });
  function join(space: DirectorySpace) {
    if (joinPending(space)) return;
    if (space.visibility === "Open") joining.current.add(space.id);
    setAnsweredIn((places) => ({
      ...places,
      [space.id]: space.id === openId ? opening.number : undefined,
    }));
    onJoin(space);
  }
  function narrow() {
    onPage(0);
    onMorePage(0);
  }

  const modal = (
    <OverlayPresence
      key={namespace}
      selection={selection}
      selectionKey={dialogKey}
    >
      {(shown, lifecycle) => {
        if (shown.kind === "create")
          return (
            <CreateASpaceView
              {...shown.create}
              lifecycle={lifecycle}
              navigation={navigation}
              namespace={namespace}
              webBase={base}
              organization={organization}
              phone={phone}
              origin={origin}
              onClose={close}
              onCreate={(draft) => {
                if (lifecycle.open && state === "ready") onCreate(draft);
              }}
            />
          );
        if (shown.kind === "owner")
          return (
            <OwnerJoin
              lifecycle={lifecycle}
              space={shown.space}
              phone={phone}
              organization={organization}
              origin={origin}
              onClose={close}
              joining={joinPending(shown.space)}
              outcome={dialogOutcome(shown.space)}
              onJoin={(space) => {
                if (lifecycle.open && canChangeMembership && mayJoin(space))
                  join(space);
              }}
            />
          );
        const href = openHref(shown.space);
        return (
          <SpaceRecord
            lifecycle={lifecycle}
            space={shown.space}
            openHref={href}
            phone={phone}
            origin={origin}
            offline={offline}
            showLooks={looks}
            showGoals={routeIsVisible(navigation, "goals")}
            canJoin={mayJoin(shown.space)}
            canRestore={
              restorable?.has(shown.space.id) === true &&
              Boolean(shown.space.archived) &&
              state === "ready"
            }
            onClose={close}
            joining={joinPending(shown.space)}
            outcome={
              shown.space.archived
                ? restores[shown.space.id]
                : dialogOutcome(shown.space)
            }
            onJoin={(space) => {
              if (lifecycle.open && canChangeMembership && mayJoin(space))
                join(space);
            }}
            onRestore={(space) => {
              if (lifecycle.open && state === "ready") onRestore(space);
            }}
            onNavigate={navigation.onNavigate}
            onConfirmOwner={(space) => {
              if (lifecycle.open && canChangeMembership && mayJoin(space))
                onDialog({ kind: "owner", id: space.id });
            }}
          />
        );
      }}
    </OverlayPresence>
  );

  if (
    !routeIsVisible(navigation, "namespace") ||
    navigation.namespace !== namespace
  )
    return null;
  if (!directoryHref && !unavailable)
    return (
      <AddressStateView
        state="no-access"
        phone={phone}
        backHref={back}
        onNavigate={navigation.onNavigate}
      />
    );

  if (unavailable) {
    return (
      <>
        {state === "offline-empty" ? (
          <AddressStateView state="offline" onRetry={onRetry} phone={phone} />
        ) : (
          <AddressStateView
            state={state}
            backHref={back}
            onNavigate={navigation.onNavigate}
            phone={phone}
          />
        )}
      </>
    );
  }

  function open(next: DirectoryDialogState) {
    openedHere.current = true;
    const focused = document.activeElement;
    origin.current =
      focused instanceof HTMLElement && focused !== document.body
        ? focused
        : null;
    onDialog(next);
  }

  function openSpace(space: DirectorySpace) {
    open({ kind: "space", id: space.id });
  }

  function selectJoin(space: DirectorySpace) {
    if (!canChangeMembership || !mayJoin(space)) return;
    if (space.visibility === "Private") {
      if (canJoinAsOwner) open({ kind: "owner", id: space.id });
      return;
    }
    join(space);
  }

  function clear() {
    onQuery("");
    onFilter("all");
    narrow();
    directory.current?.querySelector("input")?.focus();
  }

  function browse(space: DirectorySpace) {
    const href = openHref(space);
    const privateSpace = space.visibility === "Private";
    const identityOnly = !space.joined && space.joinable === false;
    const details = <bdi>{space.name}</bdi>;
    const rowOutcome = answeredIn[space.id] ? undefined : joins[space.id];
    return (
      <li className={css.joinableRow} key={space.id}>
        <div className={css.joinableMain}>
          {looks && <SpaceTile space={space} />}
          <div className={css.identityText}>
            <div className={css.nameLine}>
              <h3 dir="auto">
                {identityOnly && !mayJoin(space) ? (
                  details
                ) : href ? (
                  <a
                    className={css.name}
                    href={href}
                    onClick={(event) => {
                      followRouteLink(event, href, () => {
                        openSpace(space);
                      });
                    }}
                  >
                    {details}
                  </a>
                ) : (
                  <button
                    className={css.name}
                    type="button"
                    onClick={() => {
                      openSpace(space);
                    }}
                  >
                    {details}
                  </button>
                )}
              </h3>
              {privateSpace && (
                <LockKeyhole
                  className={css.lock}
                  size={14}
                  {...(!space.joined && privateSpaceReach
                    ? { "aria-hidden": true as const }
                    : {
                        role: "img" as const,
                        "aria-label": t("web.spaces.orgSpaces.private"),
                      })}
                />
              )}
              {privateSpace && !space.joined && privateSpaceReach && (
                <span className={css.visibility}>{privateSpaceReach}</span>
              )}
            </div>
            {!phone && space.joined && space.archived && (
              <ArchiveCredit space={space} />
            )}
            {!phone && showAbout && (!privateSpace || href) && space.about && (
              <p className={css.about} dir="auto">
                {space.about}
              </p>
            )}
          </div>
        </div>
        <div className={css.joinableEnd}>
          {!phone && showPeopleAndAgents && !privateSpace && (
            <PeopleFacts space={space} className={css.people} />
          )}
          {!phone && mayJoin(space) && (
            <Button
              size="md"
              disabled={!canChangeMembership}
              loading={joinPending(space)}
              aria-describedby={offline ? offlineId : undefined}
              variant="secondary"
              className={css.join}
              aria-label={
                privateSpace
                  ? t("web.spaces.orgSpaces.joinAsOwnerLabel", {
                      space: `\u2068${space.name}\u2069`,
                    })
                  : t("web.spaces.orgSpaces.joinLabel", {
                      space: `\u2068${space.name}\u2069`,
                    })
              }
              onClick={() => {
                selectJoin(space);
              }}
            >
              {privateSpace
                ? t("web.spaces.orgSpaces.joinAsOwner")
                : t("web.spaces.orgSpaces.join")}
            </Button>
          )}
          {phone && !(identityOnly && !mayJoin(space)) && (
            <ChevronRight className={css.chevron} aria-hidden="true" />
          )}
        </div>
        {rowOutcome && (
          <OutcomeLine className={css.outcome} outcome={rowOutcome} />
        )}
      </li>
    );
  }

  const visibilityOptions = (
    Object.keys(filterKeys) as (keyof typeof filterKeys)[]
  )
    .filter((key) => (key === "archived" ? showArchivedFilter : showVisibility))
    .map((key) => ({ id: key, label: t(filterKeys[key]) }));

  const displayChanged = filter !== "all" || showPeopleAndAgents || showAbout;

  const displayMenu = (
    <DisplayMenu
      presentation={phone ? "sheet" : "popover"}
      iconOnly={phone}
      triggerIcon={phone ? Ellipsis : undefined}
      triggerLabel={t("web.spaces.orgSpaces.display")}
      filters={
        visibilityOptions.length > 0
          ? [
              {
                id: "visibility",
                label: t("web.spaces.orgSpaces.visibilityFilter"),
                options: visibilityOptions,
                value: filter === "all" ? "__all__" : filter,
                onChange: (value) => {
                  const next = value === "__all__" ? "all" : value;
                  if (!isSpaceFilter(next)) return;
                  onFilter(next);
                  narrow();
                },
              },
            ]
          : []
      }
      facts={
        phone
          ? undefined
          : [
              {
                id: "peopleAndAgents",
                label: t("web.spaces.orgSpaces.showPeopleAndAgents"),
                shown: showPeopleAndAgents,
              },
              {
                id: "about",
                label: t("web.spaces.orgSpaces.showAbout"),
                shown: showAbout,
              },
            ]
      }
      onFactChange={(id, shown) => {
        updateChoice({ facts: { [id]: shown } });
      }}
      changed={displayChanged}
      onReset={() => {
        onFilter("all");
        resetChoice();
        narrow();
      }}
    />
  );

  const createAction = showCreate && (
    <Button
      className={css.create}
      variant="primary"
      size="md"
      leadingIcon={Plus}
      disabled={offline}
      aria-describedby={offline ? offlineId : undefined}
      onClick={() => {
        open({ kind: "create" });
      }}
    >
      {t("web.spaces.orgSpaces.createSpace")}
    </Button>
  );

  const hasJoinable = filter !== "archived" && others.length > 0;
  const showPhoneFooterAction =
    phone && !empty && state !== "error" && (showCreate || hasJoinable);
  const phoneActionLabel =
    showCreate && hasJoinable
      ? t("web.spaces.orgSpaces.joinOrCreate")
      : showCreate
        ? t("web.spaces.orgSpaces.createSpace")
        : t("web.spaces.orgSpaces.browseJoinable");

  const searchControl = showSearchField ? (
    <SearchField
      data-section-search=""
      className={css.search}
      label={t("web.spaces.orgSpaces.searchSpaces")}
      placeholder={t("web.spaces.orgSpaces.searchSpaces")}
      value={query}
      onValueChange={(value) => {
        onQuery(value);
        narrow();
      }}
      showShortcutHint={singleKeys}
    />
  ) : undefined;

  const noMatch = yours.length === 0 && others.length === 0;
  const controls = noMatch ? (
    <EmptyState
      className={css.noMatch}
      reason="filtered"
      title={<span role="status">{t("web.spaces.orgSpaces.noMatch")}</span>}
      description={null}
      action={
        <Button variant="ghost" size="page-action" onClick={clear}>
          {t("web.spaces.orgSpaces.clear")}
        </Button>
      }
    />
  ) : undefined;

  const directoryView = (
    <section
      className={css.page}
      data-phone={phone || undefined}
      data-list-keys="li:has(h3)"
      data-list-opener="h3 a[href], h3 button"
      aria-labelledby={titleId}
      ref={directory}
    >
      <header className={css.heading}>
        <div className={css.titleGroup}>
          <h1 id={titleId}>{t("web.spaces.orgSpaces.allSpaces")}</h1>
          {back && (
            <Button
              size={size}
              variant="ghost"
              leadingIcon={ArrowLeft}
              render={<a href={back} />}
              onClick={(event) => {
                followRouteLink(event, back, navigation.onNavigate);
              }}
            >
              {t("web.spaces.orgSpaces.back")}
            </Button>
          )}
        </div>
        {!empty && state !== "error" && (
          <div className={css.headActions}>
            {!phone && searchControl}
            {!phone && displayMenu}
            {!phone && createAction}
          </div>
        )}
      </header>
      {phone && !empty && state !== "error" && (
        <PhoneHeaderEnd>{displayMenu}</PhoneHeaderEnd>
      )}
      {phone && !empty && state !== "error" && showSearchField && (
        <div className={css.phoneSearch}>{searchControl}</div>
      )}
      {offline ? (
        <div id={offlineId}>
          <OfflineNotice onRetry={onRetry} />
        </div>
      ) : (
        <FrameOfflineNotice />
      )}
      {receipt && (
        <Notice
          ref={receiptLine}
          className={css.receipt}
          role="status"
          tone="success"
          tabIndex={-1}
          onFocus={(event) => {
            if (!scrollToReceipt.current) return;
            scrollToReceipt.current = false;
            // Centered, a line near the top brings the page's heading with it.
            event.currentTarget.scrollIntoView({
              block: "center",
              behavior: motionReduced() ? "instant" : "smooth",
            });
          }}
        >
          {receipt}
        </Notice>
      )}
      {state === "error" ? (
        <PageListState
          title={t("web.spaces.orgSpaces.loadErrorTitle")}
          line={t("web.spaces.orgSpaces.loadErrorLine")}
          action={{
            label: t("web.spaces.orgSpaces.tryAgain"),
            onClick: onRetry,
          }}
          pose="error"
        />
      ) : empty ? (
        <PageListState
          title={t("web.spaces.orgSpaces.emptyTitle")}
          line={t("web.spaces.orgSpaces.emptyLine")}
          action={
            showCreate && !offline
              ? {
                  label: t("web.spaces.orgSpaces.createSpace"),
                  onClick: () => {
                    open({ kind: "create" });
                  },
                }
              : undefined
          }
        />
      ) : (
        <>
          <SpaceLedger
            spaces={rows}
            loading={loading}
            showGoals={routeIsVisible(navigation, "goals")}
            shownFacts={{
              peopleAndAgents: showPeopleAndAgents,
              about: showAbout,
            }}
            phone={phone}
            hideTitle={filter !== "archived"}
            title={
              filter === "archived"
                ? t("web.spaces.orgSpaces.archivedSpaces")
                : t("web.spaces.orgSpaces.yourSpaces")
            }
            controls={controls}
            trailingRow={
              showPhoneFooterAction && others.length === 0 ? (
                <li className={css.phoneActionRow}>
                  <button
                    type="button"
                    className={css.phoneActionButton}
                    disabled={offline}
                    aria-describedby={offline ? offlineId : undefined}
                    onClick={() => {
                      if (showCreate && hasJoinable) {
                        setPhoneActionSheetOpen(true);
                      } else if (showCreate) {
                        open({ kind: "create" });
                      } else {
                        more.current?.scrollIntoView({ block: "start" });
                        more.current?.focus({ preventScroll: true });
                      }
                    }}
                  >
                    <Tile icon={Plus} size="md" aria-hidden="true" />
                    <span className={css.phoneActionLabel}>
                      {phoneActionLabel}
                    </span>
                    <ChevronRight className={css.chevron} aria-hidden="true" />
                  </button>
                </li>
              ) : undefined
            }
            pager={
              <SpacePages
                label={t("web.spaces.orgSpaces.yourSpacesPages")}
                total={yours.length}
                page={yourPages.shown}
                pageSize={pageSize}
                onPage={onPage}
              />
            }
            onOpen={openSpace}
          />
          {!loading && others.length > 0 && (
            <section className={css.more} aria-labelledby={moreId}>
              <h2 tabIndex={-1} ref={more} id={moreId}>
                {moreTitle}
              </h2>
              <ul className={css.list} role="list">
                {morePages.rows.map(browse)}
                {showPhoneFooterAction && (
                  <li className={css.phoneActionRow}>
                    <button
                      type="button"
                      className={css.phoneActionButton}
                      disabled={offline}
                      aria-describedby={offline ? offlineId : undefined}
                      onClick={() => {
                        if (showCreate && hasJoinable) {
                          setPhoneActionSheetOpen(true);
                        } else if (showCreate) {
                          open({ kind: "create" });
                        } else {
                          more.current?.scrollIntoView({ block: "start" });
                          more.current?.focus({ preventScroll: true });
                        }
                      }}
                    >
                      <Tile icon={Plus} size="md" aria-hidden="true" />
                      <span className={css.phoneActionLabel}>
                        {phoneActionLabel}
                      </span>
                      <ChevronRight
                        className={css.chevron}
                        aria-hidden="true"
                      />
                    </button>
                  </li>
                )}
              </ul>
              <SpacePages
                label={t("web.spaces.orgSpaces.youCanJoinPages")}
                total={others.length}
                page={morePages.shown}
                pageSize={pageSize}
                onPage={onMorePage}
              />
            </section>
          )}
        </>
      )}
      {phone && showCreate && hasJoinable && (
        <PhoneSheet
          open={phoneActionSheetOpen}
          onOpenChange={setPhoneActionSheetOpen}
        >
          <PhoneSheetContent
            variant="question"
            title={t("web.spaces.orgSpaces.joinOrCreate")}
          >
            <div className={css.sheetActions}>
              <Button
                variant="primary"
                size="touch"
                disabled={offline}
                onClick={() => {
                  setPhoneActionSheetOpen(false);
                  open({ kind: "create" });
                }}
              >
                {t("web.spaces.orgSpaces.createSpace")}
              </Button>
              <Button
                variant="secondary"
                size="touch"
                onClick={() => {
                  setPhoneActionSheetOpen(false);
                  more.current?.scrollIntoView({ block: "start" });
                  more.current?.focus({ preventScroll: true });
                }}
              >
                {t("web.spaces.orgSpaces.browseJoinable")}
              </Button>
            </div>
          </PhoneSheetContent>
        </PhoneSheet>
      )}
    </section>
  );
  return (
    <>
      {directoryView}
      {!loading && state !== "error" && modal}
    </>
  );
}
