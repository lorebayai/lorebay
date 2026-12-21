import { host } from "@host";
import { notFound } from "next/navigation";

import { getLink } from "../../api/keys";
import { requestAddress } from "../../server/address";
import { redirectWithPageQuery } from "../../server/page-routes";
import { call } from "../../server/caller";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { readSpace } from "../../server/space";
import { LinkNoticeView } from "../../shell/link-notice/link-notice-view";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import { guardedRead } from "./read-guard";

export default async function SpaceLinkPage({
  params,
}: {
  params: Promise<{ token: string }>;
}) {
  const address = await requestAddress();
  const href = new URL(address, host.bases.web).href;
  const result = await guardedRead(address, async () => {
    const access = await gate("space_link");
    if (access.kind === "notice") return access;
    const { token } = await params;
    const { slug: namespace } = await pageNamespace();
    const link = await call(getLink, { namespace, token });
    if (link.kind !== "space") notFound();
    await readSpace(link.namespace.slug, link.space.id);
    return { kind: "space", address: link.address } as const;
  });
  if (result.kind === "failed")
    return (
      <AddressStateView state="error" detail={result.detail} retryHref={href} />
    );
  if (result.value.kind === "notice")
    return <LinkNoticeView address={href} frame="shell" />;
  redirectWithPageQuery(host.bases.web, result.value.address, href, [
    "namespace",
  ]);
}
