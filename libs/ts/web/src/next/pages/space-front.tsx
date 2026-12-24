import { host } from "@host";

import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { gate } from "../../server/gate";
import { redirectWithPageQuery } from "../../server/page-routes";
import { readSpaceAddress } from "../../server/space";
import {
  firstSpaceSection,
  routeIsVisible,
} from "../../shell/route-navigation";
import { withAreas } from "../messages";
import { DrawnNamespace } from "../layouts/current-namespace";
import LinkNoticePage from "./link-notice";
import { readOverview } from "./overview";
import { OverviewClient } from "./overview-client";
import { type Search, words } from "./query-values";
import { guardedRead } from "./read-guard";
import {
  noteMovedSpace,
  readSpacePage,
  redirectToCurrentSpace,
  SpacePageFailure,
} from "./space-page";

type Params = { namespace: string; space: string };

/** A space's bare address: its Overview where released, else a member's first section; others get the link notice. */
async function SpaceFrontPage({
  params,
  searchParams,
}: {
  params: Promise<Params>;
  searchParams: Promise<Search>;
}) {
  const address = await requestAddress();
  const [{ namespace, space }, search] = await Promise.all([
    params,
    searchParams,
  ]);
  const request = words(search.request);
  const result = await guardedRead(address, async () => {
    const access = await gate("space");
    if (access.kind === "notice") return { kind: "notice" } as const;
    const record = await readSpaceAddress(namespace, space, true);
    if (!("caller_person" in record)) return { kind: "join" } as const;
    const page = await readSpacePage({ namespace, space: record.slug });
    const overview =
      !request &&
      page.navigation.released.has("overview") &&
      routeIsVisible(page.navigation, "space")
        ? await readOverview(page, access.viewer?.userId ?? "")
        : undefined;
    return {
      kind: "open",
      record,
      namespaceId: page.namespace.id,
      navigation: page.navigation,
      overview,
    } as const;
  });
  if (result.kind === "failed")
    return <SpacePageFailure address={address} detail={result.detail} />;
  if (result.value.kind === "notice") return <LinkNoticePage />;
  // The space layout draws the join offer here, and a redirect would skip it.
  if (result.value.kind === "join") return null;
  const { record, namespaceId, navigation, overview } = result.value;
  if (overview) {
    redirectToCurrentSpace(address, "space", { namespace, space }, record);
    return (
      <>
        <DrawnNamespace id={namespaceId} address={address} />
        <OverviewClient key={record.id} {...overview} />
      </>
    );
  }
  const route = request
    ? "request"
    : firstSpaceSection(
        navigation,
        record.role === "owner" || record.role === "admin",
      );
  if (!route) return <LinkNoticePage />;
  const target = webAddress(
    host.bases,
    routePath(route, {
      namespace,
      space: record.slug,
      ...(request ? { key: request } : {}),
    }),
  );
  noteMovedSpace(target, space, record);
  redirectWithPageQuery(host.bases.web, target.href, address, ["request"]);
}

export default withAreas(
  ["agents", "files", "requests", "spaces", "widgets"],
  SpaceFrontPage,
);
