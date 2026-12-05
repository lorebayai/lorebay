import { host } from "@host";

import { isReleased } from "../../release";
import { routePath } from "../../routes";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import { visibleModeEntries } from "../../server/frame-counts";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { unsubscribeToken } from "../../server/unsubscribe";
import { LinkNoticeView } from "../../shell/link-notice/link-notice-view";
import {
  UnsubscribeView,
  type UnsubscribeCategory,
} from "../../views/catch-up/notifications/unsubscribe/unsubscribe-view";
import { keepEmailSettings, unsubscribeAction } from "../actions/unsubscribe";
import { withAuthPageRetry } from "../auth/auth-page";
import { UnsubscribeClient } from "./unsubscribe-client";

export { generateMetadata } from "../auth/auth-page";

function displayCategory(token: string): UnsubscribeCategory | undefined {
  const bytes = Buffer.from(token, "base64url");
  if (
    bytes[0] !== 1 ||
    bytes.toString("base64url") !== token ||
    bytes.length <= 50
  )
    return;
  const category = bytes.subarray(18, -32).toString("utf8");
  if (category === "waiting_on_you") return "waiting-on-you";
  if (category === "digest") return "digest";
}

export default withAuthPageRetry(async function UnsubscribePage({
  searchParams,
}: {
  searchParams: Promise<{ token?: string | string[] }>;
}) {
  const access = await gate("unsubscribe");
  if (access.kind === "notice") {
    const address = new URL(access.address, host.bases.web);
    address.searchParams.delete("token");
    return <LinkNoticeView address={address.href} frame="standalone" />;
  }

  const released = await readReleasedSurfaces();
  const mode = isReleased("notifications", released)
    ? host.restrictedTo?.({
        surfaces: released,
        capabilities: (await readDiscovery()).capabilities,
        namespace: access.viewer ? await pageNamespace() : null,
        space: null,
      })
    : null;
  const navigation = {
    released,
    restrictedTo: visibleModeEntries(mode),
  };
  const settingsHref = routePath("settings_notifications");
  const token = unsubscribeToken.safeParse((await searchParams).token);
  const category = token.success ? displayCategory(token.data) : undefined;

  if (!token.success || !category)
    return (
      <UnsubscribeView
        state="invalid"
        settingsHref={settingsHref}
        navigation={navigation}
        webBase={host.bases.web}
      />
    );

  return (
    <UnsubscribeClient
      category={category}
      settingsHref={settingsHref}
      navigation={navigation}
      webBase={host.bases.web}
      confirmOff={unsubscribeAction.bind(null, token.data, "confirm")}
      keep={keepEmailSettings}
      keptOff={unsubscribeAction.bind(null, token.data, "kept")}
    />
  );
});
