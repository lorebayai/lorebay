import { host } from "@host";
import type { ReactNode } from "react";

import { matchRoute, relativeWebPath } from "../../routes";
import { requestAddress } from "../../server/address";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { readPageRoutes } from "../../server/page-routes";
import { isBareSpaceRoute, readSpaceAddress } from "../../server/space";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import { guardedRead } from "../pages/read-guard";
import { JoinSpaceClient } from "../pages/join-space-client";
import { directorySpace } from "../pages/namespace-projection";
import { redirectToCurrentSpace } from "../pages/space-page";
import { withAreas } from "../messages";
import { DrawnNamespace } from "./current-namespace";
import { MovedAddress } from "./moved-address";
import { SpaceMoved } from "./space-moved";
import { SpacePanel } from "./space-panel";

async function SpaceLayout({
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
      const record = await readSpaceAddress(namespace, space, true);
      const tenant = "joinable" in record ? await pageNamespace() : undefined;
      const linked = !isBareSpaceRoute(match?.id, parsed.searchParams);
      return { record, match, tenant, space, linked };
    }
    return undefined;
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
  const read = result.value;
  // Outside every loading boundary, so Next answers an HTTP redirect and the document loads once.
  if (read?.match && read.match.params.space === read.space)
    redirectToCurrentSpace(
      address,
      read.match.id,
      { ...read.match.params, space: read.space },
      read.record,
    );
  return (
    <>
      <SpaceMoved />
      {read?.tenant && "joinable" in read.record ? (
        <>
          <DrawnNamespace id={read.tenant.id} address={address} />
          <JoinSpaceClient
            namespace={read.tenant.slug}
            space={directorySpace(read.record, 0, "")}
            linked={read.linked}
          />
        </>
      ) : (
        <SpacePanel panel={panel}>{children}</SpacePanel>
      )}
      <MovedAddress
        moved={Boolean(
          read?.match &&
          read.match.params.space === read.space &&
          "moved" in read.record,
        )}
      />
    </>
  );
}

export default withAreas(["ui.files", "spaces", "tasks"], SpaceLayout);
