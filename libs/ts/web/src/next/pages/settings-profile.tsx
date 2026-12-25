import { host } from "@host";
import type { Metadata } from "next";
import { getTranslations } from "next-intl/server";

export async function generateMetadata(): Promise<Metadata> {
  const t = await getTranslations();
  return { title: t("web.shell.pageNames.settings_profile") };
}

import { routePath } from "../../routes";
import { requestAddress } from "../../server/address";
import { readDiscovery } from "../../server/discovery";
import { readProfile } from "../../server/frame";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { requireViewer } from "../../server/session";
import { SettingsReadFailure } from "../../shell/settings-section";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";
import { SettingsProfileClient } from "./settings-profile-client";

export async function renderProfileSettingsPage(
  route: "settings" | "settings_profile",
) {
  const address = await requestAddress();
  const returnPath = routePath(route);
  const result = await guardedRead(address, async () => {
    const access = await gate(route);
    if (access.kind === "notice") return { kind: "notice" as const };
    const viewer = await requireViewer(address);
    const [profile, discovery, namespace] = await Promise.all([
      readProfile(),
      readDiscovery(),
      pageNamespace(),
    ]);
    return {
      kind: "open" as const,
      viewerId: viewer.userId,
      namespaceId: namespace.id,
      profile,
      discovery,
    };
  });

  if (result.kind === "failed") {
    return (
      <SettingsReadFailure
        detail={result.detail}
        retryHref={new URL(address, host.bases.web).href}
        sectionTitle="Profile"
      />
    );
  }
  if (result.value.kind === "notice") {
    return <LinkNoticePage />;
  }

  const { viewerId, namespaceId, profile, discovery } = result.value;
  const usernameChange =
    discovery.capabilities.account.includes("username_change");

  return (
    <>
      <DrawnNamespace id={namespaceId} address={address} />
      <SettingsProfileClient
        viewerId={viewerId}
        returnPath={returnPath as "/settings" | "/settings/profile"}
        initialAccount={{
          id: profile.id,
          name: profile.name,
          username: profile.username,
          email: profile.email ?? "",
          zone: profile.time_zone,
          photo: undefined,
        }}
        usernameChange={usernameChange}
        exportHref={routePath("settings_export")}
      />
    </>
  );
}

function SettingsProfilePage() {
  return renderProfileSettingsPage("settings_profile");
}

export default withAreas(["account", "agents"], SettingsProfilePage);
