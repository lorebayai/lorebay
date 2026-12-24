import { host } from "@host";

import { routePath } from "../../routes";
import { webAddress } from "../../server/address";
import type {
  LinkNoticeViewProps,
  NoticeWayBack,
} from "../../shell/link-notice/link-notice-view";

/** Where a standalone notice's one action leads: the server's start page. */
export function noticeWayBack(): NoticeWayBack {
  return { href: webAddress(host.bases, routePath("start")).href };
}

/** A namespace's Inbox; an `id` selects that request, whichever space it is in. */
export function inboxAddress(namespace: string, id?: string): URL {
  const inbox = webAddress(host.bases, routePath("inbox"));
  // TODO(#1525): pass the namespace's ID once `?namespace=` takes one.
  inbox.searchParams.set("namespace", namespace);
  // A request key is unique only within its space, so the Inbox takes the ID.
  if (id) inbox.searchParams.set("request", id);
  return inbox;
}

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
