"use client";

import { OverlayPresence } from "../../../../shell/overlay-presence";
import { Button } from "@lorebay/ui/button";
import { Notice } from "@lorebay/ui/notice";
import { SearchField } from "@lorebay/ui/search-field";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import {
  ArchiveCredit,
  PeopleFacts,
  SpaceTile,
  SpaceLedger,
  byAttention,
  type DirectorySpace,
} from "@lorebay/ui/space-card";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import {
  PageListState,
  NoListMatches,
  OfflineNotice,
} from "../../../../shell/state-view";
import {
  ArrowDown,
  ArrowLeft,
  ChevronRight,
  ListFilter,
  LockKeyhole,
  Plus,
} from "lucide-react";
import { useContext, useId, useRef } from "react";
import {
  CreateASpaceView,
  type CreateASpaceViewProps,
  type SpaceDraft,
} from "../create-a-space/create-a-space-view";
import { OwnerJoin, SpaceRecord } from "./space-record";
import { isReleased } from "../../../../capabilities";
import { routePath } from "../../../../routes";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  followRouteLink,
  routeIsVisible,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import css from "./org-spaces-view.module.css";

const filters = {
  all: "All visibility",
  open: "Open",
  private: "Private",
  archived: "Archived",
};
export type SpaceFilter = keyof typeof filters;
export type DirectoryDialogState =
  { kind: "space" | "owner"; id: string } | { kind: "create" };

