import "server-only";

import type { SetupLink } from "../api/accounts";
import type { SetupLinkOffer } from "../views/account/accounts/setup-link/setup-link-view";

export function setupLinkOffer(
  locale: string,
  link: SetupLink,
  timeZone: string,
): SetupLinkOffer {
  return {
    organization: link.tenant.name,
    role: link.role,
    expires: new Intl.DateTimeFormat([locale, "en"], {
      dateStyle: "medium",
      timeStyle: "short",
      timeZone,
    }).format(new Date(link.expires_at)),
    spaces: link.spaces,
    openSpaces: link.open_spaces,
  };
}
