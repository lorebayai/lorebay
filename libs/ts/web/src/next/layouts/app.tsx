import { host } from "@host";
import { notFound } from "next/navigation";
import type { ReactNode } from "react";
import { getLocale } from "next-intl/server";

import { isRouteId, matchRoute, pageRoute } from "../../routes";
import { settingsRouteScope } from "../../routes/settings";
import {
  redirectWithPageQuery,
  readPageRoutes,
} from "../../server/page-routes";
import {
  readInboxDocumentRestriction,
  requestAddress,
  webAddress,
  type InboxDocumentRestriction,
} from "../../server/address";
import { readDiscovery } from "../../server/discovery";
import { readDeletedNotice } from "../../server/deleted-notice";
import { WebApiError } from "../../server/caller";
import { readFrame } from "../../server/frame";
import {
  gate,
  getAcceptedViewer,
  isInboxScopeDenial,
  readInboxAccess,
} from "../../server/gate";
import { pageNamespace, readNamespaceResolution } from "../../server/namespace";
import {
  AccountStoreUnreachable,
  endSessionOnRefusal,
  requireViewer,
} from "../../server/session";
import { slotContext } from "../../slots";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import {
  clearDeletedNoticeAction,
  saveSingleKeyShortcutsAction,
  signOutAction,
} from "../actions/shell";
import NotFoundPage from "../not-found";
import { withAreas } from "../messages";
import FrameRoute from "./frame-route";
import { MovedAddress } from "./moved-address";

async function AppLayout({
  children,
  panel,
}: {
  children: ReactNode;
  panel?: ReactNode;
}) {
  const [address, restriction] = await Promise.all([
    requestAddress(),
    readInboxDocumentRestriction(),
  ]);
  const { pathname } = new URL(address, host.bases.web);
  const prefix = webAddress(host.bases, "/").pathname;
  const path = pathname.startsWith(prefix)
    ? `/${pathname.slice(prefix.length)}`
    : pathname;
  const match = matchRoute(path, readPageRoutes());
  const inbox = match?.id === "inbox";
  const result = await readAppFrame(
    address,
    inbox,
    restriction,
    match && !isRouteId(match.id) ? match.id : undefined,
  ).catch((error: unknown) => {
    endSessionOnRefusal(error, address);
    const outage =
      error instanceof AccountStoreUnreachable ||
      (error instanceof WebApiError &&
        (error.kind !== "problem" ||
          error.status >= 500 ||
          (inbox && error.status === 429)));
    const denied = inbox && isInboxScopeDenial(error);
    if (restriction === "denied" && (denied || outage))
      return { scopeDenied: true };
    if (denied) notFound();
    if (outage)
      return {
        detail: error instanceof WebApiError ? error.detail : undefined,
      };
    throw error;
  });
  if ("outside" in result) return children;
  if ("scopeDenied" in result) return <NotFoundPage />;
  if ("detail" in result)
    return (
      <AddressStateView
        state="error"
        outside="standalone"
        detail={result.detail}
        retryHref={
          address === "/"
            ? webAddress(host.bases, address).href
            : new URL(address, host.bases.web).href
        }
      />
    );

  const { frame, namespace, reader, moved, deleted } = result;
  const { id, slug, kind, permissions } = namespace;
  const fill = host.slots.pageBanner;
  const discovery = fill ? await readDiscovery() : undefined;
  const locale = await getLocale();
  return (
    <FrameRoute
      key={reader}
      frame={frame}
      reader={reader}
      locale={locale}
      direction={new Intl.Locale(locale).getTextInfo().direction ?? "ltr"}
      namespace={{ id, slug, kind, permissions }}
      namespaceBanner={
        fill && discovery
          ? fill(slotContext(discovery, namespace, null, locale))
          : undefined
      }
      personalBanner={
        fill && discovery
          ? fill(slotContext(discovery, null, null, locale))
          : undefined
      }
      webBase={host.bases.web}
      signOut={signOutAction}
      saveShortcuts={saveSingleKeyShortcutsAction}
      deleted={deleted}
      clearDeleted={clearDeletedNoticeAction}
      panel={panel}
    >
      {children}
      <MovedAddress moved={moved} />
    </FrameRoute>
  );
}

async function readAppFrame(
  address: string,
  inbox: boolean,
  restriction: InboxDocumentRestriction | undefined,
  hostPage?: string,
) {
  if (
    hostPage &&
    (!settingsRouteScope(pageRoute(hostPage, readPageRoutes())) ||
      !(await getAcceptedViewer()))
  ) {
    const access = await gate(hostPage);
    if (access.kind === "open" && !access.viewer) return { outside: true };
  }
  if (restriction === "unavailable") return { detail: undefined };
  if (restriction === "scope-denied") return { scopeDenied: true };
  if (!restriction && inbox) {
    const access = await readInboxAccess();
    if (access.kind === "denied") notFound();
  }
  const viewer = await requireViewer(address);
  if (restriction === "denied") {
    const selection = await readNamespaceResolution();
    if (selection.kind === "move")
      redirectWithPageQuery(host.bases.web, selection.address, address);
    if (selection.kind === "unknown") return { scopeDenied: true };
  }
  const [frame, namespace, resolution, deleted] = await Promise.all([
    readFrame(),
    pageNamespace(),
    readNamespaceResolution(),
    readDeletedNotice(viewer.userId),
  ]);
  const moved = resolution.kind === "current" && resolution.moved === true;
  return { frame, namespace, reader: viewer.userId, moved, deleted };
}

export default withAreas(["web.spaces"], AppLayout);
