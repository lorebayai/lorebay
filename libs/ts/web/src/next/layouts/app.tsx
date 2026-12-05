import { host } from "@host";
import { notFound, redirect } from "next/navigation";
import type { ReactNode } from "react";

import { matchRoute } from "../../routes";
import {
  readInboxDocumentRestriction,
  requestAddress,
  webAddress,
  type InboxDocumentRestriction,
} from "../../server/address";
import { WebApiError } from "../../server/caller";
import { readFrame } from "../../server/frame";
import { isInboxScopeDenial, readInboxAccess } from "../../server/gate";
import { pageNamespace, readNamespaceResolution } from "../../server/namespace";
import {
  AccountStoreUnreachable,
  endSessionOnRefusal,
  requireViewer,
} from "../../server/session";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import { saveSingleKeyShortcutsAction, signOutAction } from "../actions/shell";
import FrameRoute, { UnavailableInboxFrame } from "./frame-route";

export default async function AppLayout({ children }: { children: ReactNode }) {
  const [address, restriction] = await Promise.all([
    requestAddress(),
    readInboxDocumentRestriction(),
  ]);
  const { pathname } = new URL(address, host.bases.web);
  const prefix = webAddress(host.bases, "/").pathname;
  const path = pathname.startsWith(prefix)
    ? `/${pathname.slice(prefix.length)}`
    : pathname;
  const inbox = matchRoute(path)?.id === "inbox";
  const result = await readAppFrame(address, inbox, restriction).catch(
    (error: unknown) => {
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
    },
  );
  if ("scopeDenied" in result)
    return (
      <UnavailableInboxFrame brand={host.brand.name}>
        {children}
      </UnavailableInboxFrame>
    );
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
    >
      {children}
    </FrameRoute>
  );
}

async function readAppFrame(
  address: string,
  inbox: boolean,
  restriction: InboxDocumentRestriction | undefined,
) {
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
