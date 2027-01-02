import { personFirstName } from "@lorebay/ui/person-initials";
import { host } from "@host";
import { getLocale, getTranslations } from "next-intl/server";
import { pageTitleMetadata } from "../page-metadata";

import { createHomeLayout, getHomeLayout } from "../../api/home";
import { listPeople } from "../../api/people";
import { isMemberSpace } from "../../api/spaces";
import { isReleased } from "../../capabilities";
import type { HostContext } from "../../host";
import { requestAddress } from "../../server/address";
import { call } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import {
  readAllSpaces,
  readFrameProjection,
  readFrameTimeZone,
  readSpaceDirectory,
} from "../../server/frame";
import { gate } from "../../server/gate";
import { pageNamespace, type PageNamespace } from "../../server/namespace";
import { newIdempotencyKey } from "../../shell/action-result";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import { filled, slotContext } from "../../slots";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import { tryReadConnect } from "./connect-ai-data";
import { HomeClient } from "./home-client";
import {
  attempt,
  emptyData,
  homeContext,
  readLostAccessNotice,
  readPersonalUpdates,
} from "./home-data";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";

export const generateMetadata = pageTitleMetadata("home");

async function readLayout(namespace: string) {
  const home = await call(getHomeLayout, { namespace });
  if (home.layout)
    return {
      layout: home.layout,
      setupLine: home.setup_line,
      templates: home.templates,
      firstVisit: false,
    };
  const made = await call(
    createHomeLayout,
    { namespace },
    { idempotencyKey: newIdempotencyKey() },
  );
  if (!made.layout) throw new Error("Home answered no layout.");
  return {
    layout: made.layout,
    setupLine: made.setup_line,
    templates: made.templates,
    firstVisit: true,
  };
}

const noLayout = {
  layout: { revision: 0, template: "balanced", widgets: [], pins: [] },
  setupLine: false,
  templates: [],
  firstVisit: false,
};

/** The admin a person in no space is told to ask. */
async function readContact(address: string, namespace: string) {
  const admins = await attempt(address, true, () =>
    call(listPeople, { namespace, role: "admin", limit: 1 }),
  );
  const admin = admins.ok ? admins.value?.items[0] : undefined;
  return admin && { name: admin.name, username: admin.username };
}

/** The card that connects the reader's AI, or its next step, with the Host's line. */
async function readStart(
  address: string,
  namespace: PageNamespace,
  ctx: HostContext,
  spaces: Parameters<typeof tryReadConnect>[2],
) {
  const connect = await tryReadConnect(address, namespace, spaces);
  if (connect === "unread") return { connectUnread: true };
  // The states after these speak for the Inbox.
  if (connect?.state.kind !== "card" && connect?.state.kind !== "next")
    return undefined;
  const line = await attempt(address, connect.state.kind === "card", async () =>
    host.slots.inboxEmpty?.(ctx),
  );
  return { connect, inboxEmpty: line.ok ? line.value : undefined };
}

