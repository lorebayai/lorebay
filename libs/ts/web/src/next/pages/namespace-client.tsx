"use client";

import type { DirectorySpace } from "@lorebay/ui/space-card";
import type { WriteOutcome } from "@lorebay/ui/outcome-line";
import { SpacePageLoading } from "@lorebay/ui/space-list";
import { useRouter } from "next/navigation";
import {
  startTransition,
  useContext,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { newIdempotencyKey } from "../../shell/action-result";
import {
  basedRouteHref,
  type RouteNavigation,
} from "../../shell/route-navigation";
import { OverlayPresence } from "../../shell/overlay-presence";
import { PersonalLandingView } from "../../views/home/personal-namespace/personal-landing-view";
import {
  CreateASpaceView,
  type CreateASpaceViewProps,
  type SpaceDraft,
} from "../../views/spaces/spaces/create-a-space/create-a-space-view";
import {
  OrgSpacesView,
  type DirectoryDialogState,
} from "../../views/spaces/spaces/org-spaces/org-spaces-view";
import { createSpaceAction, joinSpaceAction } from "../actions/space";
import { StartMove } from "../layouts/moved-address";
import { FocusedRequestClient } from "./focused-request-client";
import { namespaceSearch, type NamespaceQuery } from "./namespace-projection";
import { networkResult } from "./network-result";
import { words } from "./query-values";
import type { FocusedRequestModel } from "./request-projection";
import { useAddressQuery } from "./use-address-query";
import { usePhone } from "./use-phone";
import { useAppRefresh } from "../../shell/navigation";

const keywordLimit = 200;
const keywordCharacter = /\P{White_Space}/u;
const noop = () => {};

type CreationState = {
  pending: boolean;
  refusal?: CreateASpaceViewProps["refusal"];
};

type JoinFeedback = WriteOutcome & { accepted?: string };
const unavailable =
  "Lorebay couldn’t get the result of this change. Try again.";

export function NamespaceLoading() {
  return <SpacePageLoading page="org-spaces" release={0} phone={usePhone()} />;
}

export function NamespaceClient({
  organization,
  namespace,
  navigation,
  webBase,
  spaces,
  query,
  focusedRequest,
  personal,
  spacesTabEmpty,
}: {
  organization: string;
  namespace: string;
  navigation: RouteNavigation;
  webBase: string;
  spaces: readonly DirectorySpace[];
  query: NamespaceQuery;
  focusedRequest?: FocusedRequestModel;
  personal: boolean;
  spacesTabEmpty?: ReactNode;
}) {
  const router = useRouter();
  const startMove = useContext(StartMove);
  const refresh = useAppRefresh();
  const phone = usePhone();
  const [dialog, setDialog] = useState<DirectoryDialogState | undefined>();
  const [creation, setCreation] = useState<CreationState>({ pending: false });
  const [unresolvedSlug, setUnresolvedSlug] = useState<string | undefined>();
  const pending = useRef(false);
  const attempt = useRef<(SpaceDraft & { key: string }) | undefined>(undefined);
  const joining = useRef(new Set<string>());
  const joinKeys = useRef(new Map<string, string>());
  const [joins, setJoins] = useState<Record<string, JoinFeedback>>({});
  const [receipt, setReceipt] = useState<string>();
  const [shown, change] = useAddressQuery(query, namespaceSearch);
  const [searchDraft, setSearchDraft] = useState({
    source: shown.q,
    value: shown.q ?? "",
  });
  if (searchDraft.source !== shown.q) {
    setSearchDraft({
      source: shown.q,
      value:
        shown.q ??
        (keywordCharacter.test(searchDraft.value) ? "" : searchDraft.value),
    });
  }
  const canCreate = navigation.permissions?.has("write_content") ?? false;
  useEffect(() => {
    for (const space of spaces) {
      if (space.joined) joinKeys.current.delete(space.id);
    }
  }, [spaces]);
  const confirmed = Object.entries(joins).find(
    ([id, result]) =>
      spaces.some((space) => space.id === id && space.joined) &&
      (result.kind === "unknown" ||
        (result.accepted !== undefined &&
          navigation.spaces?.some((space) => space.id === id))),
  );
  if (confirmed) {
    const [id, result] = confirmed;
    setJoins(
      Object.fromEntries(Object.entries(joins).filter(([key]) => key !== id)),
    );
    if (result.accepted !== undefined) {
      setReceipt(`You joined ${result.accepted}.`);
      if (dialog?.kind === "space" && dialog.id === id) setDialog(undefined);
    }
  }

  function addressUnavailable(slug: string) {
    if (slug === "settings") return "reserved" as const;
    // Keep retrying an unresolved submit with its stored key even after live refresh lists the new space.
    if (slug === unresolvedSlug) return undefined;
    const href = basedRouteHref(webBase, "space", { namespace, space: slug });
    if (href && spaces.some((space) => space.href === href))
      return "taken" as const;
  }

  async function handleCreate(draft: SpaceDraft) {
    if (!canCreate || pending.current) return;
    pending.current = true;
    setCreation({ pending: true });
    if (
      attempt.current?.name !== draft.name ||
      attempt.current.slug !== draft.slug ||
      attempt.current.visibility !== draft.visibility
    ) {
      attempt.current = {
        ...draft,
        key: newIdempotencyKey(),
      };
    }
    const { key } = attempt.current;
    try {
      const result = await networkResult(() =>
        createSpaceAction({
          namespace,
          name: draft.name,
          slug: draft.slug,
          // The server refuses any visibility in a Personal namespace.
          visibility: personal
            ? undefined
            : draft.visibility === "Private"
              ? "private"
              : "open",
          idempotencyKey: key,
        }),
      );
      if (result.ok) {
        attempt.current = undefined;
        setUnresolvedSlug(undefined);
        setCreation({ pending: false });
        const href = basedRouteHref(webBase, "space", {
          namespace,
          space: result.value.slug,
        });
        startMove(() => {
          setDialog(undefined);
          if (href) router.push(href);
          router.refresh();
        });
        return;
      }
      // Without an answer the space may exist, so retrying the same draft reuses its key.
      if (result.code !== "unavailable") attempt.current = undefined;
      setUnresolvedSlug(result.code === "unavailable" ? draft.slug : undefined);
      const takenSuggestion =
        result.code === "space.slug_taken" && "suggestion" in result
          ? result.suggestion
          : undefined;
      const refusalMessage =
        takenSuggestion !== undefined
          ? `${draft.slug} is taken in ${organization}. Try ${takenSuggestion}.`
          : (result.detail?.replace(
              / is taken in this namespace\./u,
              ` is taken in ${organization}.`,
            ) ?? "Lorebay couldn’t create this space.");
      setCreation({
        pending: false,
        refusal: {
          draft,
          field: "field" in result ? result.field : undefined,
          message: refusalMessage,
        },
      });
    } catch (error) {
      setUnresolvedSlug(draft.slug);
      setCreation({
        pending: false,
        refusal: {
          draft,
          message: unavailable,
        },
      });
      throw error;
    } finally {
      pending.current = false;
    }
  }

  async function handleJoin(space: DirectorySpace) {
    const { id } = space;
    if (
      !space.joinable ||
      joins[id]?.kind === "pending" ||
      joining.current.has(id)
    )
      return;
    joining.current.add(id);
    const key = joinKeys.current.get(id) ?? newIdempotencyKey();
    joinKeys.current.set(id, key);
    setJoins((current) => ({ ...current, [id]: { kind: "pending" } }));
    setReceipt(undefined);
    try {
      const result = await networkResult(() =>
        joinSpaceAction({ namespace, space: id, idempotencyKey: key }),
      );
      if (result.ok) {
        joinKeys.current.delete(id);
        setJoins((current) => ({
          ...current,
          [id]: { kind: "pending", accepted: space.name },
        }));
        startTransition(() => {
          router.refresh();
        });
        return;
      }
      const unresolved = result.code === "unavailable";
      if (!unresolved) joinKeys.current.delete(id);
      setJoins((current) => ({
        ...current,
        [id]: {
          kind: unresolved ? "unknown" : "refused",
          message: "detail" in result ? result.detail : undefined,
        },
      }));
      if (result.code === "not_found.generic") router.refresh();
    } catch (error) {
      // A gateway error page rejects the action, and the join may have landed.
      setJoins((current) => ({
        ...current,
        [id]: { kind: "unknown", message: unavailable },
      }));
      throw error;
    } finally {
      joining.current.delete(id);
    }
  }

  function changeDialog(next?: DirectoryDialogState) {
    if (!pending.current && next?.kind === "create")
      setCreation({ pending: false });
    setDialog(next);
  }

  const pushed = {
    ...navigation,
    onNavigate: (href: string) => {
      router.push(href);
    },
  };
  const create = {
    personal,
    pending: creation.pending,
    refusal: creation.refusal,
    addressUnavailable,
  };

  return (
    <>
      {personal && spaces.length === 0 ? (
        <>
          <PersonalLandingView
            state="ready"
            location="spaces"
            navigation={pushed}
            webBase={webBase}
            phone={phone}
            spacesTabEmpty={phone ? spacesTabEmpty : undefined}
            onCreateSpace={
              canCreate
                ? () => {
                    changeDialog({ kind: "create" });
                  }
                : undefined
            }
          />
          <OverlayPresence
            selection={
              canCreate && dialog?.kind === "create" ? dialog : undefined
            }
            selectionKey={dialog?.kind === "create" ? namespace : undefined}
          >
            {(_, lifecycle) => (
              <CreateASpaceView
                {...create}
                lifecycle={lifecycle}
                phone={phone}
                navigation={pushed}
                namespace={namespace}
                webBase={webBase}
                organization={organization}
                onClose={() => {
                  changeDialog();
                }}
                onCreate={(draft) => {
                  if (lifecycle.open) void handleCreate(draft);
                }}
              />
            )}
          </OverlayPresence>
        </>
      ) : (
        <OrgSpacesView
          organization={organization}
          namespace={namespace}
          navigation={pushed}
          webBase={webBase}
          phone={phone}
          spaces={spaces}
          query={searchDraft.value}
          filter={personal ? "all" : (shown.visibility ?? "all")}
          showVisibility={!personal}
          showArchivedFilter={false}
          page={shown.page - 1}
          morePage={shown.morePage - 1}
          joins={joins}
          receipt={receipt}
          dialog={dialog}
          canJoin
          canJoinAsOwner={false}
          canRestore={false}
          create={canCreate ? create : undefined}
          onQuery={(value) => {
            const draft = Array.from(value.replaceAll("\0", ""))
              .slice(0, keywordLimit)
              .join("");
            setSearchDraft({ source: shown.q, value: draft });
            change({ q: words(draft) });
          }}
          onFilter={(next) => {
            change({
              visibility:
                next === "open" || next === "private" ? next : undefined,
            });
          }}
          onPage={(next) => {
            change({ page: next + 1 });
          }}
          onMorePage={(next) => {
            change({ morePage: next + 1 });
          }}
          onDialog={changeDialog}
          onRetry={refresh}
          onJoin={(space) => {
            void handleJoin(space);
          }}
          onRestore={noop}
          onCreate={(draft) => {
            void handleCreate(draft);
          }}
        />
      )}
      <FocusedRequestClient
        variant="drawer"
        model={focusedRequest}
        navigation={navigation}
        phone={phone}
        onClose={() => {
          change({ request: undefined });
        }}
      />
    </>
  );
}
