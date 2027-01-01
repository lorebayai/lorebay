import { host } from "@host";
import { notFound } from "next/navigation";
import { pageTitleMetadata } from "../page-metadata";

import { getLocale, getTranslations } from "next-intl/server";

import { z } from "zod";
import { getAgent } from "../../api/agents";
import type { InboxAgent } from "../../api/notifications";
import { isReleased, releasedSurfaces } from "../../capabilities";
import { routePath } from "../../routes";
import {
  readInboxDocumentRestriction,
  requestAddress,
  webAddress,
} from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import {
  readAllSpaces,
  readFrameProjection,
  readFrameTimeZone,
} from "../../server/frame";
import { isInboxScopeDenial, readInboxAccess } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import {
  AccountStoreUnreachable,
  endSessionOnRefusal,
} from "../../server/session";
import { filled, slotContext } from "../../slots";
import { LinkNoticeView } from "../../shell/link-notice/link-notice-view";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import {
  deliverInboxSubmission,
  focusInbox,
  olderInbox,
  prepareInboxSubmission,
  refreshInbox,
  takeBackKnowledge,
  type PrepareInboxSubmission,
} from "../actions/inbox";
import { DrawnNamespace } from "../layouts/current-namespace";
import ShellNotFoundPage from "../shell-not-found";
import { withAreas } from "../messages";
import { readConnect } from "./connect-ai-data";
import { attempt, readLostAccessNotice } from "./home-data";
import { InboxClient } from "./inbox-client";
import {
  type InboxFilters,
  readInbox,
  readInboxSpaceFilter,
  readLinkedRequest,
  readRelayedDecision,
} from "./inbox-data";
import { noticeWayBack } from "./notice-namespace";

export const generateMetadata = pageTitleMetadata("inbox");

type Search = Record<string, string | string[] | undefined>;

async function readAgentSeed(
  namespaceId: string,
  agentId: string | undefined,
): Promise<InboxAgent | undefined> {
  if (!agentId) return undefined;
  try {
    const agent = await call(getAgent, {
      namespace: namespaceId,
      agent: agentId,
    });
    return {
      id: agent.id,
      name: agent.name,
      sponsor: agent.sponsor_name
        ? { id: agent.sponsor, name: agent.sponsor_name }
        : null,
    };
  } catch (error) {
    if (error instanceof WebApiError && [402, 403, 404].includes(error.status))
      return undefined;
    throw error;
  }
}

async function inboxPage(query: Search) {
  const access = await readInboxAccess();
  if (access.kind === "notice")
    return { kind: "notice" as const, address: access.address };
  if (access.kind === "denied") notFound();
  const { viewer, namespace } = access;
  const space = await readInboxSpaceFilter(namespace.id, query.space);
  if (space === null) notFound();
  const tab = query.view === "all" ? "all" : "waiting";
  const resolvedFilter =
    tab === "waiting" && query.view === "relayed" ? "relayed" : undefined;
  const agent =
    typeof query.agent === "string"
      ? z.uuidv7().safeParse(query.agent).data
      : undefined;
  const order =
    query.sort === "oldest" ||
    (tab === "waiting" && (query.sort === "space" || query.sort === "kind"))
      ? query.sort
      : "default";
  const filters: InboxFilters = {
    tab,
    resolvedFilter,
    order,
    space,
    agent,
    kind: typeof query.kind === "string" && query.kind ? query.kind : undefined,
  };
  const addressed =
    typeof query.request === "string" ? query.request : undefined;
  const notMe =
    resolvedFilter === "relayed"
      ? z.uuidv7().safeParse(query["not-me"]).data
      : undefined;
  const relayedCursor =
    resolvedFilter === "relayed" &&
    typeof query.cursor === "string" &&
    query.cursor
      ? query.cursor
      : undefined;
  const [
    data,
    linkedRead,
    initialAgent,
    { frame, spacesComplete },
    displayTimeZone,
  ] = await Promise.all([
    readInbox(namespace.slug, namespace.id, filters, relayedCursor),
    readLinkedRequest(
      namespace.id,
      addressed,
      namespace.permissions.has("read_content"),
    ),
    readAgentSeed(namespace.id, agent),
    readFrameProjection(),
    readFrameTimeZone(),
  ]);
  // An email's link can name an answer past the first page.
  const linkedRelayed =
    notMe && !data.relayed?.items.some(({ id }) => id === notMe)
      ? await readRelayedDecision(namespace.id, { id: notMe })
      : undefined;
  // Without the frame's spaces, only this list says which one the reader has lost.
  const readableSpaces =
    !spacesComplete && namespace.permissions.has("read_content")
      ? (await readAllSpaces(namespace.id)).map(({ id }) => id)
      : undefined;
  return {
    kind: "ready" as const,
    scope: {
      namespace: namespace.slug,
      namespaceId: namespace.id,
      viewer: viewer.userId,
    },
    reader: namespace.person_id,
    data: { ...data, readableSpaces },
    frame,
    spacesComplete,
    displayTimeZone,
    filters,
    initialAgent,
    permissions: namespace.permissions,
    addressed,
    notMe,
    linkedRelayed,
    linked: linkedRead && "id" in linkedRead ? linkedRead : undefined,
    linkedClosed:
      linkedRead && !("id" in linkedRead) ? linkedRead.state : undefined,
  };
}

