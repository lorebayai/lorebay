import { host } from "@host";

import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { gate } from "../../server/gate";
import { redirectWithPageQuery } from "../../server/page-routes";
import { readSpaceAddress } from "../../server/space";
import { firstSpaceSection } from "../../shell/route-navigation";
import { withAreas } from "../messages";
import LinkNoticePage from "./link-notice";
import { type Search, words } from "./query-values";
import { guardedRead } from "./read-guard";
import { noteMovedSpace, readSpacePage, SpacePageFailure } from "./space-page";

type Params = { namespace: string; space: string };

/** A space's bare address: a member goes on to its first section, anyone else gets the link notice. */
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
  const result = await guardedRead(address, async () => {
    const access = await gate("space");
    if (access.kind === "notice") return { kind: "notice" } as const;
    const record = await readSpaceAddress(namespace, space, true);
    if (!("caller_person" in record)) return { kind: "join" } as const;
    const { navigation } = await readSpacePage({
      namespace,
      space: record.slug,
    });
    return { kind: "open", record, navigation } as const;
  });
  if (result.kind === "failed")
    return <SpacePageFailure address={address} detail={result.detail} />;
  if (result.value.kind === "notice") return <LinkNoticePage />;
  // The space layout draws the join offer here, and a redirect would skip it.
  if (result.value.kind === "join") return null;
  const { record, navigation } = result.value;
  const request = words(search.request);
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

export default withAreas(["spaces"], SpaceFrontPage);
