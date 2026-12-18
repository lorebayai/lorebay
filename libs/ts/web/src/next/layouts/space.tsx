import { host } from "@host";
import type { ReactNode } from "react";

import { requestAddress } from "../../server/address";
import { gate } from "../../server/gate";
import { readSpace } from "../../server/space";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import { guardedRead } from "../pages/read-guard";
import { SpacePanel } from "./space-panel";

export default async function SpaceLayout({
  children,
  panel,
  params,
}: {
  children: ReactNode;
  panel: ReactNode;
  params: Promise<{ namespace: string; space: string }>;
}) {
  const address = await requestAddress();
  const result = await guardedRead(address, async () => {
    const access = await gate("space");
    if (access.kind === "open") {
      const { namespace, space } = await params;
      await readSpace(namespace, space);
    }
  });
  if (result.kind === "failed") {
    const base = new URL(host.bases.web);
    const { pathname, search } = new URL(address, base);
    return (
      <AddressStateView
        state="error"
        detail={result.detail}
        retryHref={new URL(pathname + search, base.origin).href}
      />
    );
  }
  return <SpacePanel panel={panel}>{children}</SpacePanel>;
}
