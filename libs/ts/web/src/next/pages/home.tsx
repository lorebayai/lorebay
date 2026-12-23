import { host } from "@host";

import { createHomeLayout, getHomeLayout } from "../../api/home";
import { requestAddress } from "../../server/address";
import { call } from "../../server/caller";
import {
  readAllSpaces,
  readFrameProjection,
  readFrameTimeZone,
} from "../../server/frame";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { newIdempotencyKey } from "../../shell/action-result";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import { DrawnNamespace } from "../layouts/current-namespace";
import { HomeClient } from "./home-client";
import {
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
      firstVisit: false,
    };
  const made = await call(
    createHomeLayout,
    { namespace },
    { idempotencyKey: newIdempotencyKey() },
  );
  if (!made.layout) throw new Error("Home answered no layout.");
  return { layout: made.layout, setupLine: made.setup_line, firstVisit: true };
}

async function readPage(address: string) {
  const admission = await gate("home");
  if (admission.kind === "notice" || !admission.viewer) return null;
  const [namespace, { frame }, timeZone] = await Promise.all([
    pageNamespace(),
    readFrameProjection(),
    readFrameTimeZone(),
  ]);
  const spaces = await readAllSpaces(namespace.slug);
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
  };
  const mode =
    namespace.kind === "personal"
      ? ("personal" as const)
      : spaces.length
        ? ("ready" as const)
        : ("no-space" as const);
  const { layout, setupLine, firstVisit } = await readLayout(namespace.slug);
  const sources =
    mode === "ready" ? homeSources(layout, frame.released) : new Set<never>();
  const [reads, personalUpdates] = await Promise.all([
    readHome(address, context, sources),
    mode === "personal" ? readPersonalUpdates(context) : undefined,
  ]);
  return {
    namespace: {
      id: namespace.id,
      slug: namespace.slug,
      permissions: [...namespace.permissions],
    },
    firstName: frame.viewer.name.trim().split(/\s+/u)[0] ?? frame.viewer.name,
    layout,
    setupLine,
    firstVisit,
    mode,
    reads,
    personalUpdates,
  };
}

export default async function HomePage() {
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
  const { namespace, reads, mode, ...page } = result.value;
  return (
    <>
      <DrawnNamespace id={namespace.id} address={address} />
      <HomeClient
        key={namespace.id}
        namespace={namespace}
        webBase={host.bases.web}
        attention={
          !reads.queue.length && reads.changes.length ? "changes" : "waiting"
        }
        canAnswer
        mode={mode}
        reads={reads}
        {...page}
      />
    </>
  );
}
