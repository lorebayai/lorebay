import { host } from "@host";
import { pageTitleMetadata } from "../page-metadata";

import { getAppearance } from "../../api/accounts";
import { routePath } from "../../routes";
import { requestAddress } from "../../server/address";
import { call } from "../../server/caller";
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
import type { EmailChange } from "../../views/account/accounts/profile/model";
import { SettingsProfileClient } from "./settings-profile-client";

export const generateMetadata = pageTitleMetadata("settings_profile");

export async function renderProfileSettingsPage(
  route: "settings" | "settings_profile",
) {
  const address = await requestAddress();
  const returnPath = routePath(route);
  const result = await guardedRead(address, async () => {
    const access = await gate(route);
    if (access.kind === "notice") return { kind: "notice" as const };
    const viewer = await requireViewer(address);
    const [profile, discovery, namespace, appearance] = await Promise.all([
      readProfile(),
      readDiscovery(),
      pageNamespace(),
      call(getAppearance, {}).catch(() => null),
    ]);
    return {
      kind: "open" as const,
      viewerId: viewer.userId,
      namespaceId: namespace.id,
      profile,
      discovery,
      offeredZone: appearance?.time_zone_offered ?? null,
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

  const { viewerId, namespaceId, profile, discovery, offeredZone } =
    result.value;
  const usernameChange =
    discovery.capabilities.account.includes("username_change");
  const emailChangeEnabled =
    discovery.capabilities.account.includes("email_change");
  const confirmBoth =
    discovery.capabilities.flow_modes.email_change === "hosted";
  const initialEmailChange: EmailChange | undefined = profile.email_change
    ? {
        address: profile.email_change.new_address,
        state: "pending",
        currentConfirmed: profile.email
          ? profile.email_change.confirmed.some(
              (address) =>
                address.toLowerCase() === profile.email?.toLowerCase(),
            )
          : undefined,
        newConfirmed: profile.email_change.confirmed.some(
          (address) =>
            address.toLowerCase() ===
            profile.email_change?.new_address.toLowerCase(),
        ),
        ...(profile.email_change.links_sent?.length
          ? { linksSent: profile.email_change.links_sent }
          : {}),
      }
    : undefined;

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
        initialEmailChange={initialEmailChange}
        usernameChange={usernameChange}
        emailChangeEnabled={emailChangeEnabled}
        confirmBoth={confirmBoth}
        initialOfferedZone={offeredZone}
        exportHref={routePath("settings_export")}
      />
    </>
  );
}

function SettingsProfilePage() {
  return renderProfileSettingsPage("settings_profile");
}

export default withAreas(["account", "agents"], SettingsProfilePage);
