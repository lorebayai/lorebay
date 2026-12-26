import { host } from "@host";
import { notFound } from "next/navigation";
import { getLocale } from "next-intl/server";
import { pageTitleMetadata } from "../page-metadata";

import { getExportByScope, type ExportRecord } from "../../api/exports";
import { getJoinPrompt } from "../../api/space-settings";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { getConfig } from "../../server/config";
import { readDiscovery } from "../../server/discovery";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { endSessionOnRefusal } from "../../server/session";
import { viewStateKey } from "../../shell/route-navigation";
import { slotContext } from "../../slots";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";
import {
  readSpacePage,
  redirectToCurrentSpace,
  SpacePageFailure,
} from "./space-page";
import { SpaceSettingsClient } from "./space-settings-client";

export const generateMetadata = pageTitleMetadata("space_settings");

async function readInitialSpaceExport(
  address: string,
  namespace: string,
  spaceId: string,
): Promise<ExportRecord | null> {
  try {
    return await call(getExportByScope, { namespace, space: spaceId });
  } catch (error) {
    if (
      error instanceof WebApiError &&
      error.kind === "problem" &&
      (error.status === 404 || error.code === "export.not_starter")
    ) {
      return null;
    }
    endSessionOnRefusal(error, address);
    console.error(error);
    return null;
  }
}

async function readSettings(
  address: string,
  page: Awaited<ReturnType<typeof readSpacePage>>,
) {
  const [joinPrompt, discovery, timeZone, initialExport] = await Promise.all([
    page.space.state === "archived"
      ? null
      : call(getJoinPrompt, {
          namespace: page.namespace.slug,
          space: page.space.id,
        }),
    readDiscovery(),
    readFrameTimeZone(),
    page.space.role === "owner"
      ? readInitialSpaceExport(address, page.namespace.id, page.space.id)
      : null,
  ]);
  return {
    kind: "ready" as const,
    ...page,
    joinPrompt,
    discovery,
    timeZone,
    initialExport,
    readAt: Date.now(),
  };
}

async function SpaceSettingsPage({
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
      return { kind: "redirect" as const, space: page.space };
    }

    return readSettings(address, page);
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
      result.value.space,
    );
    return null;
  }

  const {
    namespace,
    space,
    navigation,
    joinPrompt,
    discovery,
    timeZone,
    initialExport,
    readAt,
  } = result.value;
  const ctx = slotContext(
    discovery,
    namespace,
    { id: space.id, slug: space.slug },
    await getLocale(),
  );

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
          role: space.role,
          about: space.about ?? null,
          visibility: space.visibility,
          joiningRole: space.settings?.joining_role ?? "contributor",
          adders: space.settings?.adders ?? "leads",
          state: space.state,
          held: space.held ?? false,
          hold: space.hold ?? null,
          archivedBy: space.archived_by ?? null,
          archivedAt: space.archived_at ?? null,
          agentOk: space.agent_ok ?? false,
          agentRole: space.agent_role === "viewer" ? "viewer" : "contributor",
        }}
        joinPrompt={joinPrompt}
        initialExport={initialExport}
        navigation={navigation}
        webBase={host.bases.web}
        timeZone={timeZone}
        readAt={readAt}
        connectCheck={getConfig().connect}
        personal={namespace.kind === "personal"}
        spaceBanner={host.slots.spaceBanner?.(ctx)}
        visibilityConfirmNotice={host.slots.visibilityConfirmNotice?.(ctx)}
        spaceAdvancedSettings={host.slots.spaceAdvancedSettings?.(ctx)}
      />
    </>
  );
}

export default withAreas(
  ["agents", "web.connectAi", "spaceManage", "spaces"],
  SpaceSettingsPage,
);
