import { host } from "@host";
import { pageTitleMetadata } from "../page-metadata";
import { webMessages } from "../../../messages";

import { getLocale } from "next-intl/server";
import { isReleased } from "../../capabilities";
import { readAppearance } from "../../server/appearance";
import { routePath } from "../../routes";
import { requestAddress } from "../../server/address";
import {
  readDeletionPreview,
  type DeletionPreviewRead,
} from "../../server/account-deletion";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import { readProfile } from "../../server/frame";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { requireViewer } from "../../server/session";
import { SettingsReadFailure } from "../../shell/settings-section";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";
import { toEmailChange } from "../../views/account/accounts/profile/model";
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
    const [profile, discovery, namespace, appearance, released] =
      await Promise.all([
        readProfile(),
        readDiscovery(),
        pageNamespace(),
        readAppearance().catch(() => null),
        readReleasedSurfaces(),
      ]);
    const deletionRead = isReleased("account_deletion", released)
      ? await readDeletionPreview(profile).catch((): DeletionPreviewRead => ({
          deletionReadFailed: true,
        }))
      : {};
    return {
      kind: "open" as const,
      viewerId: viewer.userId,
      namespaceId: namespace.id,
      profile,
      discovery,
      offeredZone: appearance?.time_zone_offered ?? null,
      deletion: deletionRead.deletion,
      deletionRefusal: deletionRead.deletionRefusal,
      deletionRefusalOrgs: deletionRead.deletionRefusalOrgs,
      deletionReadFailed: deletionRead.deletionReadFailed,
    };
  });

  const title = webMessages(await getLocale()).shell.pageNames.settings_profile;
  if (result.kind === "failed") {
    return (
      <SettingsReadFailure
        detail={result.detail}
        retryHref={new URL(address, host.bases.web).href}
        sectionTitle={title}
      />
    );
  }
  if (result.value.kind === "notice") {
    return <LinkNoticePage />;
  }

  const {
    viewerId,
    namespaceId,
    profile,
    discovery,
    offeredZone,
    deletion,
    deletionRefusal,
    deletionRefusalOrgs,
    deletionReadFailed,
  } = result.value;
  const usernameChange =
    discovery.capabilities.account.includes("username_change");
  const emailChangeEnabled =
    discovery.capabilities.account.includes("email_change");
  const confirmBoth =
    discovery.capabilities.flow_modes.email_change === "run"
      ? false
      : host.emailChangeConfirmBoth;
  const initialEmailChange = toEmailChange(profile.email_change, profile.email);

  return (
    <>
      <DrawnNamespace id={namespaceId} address={address} />
      <SettingsProfileClient
        webBase={host.bases.web}
        viewerId={viewerId}
        title={title}
        returnPath={returnPath as "/settings" | "/settings/profile"}
        initialAccount={{
          id: profile.id,
          name: profile.name,
          username: profile.username,
          email: profile.email ?? "",
          zone: profile.time_zone,
          photo: profile.photo ?? undefined,
        }}
        initialEmailChange={initialEmailChange}
        usernameChange={usernameChange}
        emailChangeEnabled={emailChangeEnabled}
        confirmBoth={confirmBoth}
        initialOfferedZone={offeredZone}
        exportHref={routePath("settings_export")}
        initialDeletion={deletion}
        initialDeletionRefusal={deletionRefusal}
        initialDeletionRefusalOrgs={deletionRefusalOrgs}
        deletionReadFailed={deletionReadFailed}
      />
    </>
  );
}

function SettingsProfilePage() {
  return renderProfileSettingsPage("settings_profile");
}

export default withAreas(["account", "web.changeSummary"], SettingsProfilePage);
