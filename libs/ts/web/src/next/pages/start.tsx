import { host } from "@host";
import { redirect } from "next/navigation";

import { releasedSurfaces } from "../../api/discovery";
import { isReleased } from "../../release";
import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { readDiscovery } from "../../server/discovery";
import { lostNamespaceMove } from "../../server/namespace";
import { endSessionOnRefusal, getViewer } from "../../server/session";
import { LinkNoticeView } from "../../shell/link-notice/link-notice-view";

export default async function StartPage() {
  const address = await requestAddress();
  const start = webAddress(host.bases, routePath("start"));
  const query = new URL(address, start).searchParams;
  if (!(await getViewer()))
    redirect(
      host.signedOutHome ?? webAddress(host.bases, routePath("sign_in")).href,
    );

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

  return <LinkNoticeView address={start.href} frame="standalone" />;
}
