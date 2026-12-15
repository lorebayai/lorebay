import { host } from "@host";
import { redirect } from "next/navigation";

import { isReleased, releasedSurfaces } from "../../capabilities";
import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { readDiscovery } from "../../server/discovery";
import {
  lostNamespaceMove,
  readNamespaceResolution,
} from "../../server/namespace";
import { endSessionOnRefusal, getViewer } from "../../server/session";
import { LinkNoticeView } from "../../shell/link-notice/link-notice-view";
import { namespaceNotice } from "./notice-namespace";

export default async function StartPage() {
  const address = await requestAddress();
  const start = webAddress(host.bases, routePath("start"));
  const query = new URL(address, start).searchParams;
  if (!(await getViewer())) {
    const SignedOutHome = host.signedOutHome;
    if (SignedOutHome === undefined || typeof SignedOutHome === "string")
      redirect(
        SignedOutHome ?? webAddress(host.bases, routePath("sign_in")).href,
      );
    return <SignedOutHome />;
  }

  const lost = query.get("lost");
  if (lost) {
    const move = await lostNamespaceMove(lost).catch((error: unknown) => {
      endSessionOnRefusal(error, address);
      throw error;
    });
    if (move) redirect(move);
  }

  const released = releasedSurfaces(await readDiscovery());
  const destination = isReleased("home", released)
    ? "home"
    : isReleased("inbox", released)
      ? "inbox"
      : null;
  if (destination) {
    const next = webAddress(host.bases, routePath(destination));
    for (const name of ["namespace", "notice", "org"]) {
      const value = query.get(name);
      if (value !== null) next.searchParams.set(name, value);
    }
    redirect(next.href);
  }

  const resolution = await readNamespaceResolution().catch((error: unknown) => {
    endSessionOnRefusal(error, address);
    throw error;
  });
  if (resolution.kind === "move") redirect(resolution.address);
  const notice =
    resolution.kind === "current"
      ? namespaceNotice(resolution.namespace)
      : undefined;
  return (
    <LinkNoticeView
      object={notice?.object}
      address={notice?.address ?? start.href}
      frame="standalone"
    />
  );
}
