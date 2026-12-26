import type { WebMessageKey } from "../../messages";
import type { ConsentRefusalCause } from "../views/agents/joining/consent-view";

export const consentRefusalKeys = {
  address: "web.accountAccess.consent.refused.causes.address",
  client_id_mismatch:
    "web.accountAccess.consent.refused.causes.clientIdMismatch",
  invalid_document: "web.accountAccess.consent.refused.causes.invalidDocument",
  limited: "web.accountAccess.consent.refused.causes.limited",
  redirect_uri_not_listed:
    "web.accountAccess.consent.refused.causes.redirectUriNotListed",
  response: "web.accountAccess.consent.refused.causes.response",
  too_large: "web.accountAccess.consent.refused.causes.tooLarge",
  unreachable: "web.accountAccess.consent.refused.causes.unreachable",
} satisfies Record<ConsentRefusalCause, WebMessageKey>;
