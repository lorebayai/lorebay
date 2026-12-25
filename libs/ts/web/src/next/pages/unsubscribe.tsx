import { host } from "@host";
import { getLocale } from "next-intl/server";

import { isReleased } from "../../capabilities";
import { routePath } from "../../routes";
import { requestAddress } from "../../server/address";
import { WebApiError } from "../../server/caller";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import { visibleModeEntries } from "../../server/frame-counts";
import { readNamespaceResolution } from "../../server/namespace";
import {
  AccountStoreUnreachable,
  getViewer,
  requireViewer,
} from "../../server/session";
import { unsubscribeToken } from "../../server/unsubscribe";
import { LinkNoticeView } from "../../shell/link-notice/link-notice-view";
import {
  UnsubscribeView,
  type UnsubscribeCategory,
} from "../../views/catch-up/notifications/unsubscribe/unsubscribe-view";
import { keepEmailSettings, unsubscribeAction } from "../actions/unsubscribe";
import { withAuthPageRetry } from "../auth/auth-page";
import { withAreas } from "../messages";
import { noticeWayBack } from "./notice-namespace";
import { UnsubscribeClient } from "./unsubscribe-client";

import { authPageMetadata } from "../auth/auth-page";

export const generateMetadata = authPageMetadata(
  "web.shell.pageNames.unsubscribe",
);

async function settingsContext() {
  try {
    if (!(await getViewer())) return { namespace: null };
    const selection = await readNamespaceResolution();
    if (selection.kind === "current") return { namespace: selection.namespace };
  } catch (error) {
    if (
      !(error instanceof AccountStoreUnreachable) &&
      !(error instanceof WebApiError)
    )
      throw error;
  }
}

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

const Page = withAuthPageRetry(async function UnsubscribePage({
  searchParams,
}: {
  searchParams: Promise<{ token?: string | string[] }>;
}) {
  const released = await readReleasedSurfaces();
  if (!isReleased("unsubscribe", released)) {
    const requested = await requestAddress();
    // A released link works signed out; an unreleased one is an ordinary address.
    await requireViewer(requested);
    const address = new URL(requested, host.bases.web);
    address.searchParams.delete("token");
    return (
      <LinkNoticeView
        address={address.href}
        frame="standalone"
        back={noticeWayBack()}
      />
    );
  }

  const context =
    host.restrictedTo && isReleased("notifications", released)
      ? await settingsContext()
      : undefined;
  const mode = context
    ? host.restrictedTo?.({
        surfaces: released,
        capabilities: (await readDiscovery()).capabilities,
        namespace: context.namespace,
        space: null,
        locale: await getLocale(),
      })
    : null;
  const navigation = {
    released,
    restrictedTo: host.restrictedTo && !context ? [] : visibleModeEntries(mode),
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

export default withAreas(["account", "catchUp"], Page);
