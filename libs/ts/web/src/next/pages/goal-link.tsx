import { host } from "@host";
import { notFound } from "next/navigation";
import { getLink } from "../../api/keys";
import { isReleased } from "../../capabilities";
import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { call } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { redirectWithPageQuery } from "../../server/page-routes";
import { requireViewer } from "../../server/session";
import { readSpaceAddress } from "../../server/space";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import { withAreas } from "../messages";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";

async function GoalLinkPage({
  params,
}: {
  params: Promise<{ token: string }>;
}) {
  const address = await requestAddress();
  const parsed = new URL(address, host.bases.web);
  const result = await guardedRead(address, async () => {
    await requireViewer(address);
    const [access, released] = await Promise.all([
      gate("goal_link"),
      readReleasedSurfaces(),
    ]);
    if (access.kind === "notice" || !isReleased("goal_page", released))
      return { kind: "notice" } as const;
    const { token } = await params;
    const namespace = await pageNamespace();
    const canJoin =
      isReleased("namespace_page", released) ||
      isReleased("space_pages", released);
    const link = await call(getLink, {
      namespace: namespace.id,
      token,
      expect: "g",
      offer_join: canJoin ? true : undefined,
    });
    if (link.kind === "space" && link.join_offer)
      return { kind: "notice" } as const;
    if (link.kind !== "goal" || !link.space) notFound();
    const space = await readSpaceAddress(
      link.namespace.id,
      link.space.id,
      false,
    );
    const target = webAddress(
      host.bases,
      routePath("goal", {
        namespace: link.namespace.slug,
        space: space.slug,
        key: link.key,
      }),
    );
    return { kind: "goal", address: target.href } as const;
  });
  if (result.kind === "failed") {
    return (
      <AddressStateView
        state="error"
        outside="standalone"
        detail={result.detail}
        retryHref={parsed.href}
      />
    );
  }
  if (result.value.kind === "notice") return <LinkNoticePage />;
  redirectWithPageQuery(host.bases.web, result.value.address, address, [
    "namespace",
  ]);
}

export default withAreas(["web.spaces"], GoalLinkPage);
