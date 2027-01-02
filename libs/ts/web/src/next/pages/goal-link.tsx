import { host } from "@host";
import { notFound } from "next/navigation";
import { isReleased } from "../../capabilities";
import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { gate } from "../../server/gate";
import {
  goalLinkStepUpReleased,
  readGoalLinkStepUp,
  resolveGoalShortLink,
} from "../../server/goal-link-step-up";
import { redirectWithPageQuery } from "../../server/page-routes";
import { requireViewer } from "../../server/session";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import { routeIsVisible } from "../../shell/route-navigation";
import { Messages } from "../messages";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";
import {
  RequestStepUpClient,
  RequestStepUpLost,
} from "./request-step-up-client";
import { StandaloneNoticeClient } from "./standalone-notice-client";

export default async function GoalLinkPage({
  params,
}: {
  params: Promise<{ token: string }>;
}) {
  const address = await requestAddress();
  const parsed = new URL(address, host.bases.web);
  const { token } = await params;
  const result = await guardedRead(address, async () => {
    const viewer = await requireViewer(address);
    const [access, released] = await Promise.all([
      gate("goal_link"),
      readReleasedSurfaces(),
    ]);
    const canDecide = goalLinkStepUpReleased(released);
    if (
      access.kind === "notice" ||
      (!canDecide && !isReleased("goal_page", released))
    )
      return { kind: "notice" } as const;

    const resumed = canDecide && parsed.searchParams.has("resume");
    const lost = {
      kind: "lost",
      viewerId: viewer.userId,
      homeHref: routeIsVisible({ released }, "home")
        ? webAddress(host.bases, routePath("home")).href
        : undefined,
      startHref: webAddress(host.bases, routePath("start")).href,
    } as const;
    try {
      const link = await resolveGoalShortLink(token, released, true);
      if (link?.kind === "join") return { kind: "notice" } as const;
      if (!link) return resumed ? lost : notFound();
      if (canDecide) {
        const model = await readGoalLinkStepUp(token, link, released, resumed);
        if (model)
          return { kind: "stepUp", viewerId: viewer.userId, model } as const;
        if (resumed) return lost;
      }
      return link.href
        ? ({ kind: "goal", href: link.href } as const)
        : ({ kind: "notice" } as const);
    } catch (error) {
      if (
        resumed &&
        error instanceof WebApiError &&
        (error.status === 403 || error.status === 404)
      )
        return lost;
      throw error;
    }
  });
  if (result.kind === "failed") {
    return (
      <AddressStateView
        state="error"
        outside="standalone"
        detail={result.detail}
        retryHref={parsed.href}
      />
    );
  }
  const page = result.value;
  if (page.kind === "notice") return <LinkNoticePage />;
  if (page.kind === "goal")
    return redirectWithPageQuery(host.bases.web, page.href, address, [
      "namespace",
    ]);

  parsed.searchParams.delete("resume");
  const changeAccount = webAddress(host.bases, routePath("sign_in"));
  changeAccount.searchParams.set("next", parsed.pathname + parsed.search);
  return (
    <StandaloneNoticeClient
      webBase={host.bases.web}
      reader={page.viewerId}
      returnPath={address}
      reloadOnRestore
    >
      <Messages
        areas={[
          "ui.diffView",
          "ui.goals",
          "web.goalStepUp",
          "web.knowledge",
          "web.stepUp",
          "web.requests",
          "web.requestStepUp",
          "web.requestReview",
        ]}
      >
        {page.kind === "lost" ? (
          <RequestStepUpLost
            token={token}
            viewerId={page.viewerId}
            targetKind="goal"
            changeAccountHref={changeAccount.href}
            homeHref={page.homeHref}
            startHref={page.startHref}
            webBase={host.bases.web}
          />
        ) : (
          <RequestStepUpClient
            initial={page.model}
            webBase={host.bases.web}
            viewerId={page.viewerId}
          />
        )}
      </Messages>
    </StandaloneNoticeClient>
  );
}
