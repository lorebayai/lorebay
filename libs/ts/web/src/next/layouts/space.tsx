import { formats } from "@lorebay/ui/format";
import { host } from "@host";
import { getLocale } from "next-intl/server";
import type { ReactNode } from "react";

import { writesClosed } from "../../api/space-settings";
import { isReleased } from "../../capabilities";
import { readReleasedSurfaces } from "../../server/discovery";
import { readFrameTimeZone } from "../../server/frame";
import { matchRoute, relativeWebPath } from "../../routes";
import { requestAddress } from "../../server/address";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { readPageRoutes } from "../../server/page-routes";
import {
  isBareSpaceRoute,
  type readSpace,
  readSpaceAddress,
} from "../../server/space";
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
import { SpaceArchiveBannerClient } from "./space-archive-banner-client";
import css from "./space.module.css";

async function archiveCredit(record: Awaited<ReturnType<typeof readSpace>>) {
  const readAt = new Date();
  const [namespace, locale, timeZone, released] = await Promise.all([
    pageNamespace(),
    getLocale(),
    readFrameTimeZone(),
    readReleasedSurfaces(),
  ]);
  return {
    namespace: namespace.id,
    space: record.id,
    by: record.archived_by ?? undefined,
    date: record.archived_at
      ? formats(locale, timeZone).date(record.archived_at, readAt)
      : undefined,
    dateTime: record.archived_at ?? undefined,
    canRestore:
      record.role === "owner" &&
      !record.held &&
      isReleased("space_settings", released),
  };
}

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
      const archive =
        "caller_person" in record && writesClosed(record) === "archived"
          ? await archiveCredit(record)
          : undefined;
      return { record, match, tenant, space, linked, archive };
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
            namespace={read.tenant.id}
            space={directorySpace(read.record, 0, "")}
            linked={read.linked}
          />
        </>
      ) : (
        <div className={css.workspace}>
          <div className={css.banner}>
            {read?.archive && (
              <SpaceArchiveBannerClient
                key={read.archive.space}
                {...read.archive}
              />
            )}
          </div>
          <SpacePanel panel={panel}>{children}</SpacePanel>
        </div>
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

export default withAreas(["ui.files", "web.spaces"], SpaceLayout);
