import { host } from "@host";
import { notFound } from "next/navigation";

import { getJoinPrompt, type JoinPromptAnswer } from "../../api/space-settings";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import { gate } from "../../server/gate";
import { viewStateKey } from "../../shell/route-navigation";
import { slotContext } from "../../slots";
import { DrawnNamespace } from "../layouts/current-namespace";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";
import {
  readSpacePage,
  redirectToCurrentSpace,
  SpacePageFailure,
} from "./space-page";
import { SpaceSettingsClient } from "./space-settings-client";

async function readJoinPrompt(
  namespace: string,
  space: string,
): Promise<JoinPromptAnswer> {
  try {
    return await call(getJoinPrompt, { namespace, space });
  } catch (error) {
    // getJoinPrompt without ?tool returns 422 validation.failed (InvalidTool)
    // when the lead has no live tool; fall back to `other` without saving it.
    if (
      error instanceof WebApiError &&
      error.status === 422 &&
      error.code === "validation.failed"
    ) {
      const fallback = await call(getJoinPrompt, {
        namespace,
        space,
        tool: "other",
      });
      return { ...fallback, connect_step: null };
    }
    throw error;
  }
}

export default async function SpaceSettingsPage({
  params,
}: {
  params: Promise<{ namespace: string; space: string }>;
}) {
  const { namespace: requestedNamespace, space: requestedSpace } = await params;
  const address = await requestAddress();
  const result = await guardedRead(address, async () => {
    const access = await gate("space_settings");
    if (access.kind === "notice") return { kind: "notice" as const };

    const page = await readSpacePage({
      namespace: requestedNamespace,
      space: requestedSpace,
    });
    if (page.space.role !== "owner" && page.space.role !== "admin") {
      return { kind: "denied" as const };
    }
    if (page.space.slug !== requestedSpace) {
      return { kind: "redirect" as const, slug: page.space.slug };
    }

    const [joinPrompt, discovery] = await Promise.all([
      readJoinPrompt(page.namespace.slug, page.space.slug),
      readDiscovery(),
    ]);

    return {
      kind: "ready" as const,
      ...page,
      joinPrompt,
      discovery,
    };
  });

  if (result.kind === "failed") {
    return <SpacePageFailure address={address} detail={result.detail} />;
  }
  if (result.value.kind === "notice") return <LinkNoticePage />;
  if (result.value.kind === "denied") notFound();
  if (result.value.kind === "redirect") {
    redirectToCurrentSpace(
      address,
      "space_settings",
      await params,
      result.value.slug,
    );
    return null;
  }

  const { namespace, space, navigation, joinPrompt, discovery } = result.value;
  const ctx = slotContext(discovery, namespace, {
    id: space.id,
    slug: space.slug,
  });

  return (
    <>
      <DrawnNamespace id={namespace.id} address={address} />
      <SpaceSettingsClient
        key={viewStateKey(namespace.id, space.id)}
        namespace={{
          id: namespace.id,
          slug: namespace.slug,
          name: namespace.name,
          kind: namespace.kind,
        }}
        space={{
          id: space.id,
          slug: space.slug,
          name: space.name,
          about: space.about ?? null,
          agentOk: space.agent_ok ?? false,
          agentRole: space.agent_role === "viewer" ? "viewer" : "contributor",
        }}
        joinPrompt={joinPrompt}
        navigation={navigation}
        webBase={host.bases.web}
        personal={namespace.kind === "personal"}
        spaceBanner={host.slots.spaceBanner?.(ctx)}
        spaceAdvancedSettings={host.slots.spaceAdvancedSettings?.(ctx)}
      />
    </>
  );
}
