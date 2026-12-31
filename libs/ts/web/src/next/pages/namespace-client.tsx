"use client";

import { useTranslations } from "#translator";
import { restoredSpaceWords } from "../../views/spaces/spaces/space-archive-words";
import type { DirectorySpace } from "@lorebay/ui/space-card";
import type { WriteOutcome } from "@lorebay/ui/outcome-line";
import { SpacePageLoading } from "@lorebay/ui/space-list";
import { useRouter } from "next/navigation";
import {
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  startTransition,
  type ReactNode,
} from "react";

import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import { FrameOfflineRetry } from "../../shell/offline-retry";
import { type RouteNavigation } from "../../shell/route-navigation";
import { slugFromSpaceHref } from "../../views/spaces/space-address";
import { PersonalLandingView } from "../../views/home/personal-namespace/personal-landing-view";
import {
  OrgSpacesView,
  type DirectoryDialogState,
} from "../../views/spaces/spaces/org-spaces/org-spaces-view";
import { joinSpaceAction } from "../actions/space";
import { StartMove } from "../layouts/moved-address";
import { FocusedRequestClient } from "./focused-request-client";
import { namespaceSearch, type NamespaceQuery } from "./namespace-projection";
import { networkResult } from "./network-result";
import { words } from "./query-values";
import type { FocusedRequestModel } from "./request-projection";
import { SpaceCreateDialog, useCreateSpace } from "./space-create-dialog";
import { useAddressQuery } from "./use-address-query";
import { useRestoreSpace } from "./space-restore";
import { usePhone } from "./use-phone";
import { useAppRefresh } from "../../shell/navigation";

const keywordLimit = 200;
const keywordCharacter = /\P{White_Space}/u;

type JoinFeedback = WriteOutcome & { accepted?: string };

export function NamespaceLoading() {
  return <SpacePageLoading page="org-spaces" release={0} phone={usePhone()} />;
}

