import { host } from "@host";

import { routePath } from "../../routes";
import { webAddress } from "../../server/address";
import type { LinkNoticeViewProps } from "../../shell/link-notice/link-notice-view";

/** The link notice for a namespace's own address, also used where Home or the start page is the notice. */
export function namespaceNotice(namespace: {
  slug: string;
  name: string;
}): Required<Pick<LinkNoticeViewProps, "object" | "address">> {
  return {
    object: {
      kind: "namespace",
      key: namespace.slug,
      title: namespace.name,
      host: new URL(host.bases.web).host,
    },
    address: webAddress(
      host.bases,
      routePath("namespace", { namespace: namespace.slug }),
    ).href,
  };
}
