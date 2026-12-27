import { host } from "@host";
import { getLocale } from "next-intl/server";
import { webMessages } from "../../../messages";
import { pageTitleMetadata } from "../page-metadata";

import { getNotificationSettings } from "../../api/notifications";
import { emailOffered } from "../../capabilities";
import { requestAddress } from "../../server/address";
import { call } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { requireViewer } from "../../server/session";
import { SettingsReadFailure } from "../../shell/settings-section";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";
import { SettingsNotificationsClient } from "./settings-notifications-client";

export const generateMetadata = pageTitleMetadata("settings_notifications");

async function SettingsNotificationsPage() {
  const address = await requestAddress();
  const result = await guardedRead(address, async () => {
    const access = await gate("settings_notifications");
    if (access.kind === "notice") return { kind: "notice" as const };
    const viewer = await requireViewer(address);
    const [discovery, namespace] = await Promise.all([
      readDiscovery(),
      pageNamespace(),
    ]);
    const hasEmail = emailOffered(discovery.capabilities);
    const initialSettings = hasEmail
      ? await call(getNotificationSettings, {})
      : undefined;
    return {
      kind: "open" as const,
      viewerId: viewer.userId,
      namespaceId: namespace.id,
      notifierChannels: discovery.capabilities.notifier_channels,
      initialSettings,
    };
  });

  const title = webMessages(await getLocale()).shell.pageNames
    .settings_notifications;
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

  const { viewerId, namespaceId, notifierChannels, initialSettings } =
    result.value;

  return (
    <>
      <DrawnNamespace id={namespaceId} address={address} />
      <SettingsNotificationsClient
        viewerId={viewerId}
        title={title}
        capabilities={{ notifier_channels: notifierChannels }}
        initialSettings={initialSettings}
      />
    </>
  );
}

export default withAreas(
  ["web.account", "web.catchUp"],
  SettingsNotificationsPage,
);
