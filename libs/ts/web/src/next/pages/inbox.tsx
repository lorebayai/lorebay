import { host } from "@host";

import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { WebApiError } from "../../server/caller";
import { readFrame } from "../../server/frame";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import {
  AccountStoreUnreachable,
  endSessionOnRefusal,
  requireViewer,
} from "../../server/session";
import { LinkNoticeView } from "../../shell/link-notice/link-notice-view";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import { InboxClient } from "./inbox-client";
import { type InboxFilters, readInbox } from "./inbox-data";

type Search = Record<string, string | string[] | undefined>;

async function inboxPage(query: Search, address: string) {
  const access = await gate("inbox");
  if (access.kind === "notice")
    return { kind: "notice" as const, address: access.address };
  const viewer = access.viewer ?? (await requireViewer(address));
  const namespace = await pageNamespace();
  const tab = query.view === "all" ? "all" : "waiting";
  const order =
    query.sort === "oldest" ||
    (tab === "waiting" && (query.sort === "space" || query.sort === "kind"))
      ? query.sort
      : "default";
  const filters: InboxFilters = {
    tab,
    order,
    space:
      typeof query.space === "string" && query.space ? query.space : undefined,
    kind: typeof query.kind === "string" && query.kind ? query.kind : undefined,
  };
  const [data, frame] = await Promise.all([
    readInbox(namespace.slug, namespace.id, filters),
    readFrame(),
  ]);
  return {
    kind: "ready" as const,
    scope: {
      namespace: namespace.slug,
      namespaceId: namespace.id,
      viewer: viewer.userId,
    },
    data,
    frame,
    filters,
    permissions: namespace.permissions,
    addressed: typeof query.request === "string" ? query.request : undefined,
  };
}

export default async function InboxPage({
  searchParams,
}: {
  searchParams: Promise<Search>;
}) {
  const address = await requestAddress();
  const result = await inboxPage(await searchParams, address).catch(
    (error: unknown) => {
      endSessionOnRefusal(error, address);
      if (
        !(error instanceof AccountStoreUnreachable) &&
        !(error instanceof WebApiError)
      )
        throw error;
      if (
        error instanceof WebApiError &&
        error.kind === "problem" &&
        error.status < 500 &&
        error.status !== 422
      )
        throw error;
      return {
        kind: "failed" as const,
        detail: error instanceof WebApiError ? error.detail : undefined,
      };
    },
  );
  if (result.kind === "notice")
    return <LinkNoticeView address={result.address} frame="shell" />;
  if (result.kind === "failed")
    return (
      <AddressStateView
        state="error"
        detail={result.detail ?? "The Inbox couldn’t load."}
        retryHref={
          address === "/"
            ? webAddress(host.bases, routePath("inbox")).href
            : new URL(address, host.bases.web).href
        }
      />
    );
  return (
    <InboxClient
      key={JSON.stringify([result.scope.viewer, result.scope.namespaceId])}
      {...result}
      webBase={host.bases.web}
    />
  );
}
