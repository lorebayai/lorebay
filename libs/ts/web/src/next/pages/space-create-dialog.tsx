"use client";

import { useTranslations } from "#translator";
import { useRouter } from "next/navigation";
import { useContext, useRef, useState } from "react";

import { newIdempotencyKey } from "../../shell/action-result";
import { OverlayPresence } from "../../shell/overlay-presence";
import {
  basedRouteHref,
  type RouteNavigation,
} from "../../shell/route-navigation";
import {
  CreateASpaceView,
  type CreateASpaceViewProps,
  type SpaceDraft,
} from "../../views/spaces/spaces/create-a-space/create-a-space-view";
import { createSpaceAction } from "../actions/space";
import { StartMove } from "../layouts/moved-address";
import { networkResult } from "./network-result";

type CreationState = {
  pending: boolean;
  refusal?: CreateASpaceViewProps["refusal"];
};

export function useCreateSpace({
  namespace,
  organization,
  webBase,
  personal,
  canCreate,
  takenSlugs,
  onCreated,
}: {
  namespace: string;
  organization: string;
  webBase: string;
  personal: boolean;
  canCreate: boolean;
  takenSlugs: ReadonlySet<string>;
  onCreated: () => void;
}) {
  const t = useTranslations();
  const router = useRouter();
  const startMove = useContext(StartMove);
  const [creation, setCreation] = useState<CreationState>({ pending: false });
  const [unresolvedSlug, setUnresolvedSlug] = useState<string | undefined>();
  const pendingRef = useRef(false);
  const attemptRef = useRef<(SpaceDraft & { key: string }) | undefined>(
    undefined,
  );

  function addressUnavailable(slug: string) {
    if (slug === "settings") return "reserved" as const;
    // Keep retrying an unresolved submit with its stored key even after live refresh lists the new space.
    if (slug === unresolvedSlug) return undefined;
    if (takenSlugs.has(slug)) return "taken" as const;
    return undefined;
  }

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
        attemptRef.current = undefined;
        setUnresolvedSlug(undefined);
        setCreation({ pending: false });
        const href = basedRouteHref(webBase, "space", {
          namespace,
          space: result.value.slug,
        });
        startMove(() => {
          onCreated();
          if (href) router.push(href);
          router.refresh();
        });
        return;
      }
      // Without an answer the space may exist, so retrying the same draft reuses its key.
      if (result.code !== "unavailable") attemptRef.current = undefined;
      setUnresolvedSlug(result.code === "unavailable" ? draft.slug : undefined);
      const takenSuggestion =
        result.code === "space.slug_taken" && "suggestion" in result
          ? result.suggestion
          : undefined;
      const refusalMessage =
        takenSuggestion !== undefined
          ? t("web.spaces.address.taken", {
              slug: draft.slug,
              organization,
              suggestion: takenSuggestion,
            })
          : (result.detail ?? t("web.spaces.address.createFailed"));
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
          message: t("web.spaces.address.unavailable"),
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
    addressUnavailable,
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
  addressUnavailable,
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
  addressUnavailable: CreateASpaceViewProps["addressUnavailable"];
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
          addressUnavailable={addressUnavailable}
          onClose={onClose}
          onCreate={(draft) => {
            if (lifecycle.open) onCreate(draft);
          }}
        />
      )}
    </OverlayPresence>
  );
}