async function readPage(address: string) {
  const admission = await gate("home");
  if (admission.kind === "notice" || !admission.viewer) return null;
  const [namespace, { frame }, timeZone] = await Promise.all([
    pageNamespace(),
    readFrameProjection(),
    readFrameTimeZone(),
  ]);
  const [directory, archived] = await Promise.all([
    readSpaceDirectory(namespace.slug),
    readAllSpaces(namespace.slug, "archived"),
  ]);
  const spaces = directory.filter(isMemberSpace);
  const context = homeContext({
    namespace,
    userId: admission.viewer.userId,
    released: frame.released,
    timeZone,
    t: await getTranslations(),
    locale: await getLocale(),
  });
  const mode =
    spaces.length || archived.length
      ? ("ready" as const)
      : namespace.kind === "personal"
        ? ("personal" as const)
        : ("no-space" as const);
  const inboxUpdates =
    mode === "personal" &&
    !isReleased("personal_spaces", frame.released) &&
    isReleased("inbox", frame.released);
  const personalUpdates = inboxUpdates
    ? await attempt(address, true, () => readPersonalUpdates(context))
    : undefined;
  const owner =
    mode === "no-space" && !directory.length
      ? await readContact(address, namespace.slug)
      : undefined;
  const ctx = slotContext(
    await readDiscovery(),
    namespace,
    null,
    await getLocale(),
  );
  const viewer =
    spaces.length > 0 && spaces.every(({ role }) => role === "viewer");
  // A personal Home without personal spaces lists Inbox updates, with no place for the card.
  const offersCard =
    mode === "no-space" ||
    (mode === "ready" && !viewer) ||
    (mode === "personal" && isReleased("personal_spaces", frame.released));
  const [
    { layout, setupLine, templates, firstVisit },
    banner,
    read,
    lostAccess,
  ] = await Promise.all([
    // A first Home takes its template from the person's spaces, so none is made without one.
    mode === "ready" ? readLayout(namespace.id) : noLayout,
    // A Host's banner may resolve to nothing, so only the resolved value says whether one shows.
    attempt(address, true, async () => host.slots.inboxBanner?.(ctx)),
    offersCard ? readStart(address, namespace, ctx, spaces) : undefined,
    readLostAccessNotice(address, namespace, frame.released),
  ]);
  const inboxBanner =
    banner.ok && filled(banner.value) ? banner.value : undefined;
  // An unread banner may hold an invitation, which the card alone would pass over.
  // With a space, a shown invitation keeps the First steps widget.
  const start = !banner.ok
    ? offersCard
      ? { connectUnread: true }
      : undefined
    : mode === "ready" && inboxBanner
      ? undefined
      : read;
  const homeUpkeep = await attempt(address, mode === "ready", async () =>
    host.slots.homeUpkeep?.(ctx),
  );
  const homeEmpty = await attempt(
    address,
    mode === "personal" && !(start && "connect" in start),
    async () => host.slots.homeEmpty?.(ctx),
  );
  return {
    namespace: {
      id: namespace.id,
      slug: namespace.slug,
      personId: namespace.person_id,
      permissions: [...namespace.permissions],
    },
    firstName: personFirstName(frame.viewer.name),
    layout,
    setupLine,
    templates,
    firstVisit,
    mode,
    data: emptyData(context),
    personalUpdates: personalUpdates?.ok ? personalUpdates.value : undefined,
    viewer,
    knownSpaces: [...spaces, ...archived].map(({ id }) => id),
    canBrowseSpaces:
      directory.length > 0 && isReleased("namespace_page", frame.released),
    owner,
    inboxBanner,
    lostAccess,
    homeUpkeep: homeUpkeep.ok ? homeUpkeep.value : undefined,
    homeEmpty: homeEmpty.ok ? homeEmpty.value : undefined,
    ...start,
  };
}

async function HomePage() {
  const address = await requestAddress();
  const result = await guardedRead(address, () => readPage(address));

  if (result.kind === "failed") {
    const base = new URL(host.bases.web);
    const { pathname, search } = new URL(address, base);
    const t = await getTranslations();
    return (
      <AddressStateView
        state="error"
        detail={result.detail ?? t("web.pageServer.home.loadFailed")}
        retryHref={new URL(pathname + search, base.origin).href}
      />
    );
  }
  if (!result.value) return <LinkNoticePage />;
  const { namespace, mode, viewer, ...page } = result.value;
  return (
    <>
      <DrawnNamespace id={namespace.id} address={address} />
      <HomeClient
        // A first space arrives on a refresh; Home takes its state from props once.
        key={`${namespace.id}:${mode}`}
        namespace={namespace}
        webBase={host.bases.web}
        attention={viewer ? "changes" : "waiting"}
        canAnswer={!viewer}
        mode={mode}
        {...page}
      />
    </>
  );
}

export default withAreas(
  [
    "ui.charts",
    "comments",
    "web.connectAi",
    "ui.spaces",
    "ui.diffView",
    "ui.files",
    "ui.fileWidgets",
    "ui.compositions",
    "web.home",
    "ui.homeOnlyWidgets",
    "ui.homeWidgets",
    "web.knowledge",
    "web.knowledgeReview",
    "web.requestReview",
    "web.requests",
    "ui.widgetPatterns",
    "ui.widgets",
  ],
  HomePage,
);
