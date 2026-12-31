import "server-only";

import { host } from "@host";
import { matchRoute } from "../../routes";
import { withinBasePath } from "../../routes/web-address";

export function requestLinkToken(shortLink: string | null | undefined) {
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