export interface OrgSpacesViewProps {
  organization: string;
  namespace: string;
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
  page: number;
  dialog?: DirectoryDialogState;
  canJoin: boolean;
  canJoinAsOwner: boolean;
  canRestore: boolean;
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
  receipt?: string;
  onQuery: (value: string) => void;
  onFilter: (value: SpaceFilter) => void;
  onPage: (value: number) => void;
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

const pageSize = 12;
function isSpaceFilter(value: unknown): value is SpaceFilter {
  return typeof value === "string" && Object.hasOwn(filters, value);
}

export function OrgSpacesView({
  organization,
  namespace,
  navigation,
  webBase,
  phone,
  spaces,
  state = "ready",
  query,
  filter,
  page,
  dialog,
  canJoin,
  canJoinAsOwner,
  canRestore,
  create,
  receipt,
  onQuery,
  onFilter,
  onPage,
  onDialog,
  backHref,
  onRetry,
  onJoin,
  onRestore,
  onCreate,
}: OrgSpacesViewProps) {
  const inheritedBase = useContext(FrameWebBase);
  const base = webBase ?? inheritedBase;
  const titleId = useId();
  const moreId = useId();
  const offlineId = useId();
  const more = useRef<HTMLHeadingElement>(null);
  const directory = useRef<HTMLElement>(null);
  const origin = useRef<HTMLElement>(null);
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
  const nameQuery = query.trim().toLocaleLowerCase();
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
  const portfolio = readable.filter(({ archived }) => !archived);
  const matches = (space: DirectorySpace) =>
    (filter === "archived"
      ? Boolean(space.archived)
      : !space.archived &&
        (filter === "all" || space.visibility.toLowerCase() === filter)) &&
    space.name.toLocaleLowerCase().includes(nameQuery);
  const yours = readable.filter(matches).sort(byAttention);
  const ledgerIds = new Set(readable.map(({ id }) => id));
  const others = spaces.filter(
    (space) => !ledgerIds.has(space.id) && matches(space),
  );
  const pageCount = Math.max(1, Math.ceil(yours.length / pageSize));
  const shownPage = Math.max(0, Math.min(page, pageCount - 1));
  const rows = yours.slice(shownPage * pageSize, (shownPage + 1) * pageSize);
  const selected =
    dialog && "id" in dialog
      ? spaces.find(({ id }) => id === dialog.id)
      : undefined;
  const size = phone ? "touch" : "lg";
  const moreTitle = `More in ${organization}`;
  const empty = !loading && state !== "error" && spaces.length === 0;
  const mayCreate = Boolean(
    create &&
    (!create.personal || isReleased("personal_spaces", navigation.released)),
  );
  const showCreate = mayCreate && !dialog && (state === "ready" || offline);
  const canChangeMembership =
    canJoin && state === "ready" && routeIsVisible(navigation, "space");
  const mayJoin = (space: DirectorySpace) =>
    canJoin &&
    routeIsVisible(navigation, "space") &&
    !space.joined &&
    !space.archived &&
    (space.visibility === "Open" || canJoinAsOwner);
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
  const close = () => {
    onDialog();
  };

  const modal = (
    <OverlayPresence
      key={namespace}
      selection={selection}
      selectionKey={
        selection &&
        ("space" in selection
          ? `${namespace}:${selection.kind}:${selection.space.id}`
          : `${namespace}:create`)
      }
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
              onJoin={(space) => {
                if (lifecycle.open && canChangeMembership && mayJoin(space))
                  onJoin(space);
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
            canJoin={mayJoin(shown.space)}
            canRestore={
              canRestore &&
              Boolean(shown.space.archived) &&
              Boolean(href) &&
              state === "ready"
            }
            onClose={close}
            onJoin={(space) => {
              if (lifecycle.open && canChangeMembership && mayJoin(space))
                onJoin(space);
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
    onJoin(space);
  }

  function clear() {
    onQuery("");
    onFilter("all");
    onPage(0);
    directory.current?.querySelector("input")?.focus();
  }

  function browse(space: DirectorySpace) {
    const href = openHref(space);
    const privateSpace = space.visibility === "Private";
    const details = (
      <>
        <bdi>{space.name}</bdi>
        <ChevronRight className={css.chevron} aria-hidden="true" />
      </>
    );
    return (
      <li className={css.joinableRow} key={space.id}>
        <div className={css.identity}>
          {looks && <SpaceTile space={space} />}
          <div className={css.identityText}>
            <h3>
              {href ? (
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
            {href && space.archived ? (
              <ArchiveCredit space={space} />
            ) : privateSpace ? (
              <p className={css.visibility}>
                <LockKeyhole size={14} aria-hidden="true" />
                Private
              </p>
            ) : null}
            {(!privateSpace || href) && space.about && <p>{space.about}</p>}
          </div>
        </div>
        {!privateSpace && <PeopleFacts space={space} />}
        {mayJoin(space) && (
          <Button
            size={size}
            disabled={!canChangeMembership}
            aria-describedby={offline ? offlineId : undefined}
            variant="secondary"
            className={css.join}
            aria-label={
              privateSpace
                ? `Join as Space owner… ${space.name}`
                : `Join ${space.name}`
            }
            onClick={() => {
              selectJoin(space);
            }}
          >
            {privateSpace ? "Join as Space owner…" : "Join"}
          </Button>
        )}
      </li>
    );
  }

  const createAction = showCreate && (
    <Button
      className={css.create}
      variant="primary"
      size={size}
      leadingIcon={Plus}
      disabled={offline}
      aria-describedby={offline ? offlineId : undefined}
      onClick={() => {
        open({ kind: "create" });
      }}
    >
      Create a space
    </Button>
  );
  const controls = (
    <div className={css.listHead}>
      {others.length > 0 && rows.length > 0 && (
        <Button
          className={css.moreLink}
          variant="ghost"
          size={size}
          trailingIcon={ArrowDown}
          onClick={() => {
            more.current?.scrollIntoView({ block: "start" });
            more.current?.focus({ preventScroll: true });
          }}
        >
          {moreTitle} <span className={css.moreCount}>{others.length}</span>
        </Button>
      )}
      <div className={css.tools}>
        <SearchField
          data-section-search=""
          className={css.search}
          label="Search spaces"
          placeholder="Search spaces"
          value={query}
          onValueChange={(value) => {
            onQuery(value);
            onPage(0);
          }}
          shortcutScope={directory}
        />
        <Select
          value={filter}
          onValueChange={(value) => {
            if (!isSpaceFilter(value)) return;
            onFilter(value);
            onPage(0);
          }}
          presentation={phone ? "sheet" : "popover"}
        >
          <SelectTrigger
            className={css.filter}
            aria-label={
              filter === "all" ? filters.all : filters[filter] + " visibility"
            }
          >
            <ListFilter size={16} aria-hidden="true" />
            <SelectValue>{filters[filter]}</SelectValue>
          </SelectTrigger>
          <SelectContent aria-label="Space visibility">
            <SelectList>
              {Object.entries(filters).map(([key, label]) => (
                <SelectItem key={key} value={key}>
                  {label}
                </SelectItem>
              ))}
            </SelectList>
          </SelectContent>
        </Select>
      </div>
      {yours.length === 0 && others.length === 0 && (
        <div className={css.noMatch}>
          <NoListMatches message="No match" onClear={clear} />
        </div>
      )}
    </div>
  );
  const pager = pageCount > 1 && (
    <nav className={css.pager} aria-label="Your spaces pages">
      <p role="status">
        {shownPage * pageSize + 1}–
        {Math.min((shownPage + 1) * pageSize, yours.length)} of {yours.length}{" "}
        spaces
      </p>
      <div>
        <Button
          size={size}
          disabled={shownPage === 0}
          onClick={() => {
            onPage(shownPage - 1);
          }}
        >
          Previous
        </Button>
        <Button
          size={size}
          disabled={shownPage + 1 >= pageCount}
          onClick={() => {
            onPage(shownPage + 1);
          }}
        >
          Next
        </Button>
      </div>
    </nav>
  );

  const directoryView = (
    <section
      className={css.page}
      data-phone={phone || undefined}
      aria-labelledby={titleId}
      ref={directory}
    >
      <header className={css.heading}>
        <h1 id={titleId}>All spaces</h1>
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
            Back
          </Button>
        )}
        {!phone && !empty && createAction}
      </header>
      {offline && (
        <div id={offlineId}>
          <OfflineNotice onRetry={onRetry} />
        </div>
      )}
      {receipt && (
        <Notice role="status" tone="success">
          {receipt}
        </Notice>
      )}
      {state === "error" ? (
        <PageListState
          title="Couldn’t load spaces"
          line="Try again in a moment."
          action={{ label: "Try again", onClick: onRetry }}
          pose="error"
        />
      ) : empty ? (
        <PageListState
          title="No spaces yet"
          line={`Spaces that ${organization}’s owners and admins create will appear here.`}
          action={
            showCreate && !offline
              ? {
                  label: "Create a space",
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
            portfolio={portfolio}
            loading={loading}
            showOverview={!nameQuery && filter === "all"}
            title={filter === "archived" ? "Archived spaces" : "Your spaces"}
            controls={controls}
            pager={pager}
            onOpen={openSpace}
          />
          {!loading && others.length > 0 && (
            <section className={css.more} aria-labelledby={moreId}>
              <h2 tabIndex={-1} ref={more} id={moreId}>
                {moreTitle}
              </h2>
              <ul className={css.list} role="list">
                {others.map(browse)}
              </ul>
            </section>
          )}
        </>
      )}
      {phone && !empty && createAction}
    </section>
  );
  return (
    <>
      {directoryView}
      {!loading && state !== "error" && modal}
    </>
  );
}
