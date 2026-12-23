import { host } from "@host";
import { getTranslations } from "next-intl/server";

import { createHomeLayout, getHomeLayout } from "../../api/home";
import { listPeople } from "../../api/people";
import { isMemberSpace } from "../../api/spaces";
import { isReleased } from "../../capabilities";
import { requestAddress } from "../../server/address";
import { call } from "../../server/caller";
import {
  readAllSpaces,
  readFrameProjection,
  readFrameTimeZone,
  readSpaceDirectory,
} from "../../server/frame";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { newIdempotencyKey } from "../../shell/action-result";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import { HomeClient } from "./home-client";
import {
  attempt,
  homeSources,
  readHome,
  readPersonalUpdates,
  type HomeContext,
} from "./home-data";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";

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
  const t = await getTranslations();
  const context: HomeContext = {
    namespace: namespace.slug,
    namespaceId: namespace.id,
    userId: admission.viewer.userId,
    personId: namespace.person_id ?? admission.viewer.userId,
    spaces,
    released: frame.released,
    timeZone,
    webBase: host.bases.web,
    nowMs: Date.now(),
    t,
  };
  const mode = spaces.length
    ? ("ready" as const)
    : namespace.kind === "personal"
      ? ("personal" as const)
      : ("no-space" as const);
  // A first Home takes its template from the person's spaces, so none is made without one.
  const { layout, setupLine, templates, firstVisit } =
    mode === "ready" ? await readLayout(namespace.slug) : noLayout;
  const inboxUpdates =
    mode === "personal" &&
    !isReleased("personal_spaces", frame.released) &&
    isReleased("inbox", frame.released);
  const [reads, personalUpdates] = await Promise.all([
    readHome(
      address,
      { ...context, allGoals: layout.template === "follow_along" },
      mode === "ready" ? homeSources(frame.released) : new Set(),
    ),
    inboxUpdates
      ? attempt(address, true, () => readPersonalUpdates(context))
      : undefined,
  ]);
  const owner =
    mode === "no-space" && !directory.length
      ? await readContact(address, namespace.slug)
      : undefined;
  return {
    namespace: {
      id: namespace.id,
      slug: namespace.slug,
      permissions: [...namespace.permissions],
    },
    firstName: frame.viewer.name.trim().split(/\s+/u)[0] ?? frame.viewer.name,
    layout,
    setupLine,
    templates,
    firstVisit,
    mode,
    reads,
    personalUpdates: personalUpdates?.ok ? personalUpdates.value : undefined,
    viewer: spaces.length > 0 && spaces.every(({ role }) => role === "viewer"),
    knownSpaces: [...spaces, ...archived].map(({ id }) => id),
    canBrowseSpaces:
      directory.length > 0 && isReleased("namespace_page", frame.released),
    owner,
  };
}

async function HomePage() {
  const address = await requestAddress();
  const result = await guardedRead(address, () => readPage(address));

  if (result.kind === "failed") {
    const base = new URL(host.bases.web);
    const { pathname, search } = new URL(address, base);
    return (
      <AddressStateView
        state="error"
        detail={result.detail ?? "Home couldn’t load."}
        retryHref={new URL(pathname + search, base.origin).href}
      />
    );
  }
  if (!result.value) return <LinkNoticePage />;
  const { namespace, reads, mode, viewer, ...page } = result.value;
  return (
    <>
      <DrawnNamespace id={namespace.id} address={address} />
      <HomeClient
        key={namespace.id}
        namespace={namespace}
        webBase={host.bases.web}
        attention={viewer ? "changes" : "waiting"}
        canAnswer={!viewer}
        mode={mode}
        reads={reads}
        {...page}
      />
    </>
  );
}

export default withAreas(
  [
    "account",
    "agents",
    "comments",
    "files",
    "goals",
    "home",
    "requests",
    "widgets",
  ],
  HomePage,
);
