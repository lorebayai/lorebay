import { host } from "@host";
import type { ReactNode } from "react";

import { matchRoute, relativeWebPath } from "../../routes";
import { requestAddress } from "../../server/address";
import { gate } from "../../server/gate";
import { readPageRoutes } from "../../server/page-routes";
import { isBareSpaceRoute, readSpaceAddress } from "../../server/space";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import { guardedRead } from "../pages/read-guard";
import LinkNoticePage from "../pages/link-notice";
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
  const base = new URL(host.bases.web);
  const parsed = new URL(address, base);
  const result = await guardedRead(address, async () => {
    const access = await gate("space");
    if (access.kind === "open") {
      const { namespace, space } = await params;
      const match = matchRoute(
        relativeWebPath(host.bases.web, parsed.pathname),
        readPageRoutes(),
      );
      const record = await readSpaceAddress(
        namespace,
        space,
        isBareSpaceRoute(match?.id, parsed.searchParams),
      );
      return "joinable" in record;
    }
    return false;
  });
  if (result.kind === "failed") {
    return (
      <AddressStateView
        state="error"
        detail={result.detail}
        retryHref={new URL(parsed.pathname + parsed.search, base.origin).href}
      />
    );
  }
  if (result.value) return <LinkNoticePage />;
  return <SpacePanel panel={panel}>{children}</SpacePanel>;
}
