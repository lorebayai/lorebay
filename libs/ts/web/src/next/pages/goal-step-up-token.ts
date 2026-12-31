import "server-only";

import { host } from "@host";
import type { GoalRead } from "../../api/goals";
import { getPersonRequest } from "../../api/requests";
import { isReleased } from "../../capabilities";
import { matchRoute } from "../../routes";
import { withinBasePath } from "../../routes/web-address";
import { call } from "../../server/caller";
import { achievementRequestFor } from "./goal-projection";
import type { readSpacePage } from "./space-page";

function requestLinkToken(shortLink: string | null | undefined) {
  if (!shortLink) return undefined;
  const configured = new URL(host.bases.web);
  const parsed = URL.parse(shortLink);
  if (!parsed || parsed.origin !== configured.origin) return undefined;
  const prefix = configured.pathname.replace(/\/+$/u, "");
  if (!withinBasePath(parsed.pathname, prefix)) return undefined;
  const relative = parsed.pathname.slice(prefix.length) || "/";
  const matched = matchRoute(relative);
  return matched?.id === "request_link" ? matched.params.token : undefined;
}

export async function readGoalStepUpToken(
  goal: GoalRead,
  reader: string | undefined,
  { namespace, space, navigation }: Awaited<ReturnType<typeof readSpacePage>>,
) {
  const request = achievementRequestFor(goal, reader)?.request.id;
  if (
    !request ||
    !goal.checks.some(({ state }) => state === "claimed_pass") ||
    !isReleased("step_up", navigation.released) ||
    !isReleased("short_links", navigation.released)
  )
    return;
  const result = await call(getPersonRequest, {
    namespace: namespace.id,
    space: space.id,
    request,
  }).catch(() => undefined);
  return requestLinkToken(result?.short_link);
}
