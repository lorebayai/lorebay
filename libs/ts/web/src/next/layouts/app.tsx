import { host } from "@host";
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
import { readInboxAccess } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import {
  AccountStoreUnreachable,
  endSessionOnRefusal,
  requireViewer,
} from "../../server/session";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import { saveSingleKeyShortcutsAction, signOutAction } from "../actions/shell";
import FrameRoute from "./frame-route";

export default async function AppLayout({ children }: { children: ReactNode }) {
  const [address, restriction] = await Promise.all([
    requestAddress(),
    readInboxDocumentRestriction(),
  ]);
  const result = await readAppFrame(address, restriction).catch(
    (error: unknown) => {
      endSessionOnRefusal(error, address);
      if (error instanceof AccountStoreUnreachable)
        return { detail: undefined };
      if (
        error instanceof WebApiError &&
        (error.kind !== "problem" || error.status >= 500)
      )
        return { detail: error.detail };
      throw error;
    },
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
  restriction: InboxDocumentRestriction | undefined,
) {
  if (restriction === "unavailable") return { detail: undefined };
  const { pathname } = new URL(address, host.bases.web);
  const prefix = webAddress(host.bases, "/").pathname;
  const path = pathname.startsWith(prefix)
    ? `/${pathname.slice(prefix.length)}`
    : pathname;
  if (!restriction && matchRoute(path)?.id === "inbox") {
    const access = await readInboxAccess();
    if (access.kind === "denied") return { detail: undefined };
  }
  await requireViewer(address);
  const [frame, { id, slug, permissions }] = await Promise.all([
    readFrame(),
    pageNamespace(),
  ]);
  return { frame, namespace: { id, slug, permissions } };
}