async function InboxPage({ searchParams }: { searchParams: Promise<Search> }) {
  const [address, restriction] = await Promise.all([
    requestAddress(),
    readInboxDocumentRestriction(),
  ]);
  if (restriction === "denied" || restriction === "scope-denied")
    return <ShellNotFoundPage />;
  const result =
    restriction === "unavailable"
      ? { kind: "failed" as const, detail: undefined }
      : await inboxPage(await searchParams).catch((error: unknown) => {
          endSessionOnRefusal(error, address);
          if (isInboxScopeDenial(error)) notFound();
          if (
            !(error instanceof AccountStoreUnreachable) &&
            !(error instanceof WebApiError)
          )
            throw error;
          if (
            error instanceof WebApiError &&
            error.kind === "problem" &&
            error.status < 500 &&
            error.status !== 429 &&
            error.status !== 422
          )
            throw error;
          return {
            kind: "failed" as const,
            detail: error instanceof WebApiError ? error.detail : undefined,
          };
        });
  if (result.kind === "notice")
    return (
      <LinkNoticeView
        address={result.address}
        frame="shell"
        back={noticeWayBack()}
      />
    );
  if (result.kind === "failed") {
    const t = await getTranslations();
    return (
      <AddressStateView
        state="error"
        detail={result.detail ?? t("web.catchUp.inbox.loadFailed")}
        retryHref={
          address === "/"
            ? webAddress(host.bases, routePath("inbox")).href
            : new URL(address, host.bases.web).href
        }
      />
    );
  }
  const { scope } = result;

  // The page registers the nested action that the browser retains before the first write.
  const prepare: PrepareInboxSubmission = async (input, key) => {
    "use server";

    const admitted = await prepareInboxSubmission(scope, input, key);
    if (!admitted.ok) return admitted;
    if ("kind" in admitted.value) return { ok: true, value: admitted.value };
    const accepted = admitted.value;

    async function execute() {
      "use server";

      return deliverInboxSubmission(scope, accepted);
    }

    return { ok: true, value: { execute } };
  };

  const discovery = await readDiscovery();
  const namespace = await pageNamespace();
  const ctx = slotContext(discovery, namespace, null, await getLocale());
  // A Host's banner may be async and resolve to nothing: only the resolved value says whether one shows.
  const released = releasedSurfaces(discovery);
  const [banner, lostAccess] = await Promise.all([
    attempt(address, true, async () => host.slots.inboxBanner?.(ctx)),
    readLostAccessNotice(address, namespace, released),
  ]);
  const inboxBanner =
    banner.ok && filled(banner.value) ? banner.value : undefined;
  // Home starts a new person where it is released; the Inbox does it elsewhere.
  // An unread banner may hold an invitation, which the card alone would pass over.
  const connect =
    banner.ok && !isReleased("home", released)
      ? await readConnect(address, namespace)
      : undefined;
  // The states after the card and its next step say nothing waits, which a banner denies.
  const agentsAtWork =
    connect?.state.kind !== "card" && connect?.state.kind !== "next";

  return (
    <>
      <DrawnNamespace id={scope.namespaceId} address={address} />
      <InboxClient
        key={`${String(result.scope.viewer.length)}:${result.scope.viewer}${result.scope.namespaceId}`}
        {...result}
        actions={{
          focusInbox,
          olderInbox,
          refreshInbox,
          takeBackKnowledge,
          prepare,
        }}
        webBase={host.bases.web}
        inboxBanner={inboxBanner}
        lostAccess={lostAccess}
        inboxEmpty={
          connect?.state.kind === "card"
            ? host.slots.inboxEmpty?.(ctx)
            : undefined
        }
        connect={inboxBanner && agentsAtWork ? undefined : connect}
        notificationGroups={host.slots.notificationGroups?.(ctx) ?? null}
      />
    </>
  );
}

export default withAreas(
  [
    "web.catchUp",
    "web.connectAi",
    "ui.spaces",
    "ui.diffView",
    "ui.files",
    "web.knowledge",
    "web.requestPages",
    "web.requestMove",
    "web.requestReview",
    "requests",
  ],
  InboxPage,
);