export function NamespaceClient({
  organization,
  namespace,
  namespaceId,
  viewerId,
  navigation,
  webBase,
  spaces,
  restorableIds,
  query,
  focusedRequest,
  personal,
  spacesTabEmpty,
  privateSpaceReach,
}: {
  organization: string;
  namespace: string;
  namespaceId: string;
  viewerId?: string;
  navigation: RouteNavigation;
  webBase: string;
  spaces: readonly DirectorySpace[];
  restorableIds: readonly string[];
  query: NamespaceQuery;
  focusedRequest?: FocusedRequestModel;
  personal: boolean;
  spacesTabEmpty?: ReactNode;
  privateSpaceReach?: ReactNode;
}) {
  const t = useTranslations();
  const router = useRouter();
  const startMove = useContext(StartMove);
  const refresh = useAppRefresh();
  const phone = usePhone();
  const offlineRetry = useContext(FrameOfflineRetry);
  const restore = useRestoreSpace(namespaceId);
  const restorable = useMemo(() => new Set(restorableIds), [restorableIds]);
  const [dialog, setDialog] = useState<DirectoryDialogState | undefined>();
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
      setReceipt(
        t("web.spaces.namespace.joined", {
          name: `\u2068${result.accepted}\u2069`,
        }),
      );
      if (dialog?.kind === "space" && dialog.id === id) setDialog(undefined);
    }
  }

  const rearchived = spaces.find(({ id, archived }) => {
    const attempt = restore.attempts[id];
    return archived && attempt && attempt.at !== archived.at;
  });
  if (rearchived) restore.clear(rearchived.id);
  const restored = spaces.find(
    ({ id, archived, joined }) =>
      joined &&
      !archived &&
      (restore.attempts[id]?.outcome.kind === "pending" ||
        restore.attempts[id]?.outcome.kind === "unknown"),
  );
  if (restored) {
    restore.clear(restored.id);
    if (dialog?.kind === "space" && dialog.id === restored.id)
      setDialog(undefined);
    setReceipt(restoredSpaceWords(t, restored.name));
  }

  const takenSlugs = useMemo(
    () =>
      new Set(
        spaces.flatMap((space) => {
          const slug = slugFromSpaceHref(space.href);
          return slug ? [slug] : [];
        }),
      ),
    [spaces],
  );
  const createSpace = useCreateSpace({
    namespace,
    namespaceId,
    organization,
    webBase,
    personal,
    canCreate,
    takenSlugs,
    startMove,
    onCreated: () => {
      setDialog(undefined);
    },
  });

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
        joinSpaceAction({
          namespace: namespaceId,
          space: id,
          idempotencyKey: key,
        }),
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
          message: refusalText(t, result),
        },
      }));
      if (result.code === "not_found.generic") router.refresh();
    } catch (error) {
      // A gateway error page rejects the action, and the join may have landed.
      setJoins((current) => ({
        ...current,
        [id]: {
          kind: "unknown",
          message: t("web.spaces.namespace.unavailable", { brand: t("brand") }),
        },
      }));
      throw error;
    } finally {
      joining.current.delete(id);
    }
  }

  function changeDialog(next?: DirectoryDialogState) {
    if (next?.kind === "create") createSpace.reset();
    setDialog(next);
  }

  const pushed = {
    ...navigation,
    onNavigate: (href: string) => {
      router.push(href);
    },
  };
  const directoryNavigation = {
    ...pushed,
    spaces: [
      ...(pushed.spaces ?? []),
      ...spaces
        .filter((space) => space.archived)
        .map(({ id, href }) => ({ id, href })),
    ],
  };
  const create = {
    personal,
    pending: createSpace.pending,
    refusal: createSpace.refusal,
    takenSlugs: createSpace.takenSlugs,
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
          <SpaceCreateDialog
            open={canCreate && dialog?.kind === "create"}
            phone={phone}
            navigation={pushed}
            namespace={namespace}
            webBase={webBase}
            organization={organization}
            personal={personal}
            pending={createSpace.pending}
            refusal={createSpace.refusal}
            takenSlugs={createSpace.takenSlugs}
            onClose={() => {
              changeDialog();
            }}
            onCreate={(draft) => {
              void createSpace.handleCreate(draft);
            }}
          />
        </>
      ) : (
        <OrgSpacesView
          organization={organization}
          namespace={namespace}
          viewerId={viewerId}
          navigation={directoryNavigation}
          webBase={webBase}
          phone={phone}
          spaces={spaces}
          state={offlineRetry ? "offline" : "ready"}
          query={searchDraft.value}
          filter={
            personal && shown.visibility !== "archived"
              ? "all"
              : (shown.visibility ?? "all")
          }
          showVisibility={!personal}
          page={shown.page - 1}
          morePage={shown.morePage - 1}
          joins={joins}
          receipt={receipt}
          dialog={dialog}
          canJoin
          canJoinAsOwner={false}
          privateSpaceReach={privateSpaceReach}
          restorable={restorable}
          restores={Object.fromEntries(
            spaces.flatMap(({ id, archived }) =>
              archived
                ? [[id, restore.attemptFor(id, archived.at)?.outcome]]
                : [],
            ),
          )}
          create={canCreate ? create : undefined}
          onQuery={(value) => {
            const draft = Array.from(value.replaceAll("\0", ""))
              .slice(0, keywordLimit)
              .join("");
            setSearchDraft({ source: shown.q, value: draft });
            change({ q: words(draft) });
          }}
          onFilter={(next) => {
            change({ visibility: next === "all" ? undefined : next });
          }}
          onPage={(next) => {
            change({ page: next + 1 });
          }}
          onMorePage={(next) => {
            change({ morePage: next + 1 });
          }}
          onDialog={changeDialog}
          onRetry={offlineRetry ?? refresh}
          onJoin={(space) => {
            void handleJoin(space);
          }}
          onRestore={(space) => {
            if (!space.archived || !restorable.has(space.id) || offlineRetry)
              return;
            setReceipt(undefined);
            void restore.run(space.id, space.archived.at);
          }}
          onCreate={(draft) => {
            void createSpace.handleCreate(draft);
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
