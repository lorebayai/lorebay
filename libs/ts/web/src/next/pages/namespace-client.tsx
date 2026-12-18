"use client";

import type { DirectorySpace } from "@lorebay/ui/space-card";
import { SpacePageLoading } from "@lorebay/ui/space-list";
import { useRouter } from "next/navigation";
import { startTransition, useRef, useState } from "react";

import { newIdempotencyKey } from "../../shell/action-result";
import {
  basedRouteHref,
  type RouteNavigation,
} from "../../shell/route-navigation";
import type {
  CreateASpaceViewProps,
  SpaceDraft,
} from "../../views/spaces/spaces/create-a-space/create-a-space-view";
import {
  OrgSpacesView,
  type DirectoryDialogState,
} from "../../views/spaces/spaces/org-spaces/org-spaces-view";
import { createSpaceAction } from "../actions/space";
import { FocusedRequestClient } from "./focused-request-client";
import { namespaceSearch, type NamespaceQuery } from "./namespace-projection";
import { networkResult } from "./network-result";
import { words } from "./query-values";
import type { FocusedRequestModel } from "./request-projection";
import { useAddressQuery } from "./use-address-query";
import { usePhone } from "./use-phone";

const keywordLimit = 200;
const keywordCharacter = /\P{White_Space}/u;
const noop = () => {};

type CreationState = {
  pending: boolean;
  refusal?: CreateASpaceViewProps["refusal"];
};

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
}: {
  organization: string;
  namespace: string;
  navigation: RouteNavigation;
  webBase: string;
  spaces: readonly DirectorySpace[];
  query: NamespaceQuery;
  focusedRequest?: FocusedRequestModel;
}) {
  const router = useRouter();
  const phone = usePhone();
  const [dialog, setDialog] = useState<DirectoryDialogState | undefined>();
  const [creation, setCreation] = useState<CreationState>({ pending: false });
  const [unresolvedSlug, setUnresolvedSlug] = useState<string | undefined>();
  const pending = useRef(false);
  const attempt = useRef<
    { name: string; slug: string; key: string } | undefined
  >(undefined);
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
      attempt.current.slug !== draft.slug
    ) {
      attempt.current = {
        name: draft.name,
        slug: draft.slug,
        key: newIdempotencyKey(),
      };
    }
    const { key } = attempt.current;
    try {
      const result = await networkResult(
        () =>
          createSpaceAction({
            namespace,
            name: draft.name,
            slug: draft.slug,
            idempotencyKey: key,
          }),
        "Lorebay couldn’t get the result of this change. Try again.",
      );
      if (result.ok) {
        attempt.current = undefined;
        setUnresolvedSlug(undefined);
        setCreation({ pending: false });
        const href = basedRouteHref(webBase, "space", {
          namespace,
          space: result.value.slug,
        });
        startTransition(() => {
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
          message: "Lorebay couldn’t get the result of this change. Try again.",
        },
      });
      throw error;
    } finally {
      pending.current = false;
    }
  }

  return (
    <>
      <OrgSpacesView
        organization={organization}
        namespace={namespace}
        navigation={{
          ...navigation,
          onNavigate: (href) => {
            router.push(href);
          },
        }}
        webBase={webBase}
        phone={phone}
        spaces={spaces}
        query={searchDraft.value}
        filter="all"
        showVisibility={false}
        page={shown.page - 1}
        morePage={0}
        dialog={dialog}
        canJoin={false}
        canJoinAsOwner={false}
        canRestore={false}
        create={
          canCreate
            ? {
                showVisibility: false,
                pending: creation.pending,
                refusal: creation.refusal,
                addressUnavailable,
              }
            : undefined
        }
        onQuery={(value) => {
          const draft = Array.from(value.replaceAll("\0", ""))
            .slice(0, keywordLimit)
            .join("");
          setSearchDraft({ source: shown.q, value: draft });
          change({ q: words(draft) });
        }}
        onFilter={noop}
        onPage={(next) => {
          change({ page: next + 1 });
        }}
        onMorePage={noop}
        onDialog={(next) => {
          if (!pending.current) {
            setUnresolvedSlug(undefined);
            if (next?.kind === "create") {
              attempt.current = undefined;
              setCreation({ pending: false });
            }
          }
          setDialog(next);
        }}
        onRetry={() => {
          router.refresh();
        }}
        onJoin={noop}
        onRestore={noop}
        onCreate={(draft) => {
          void handleCreate(draft);
        }}
      />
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
