import { host } from "@host";
import { notFound } from "next/navigation";

import { getLink } from "../../api/keys";
import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { call } from "../../server/caller";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { redirectWithPageQuery } from "../../server/page-routes";
import { readSpaceAddress } from "../../server/space";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import { withAreas } from "../messages";
import { guardedRead } from "./read-guard";
import LinkNoticePage from "./link-notice";

async function SpaceLinkPage({
  params,
}: {
  params: Promise<{ token: string }>;
}) {
  const address = await requestAddress();
  const parsed = new URL(address, host.bases.web);
  const result = await guardedRead(address, async () => {
    const access = await gate("space_link");
    if (access.kind === "notice") return access;
    const { token } = await params;
    const { slug: namespace } = await pageNamespace();
    const link = await call(getLink, { namespace, token, expect: "s" });
    if (link.kind !== "space" || link.join_offer) notFound();
    const space = await readSpaceAddress(
      link.namespace.slug,
      link.space.id,
      !parsed.searchParams.has("request"),
    );
    const target = webAddress(
      host.bases,
      routePath("space", {
        namespace: link.namespace.slug,
        space: space.slug,
      }),
    );
    return { kind: "space", address: target.href } as const;
  });
  if (result.kind === "failed")
    return (
      <AddressStateView
        state="error"
        detail={result.detail}
        retryHref={parsed.href}
      />
    );
  if (result.value.kind === "notice") return <LinkNoticePage />;
  redirectWithPageQuery(host.bases.web, result.value.address, address, [
    "namespace",
  ]);
}

export default withAreas(["spaces"], SpaceLinkPage);
