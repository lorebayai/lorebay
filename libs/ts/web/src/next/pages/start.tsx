import { host } from "@host";
import { headers } from "next/headers";
import { redirect } from "next/navigation";
import { getLocale, getTranslations } from "next-intl/server";

import { isReleased, releasedSurfaces } from "../../capabilities";
import { routePath } from "../../routes";
import {
  accountDeletedHeader,
  requestAddress,
  webAddress,
} from "../../server/address";
import { redirectWithPageQuery } from "../../server/page-routes";
import { readDiscovery } from "../../server/discovery";
import {
  getAcceptedViewer,
  isDeletedSignIn,
  withEndedNotice,
} from "../../server/gate";
import {
  lostNamespaceMove,
  readNamespaceResolution,
} from "../../server/namespace";
import { endSessionOnRefusal } from "../../server/session";
import { slotContext } from "../../slots";
import { routeIsVisible } from "../../shell/route-navigation";
import { LinkNoticeView } from "../../shell/link-notice/link-notice-view";
import { withAreas } from "../messages";
import { namespaceNotice } from "./notice-namespace";
import { StandaloneNoticeClient } from "./standalone-notice-client";

async function StartPage() {
  const address = await requestAddress();
  if ((await headers()).has(accountDeletedHeader)) {
    redirect(webAddress(host.bases, routePath("account_deleted")).href);
  }
  const start = webAddress(host.bases, routePath("start"));
  const query = new URL(address, start).searchParams;
  const viewer = await getAcceptedViewer();
  // A deleted account reads on, and those reads lead to its own page.
  if (!viewer && !(await isDeletedSignIn())) {
    const SignedOutHome = host.signedOutHome;
    if (SignedOutHome === undefined || typeof SignedOutHome === "string")
      redirect(
        SignedOutHome ??
          (await withEndedNotice(webAddress(host.bases, routePath("sign_in"))))
            .href,
      );
    return <SignedOutHome />;
  }

  const lost = query.get("lost");
  if (lost) {
    const move = await lostNamespaceMove(lost).catch((error: unknown) => {
      endSessionOnRefusal(error, address);
      throw error;
    });
    if (move) redirectWithPageQuery(host.bases.web, move, query);
  }

  const discovery = await readDiscovery();
  const released = releasedSurfaces(discovery);
  const destination = routeIsVisible({ released }, "home")
    ? "home"
    : isReleased("inbox", released)
      ? "inbox"
      : null;
  if (destination)
    redirectWithPageQuery(
      host.bases.web,
      webAddress(host.bases, routePath(destination)).href,
      query,
    );

  const resolution = await readNamespaceResolution().catch((error: unknown) => {
    endSessionOnRefusal(error, address);
    throw error;
  });
  if (resolution.kind === "move")
    redirectWithPageQuery(host.bases.web, resolution.address, query);
  const namespace =
    resolution.kind === "current" ? resolution.namespace : undefined;
  const t = await getTranslations();
  const notice = namespace
    ? namespaceNotice(namespace)
    : { address: start.href };
  const back = namespace
    ? {
        href: notice.address,
        label: t.rich("web.home.start.open", {
          name: namespace.name,
          v: (value) => <bdi>{value}</bdi>,
        }),
      }
    : isReleased("sign_in", released)
      ? {
          href: webAddress(host.bases, routePath("sign_in")).href,
          label: t("web.home.start.signIn"),
        }
      : undefined;
  return (
    <StandaloneNoticeClient
      webBase={host.bases.web}
      reader={viewer?.userId}
      returnPath={address}
    >
      {host.slots.pageBanner?.(
        slotContext(discovery, null, null, await getLocale()),
      )}
      <LinkNoticeView {...notice} frame="standalone" back={back} />
    </StandaloneNoticeClient>
  );
}

export default withAreas(["home"], StartPage);
