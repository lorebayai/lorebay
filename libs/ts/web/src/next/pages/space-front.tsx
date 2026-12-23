import { host } from "@host";

import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { gate } from "../../server/gate";
import { redirectWithPageQuery } from "../../server/page-routes";
import { readSpaceAddress } from "../../server/space";
import { withAreas } from "../messages";
import LinkNoticePage from "./link-notice";
import type { Search } from "./query-values";
import { guardedRead } from "./read-guard";
import { noteMovedSpace } from "./space-page";

type Params = { namespace: string; space: string };

/** A space's bare address: a member goes on to Tasks, anyone else gets the link notice. */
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
  if (search.request !== undefined) return <LinkNoticePage />;
  const result = await guardedRead(address, async () => {
    const access = await gate("space");
    if (access.kind === "notice") return undefined;
    const record = await readSpaceAddress(namespace, space, true);
    return "caller_person" in record ? record : undefined;
  });
  // The notice draws the join offer, and repeats the read to say what failed.
  if (result.kind === "failed" || !result.value) return <LinkNoticePage />;
  const target = webAddress(
    host.bases,
    routePath("tasks", { namespace, space: result.value.slug }),
  );
  noteMovedSpace(target, space, result.value);
  redirectWithPageQuery(host.bases.web, target.href, address);
}

export default withAreas(["spaces"], SpaceFrontPage);
