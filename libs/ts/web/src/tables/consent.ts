import type { WebMessageKey } from "../../messages";
import type { ConsentRefusalCause } from "../views/agents/joining/consent-view";

export const consentRefusalKeys = {
  address: "web.account.consent.refused.causes.address",
  client_id_mismatch: "web.account.consent.refused.causes.clientIdMismatch",
  invalid_document: "web.account.consent.refused.causes.invalidDocument",
  limited: "web.account.consent.refused.causes.limited",
  redirect_uri_not_listed:
    "web.account.consent.refused.causes.redirectUriNotListed",
  response: "web.account.consent.refused.causes.response",
  too_large: "web.account.consent.refused.causes.tooLarge",
  unreachable: "web.account.consent.refused.causes.unreachable",
} satisfies Record<ConsentRefusalCause, WebMessageKey>;
