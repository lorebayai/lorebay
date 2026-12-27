import { formats } from "@lorebay/ui/format";
import { host } from "@host";
import { getLocale } from "next-intl/server";
import type { ReactNode } from "react";

import { writesClosed } from "../../api/space-settings";
import { isReleased } from "../../capabilities";
import { readReleasedSurfaces } from "../../server/discovery";
import { readFrameTimeZone } from "../../server/frame";
import {
  matchRoute,
  pageRoute,
  relativeWebPath,
  routePath,
} from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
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
import { DrawnNamespace, DrawnSpace } from "./current-namespace";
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
  const pages = readPageRoutes();
  const match = matchRoute(
    relativeWebPath(host.bases.web, parsed.pathname),
    pages,
  );
  const result = await guardedRead(address, async () => {
    const { namespace, space } = await params;
    const route =
      match?.params.space === space && pageRoute(match.id, pages)?.built
        ? match.id
        : "space";
    const settings = route === "space_settings";
    const access = await gate(route);
    if (access.kind === "open") {
      const released = await readReleasedSurfaces();
      const canJoin =
        !settings &&
        (isReleased("namespace_page", released) ||
          isReleased("space_pages", released));
      const record = await readSpaceAddress(namespace, space, canJoin);
      const member = "caller_person" in record;
      const lead =
        member && (record.role === "owner" || record.role === "admin");
      if (settings && !lead) return undefined;
      const tenant = await pageNamespace();
      const linked = !isBareSpaceRoute(match?.id, parsed.searchParams);
      const archive =
        member && writesClosed(record) === "archived"
          ? await archiveCredit(record)
          : undefined;
      const frameSpace = member
        ? {
            id: record.id,
            name: record.name,
            icon: "layers",
            tint: 1 as const,
            href: webAddress(
              host.bases,
              routePath("space", { namespace: tenant.slug, space }),
            ).href,
            waiting: 0,
            changed: false,
            lead,
          }
        : undefined;
      return { record, tenant, space, linked, archive, frameSpace };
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
  if (match && read && match.params.space === read.space)
    redirectToCurrentSpace(
      address,
      match.id,
      { ...match.params, space: read.space },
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
        <>
          {read?.frameSpace && (
            <DrawnSpace namespace={read.tenant.id} space={read.frameSpace} />
          )}
          {read?.archive && (
            <div className={css.banner}>
              <SpaceArchiveBannerClient
                key={`${read.archive.space}/${read.archive.dateTime ?? ""}`}
                {...read.archive}
              />
            </div>
          )}
          <SpacePanel panel={panel}>{children}</SpacePanel>
        </>
      )}
      <MovedAddress
        moved={Boolean(
          match &&
          read &&
          match.params.space === read.space &&
          "moved" in read.record,
        )}
      />
    </>
  );
}

export default withAreas(["ui.files", "spaces"], SpaceLayout);
