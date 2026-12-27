import "server-only";

import { formats } from "@lorebay/ui/format";
import type { SetupLink } from "../api/accounts";
import type { SetupLinkOffer } from "../views/account/accounts/setup-link/setup-link-view";

export function setupLinkOffer(
  locale: string,
  link: SetupLink,
  timeZone: string,
): SetupLinkOffer {
  const included = new Set(link.spaces?.map(({ id }) => id));
  return {
    organization: link.tenant.name,
    role: link.role,
    expires: formats(locale, timeZone).dateTime(link.expires_at, {
      dateStyle: "medium",
      timeStyle: "short",
    }),
    spaces: link.spaces,
    openSpaces: link.open_spaces?.filter(({ id }) => !included.has(id)),
  };
}
