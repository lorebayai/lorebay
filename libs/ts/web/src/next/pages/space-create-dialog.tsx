"use client";

import { useTranslations } from "#translator";
import { useRouter } from "next/navigation";
import { useMemo, useRef, useState, type TransitionStartFunction } from "react";

import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import { OverlayPresence } from "../../shell/overlay-presence";
import {
  basedRouteHref,
  type RouteNavigation,
} from "../../shell/route-navigation";
import { spaceAddressMessages } from "../../views/spaces/space-words";
import {
  CreateASpaceView,
  type CreateASpaceViewProps,
  type SpaceDraft,
} from "../../views/spaces/spaces/create-a-space/create-a-space-view";
import { createSpaceAction } from "../actions/space";
import { networkResult } from "./network-result";

type CreationState = {
  pending: boolean;
  refusal?: CreateASpaceViewProps["refusal"];
};

export function useCreateSpace({
  namespace,
  namespaceId,
  organization,
  webBase,
  personal,
  canCreate,
  takenSlugs,
  startMove,
  onNavigate,
  onCreated,
}: {
  namespace: string;
  namespaceId: string;
  organization: string;
  webBase: string;
  personal: boolean;
  canCreate: boolean;
  takenSlugs: ReadonlySet<string>;
  startMove: TransitionStartFunction;
  onNavigate?: (href: string) => void;
  onCreated: () => void;
}) {
  const t = useTranslations();
  const router = useRouter();
  const [creation, setCreation] = useState<CreationState>({ pending: false });
  const [unresolvedSlug, setUnresolvedSlug] = useState<string | undefined>();
  const pendingRef = useRef(false);
  const attemptRef = useRef<(SpaceDraft & { key: string }) | undefined>(
    undefined,
  );

  // Keep retrying an unresolved submit with its stored key even after live refresh lists the new space.
  const checkedSlugs = useMemo(() => {
    if (!unresolvedSlug || !takenSlugs.has(unresolvedSlug)) return takenSlugs;
    const next = new Set(takenSlugs);
    next.delete(unresolvedSlug);
    return next;
  }, [takenSlugs, unresolvedSlug]);

  function reset() {
    if (!pendingRef.current) setCreation({ pending: false });
  }

  async function handleCreate(draft: SpaceDraft) {
    if (!canCreate || pendingRef.current) return;
    pendingRef.current = true;
    setCreation({ pending: true });
    if (
      attemptRef.current?.name !== draft.name ||
      attemptRef.current.slug !== draft.slug ||
      attemptRef.current.visibility !== draft.visibility
    ) {
      attemptRef.current = {
        ...draft,
        key: newIdempotencyKey(),
      };
    }
    const { key } = attemptRef.current;
    try {
      const result = await networkResult(() =>
        createSpaceAction({
          namespace: namespaceId,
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
        attemptRef.current = undefined;
        setUnresolvedSlug(undefined);
        setCreation({ pending: false });
        const href = basedRouteHref(webBase, "space", {
          namespace,
          space: result.value.slug,
        });
        if (onNavigate) {
          onCreated();
          if (href) onNavigate(href);
          router.refresh();
        } else {
          startMove(() => {
            onCreated();
            if (href) router.push(href);
            router.refresh();
          });
        }
        return;
      }
      // Without an answer the space may exist, so retrying the same draft reuses its key.
      if (result.code !== "unavailable") attemptRef.current = undefined;
      setUnresolvedSlug(result.code === "unavailable" ? draft.slug : undefined);
      const suggestion = "suggestion" in result ? result.suggestion : undefined;
      const refusalMessage =
        result.code === "space.slug_taken" && suggestion !== undefined
          ? spaceAddressMessages(t, organization).taken(suggestion)
          : (refusalText(t, result) ??
            t("web.spaces.address.createFailed", { brand: t("brand") }));
      setCreation({
        pending: false,
        refusal: {
          draft,
          field: "field" in result ? result.field : undefined,
          message: refusalMessage,
          ...(suggestion !== undefined && { suggestion }),
        },
      });
    } catch (error) {
      setUnresolvedSlug(draft.slug);
      setCreation({
        pending: false,
        refusal: {
          draft,
          message: t("web.spaces.address.unavailable", { brand: t("brand") }),
        },
      });
      throw error;
    } finally {
      pendingRef.current = false;
    }
  }

  return {
    pending: creation.pending,
    refusal: creation.refusal,
    pendingRef,
    takenSlugs: checkedSlugs,
    reset,
    handleCreate,
  };
}

export function SpaceCreateDialog({
  open,
  phone,
  navigation,
  namespace,
  webBase,
  organization,
  personal,
  pending,
  refusal,
  takenSlugs,
  onClose,
  onCreate,
}: {
  open: boolean;
  phone: boolean;
  navigation: RouteNavigation;
  namespace: string;
  webBase: string;
  organization: string;
  personal: boolean;
  pending: boolean;
  refusal?: CreateASpaceViewProps["refusal"];
  takenSlugs: ReadonlySet<string>;
  onClose: () => void;
  onCreate: (draft: SpaceDraft) => void;
}) {
  return (
    <OverlayPresence
      selection={open ? "create" : undefined}
      selectionKey={open ? namespace : undefined}
    >
      {(_, lifecycle) => (
        <CreateASpaceView
          lifecycle={lifecycle}
          phone={phone}
          navigation={navigation}
          namespace={namespace}
          webBase={webBase}
          organization={organization}
          personal={personal}
          pending={pending}
          refusal={refusal}
          takenSlugs={takenSlugs}
          onClose={onClose}
          onCreate={(draft) => {
            if (lifecycle.open) onCreate(draft);
          }}
        />
      )}
    </OverlayPresence>
  );
}
