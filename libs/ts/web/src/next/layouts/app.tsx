import { host } from "@host";
import { notFound, redirect } from "next/navigation";
import type { ReactNode } from "react";

import { isRouteId, matchRoute, pageRoute } from "../../routes";
import { settingsRouteScope } from "../../routes/settings";
import { readPageRoutes } from "../../server/page-routes";
import {
  readInboxDocumentRestriction,
  requestAddress,
  webAddress,
  type InboxDocumentRestriction,
} from "../../server/address";
import { WebApiError } from "../../server/caller";
import { readFrame } from "../../server/frame";
import { gate, isInboxScopeDenial, readInboxAccess } from "../../server/gate";
import { pageNamespace, readNamespaceResolution } from "../../server/namespace";
import {
  AccountStoreUnreachable,
  endSessionOnRefusal,
  requireViewer,
  getViewer,
} from "../../server/session";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import { saveSingleKeyShortcutsAction, signOutAction } from "../actions/shell";
import NotFoundPage from "../not-found";
import FrameRoute from "./frame-route";

export default async function AppLayout({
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

  const { frame, namespace } = result;
  return (
    <FrameRoute
      frame={frame}
      namespace={namespace}
      webBase={host.bases.web}
      signOut={signOutAction}
      saveShortcuts={saveSingleKeyShortcutsAction}
      panel={panel}
    >
      {children}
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
      !(await getViewer()))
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
  await requireViewer(address);
  if (restriction === "denied") {
    const selection = await readNamespaceResolution();
    if (selection.kind === "move") redirect(selection.address);
    if (selection.kind === "unknown") return { scopeDenied: true };
  }
  const [frame, { id, slug, permissions }] = await Promise.all([
    readFrame(),
    pageNamespace(),
  ]);
  return { frame, namespace: { id, slug, permissions } };
}
