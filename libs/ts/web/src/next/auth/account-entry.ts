import { host } from "@host";
import { headers } from "next/headers";

import type { Capabilities } from "../../api/discovery";
import { isReleased, releasedSurfaces } from "../../capabilities";
import { routePath, routes, type RouteId } from "../../routes";
import {
  readAccountDocument,
  type AccountDiscovery,
} from "../../server/account-document";
import type { ConfirmationKind } from "../../server/auth";
import { addressHeader, webAddress } from "../../server/address";
import { type AccountMethods } from "../../views/account/accounts/sign-up/account-parts";

export async function challengeDelivery() {
  const [request, document] = await Promise.all([
    headers(),
    readAccountDocument(),
  ]);
  const nonce = request.get("x-nonce") ?? undefined;
  return {
    nonce: document?.challenge ? nonce : undefined,
    softNavigation: request.has(addressHeader) && nonce === undefined,
  };
}

export async function documentBotCheck(fallback: Capabilities["bot_check"]) {
  const snapshot = await readAccountDocument();
  if (!snapshot) return fallback;
  return snapshot.challenge ? snapshot.discovery.capabilities.bot_check : null;
}

export function entryAddress(route: RouteId, next?: string): string {
  const address = webAddress(host.bases, routePath(route));
  if (next !== undefined) address.searchParams.set("next", next);
  return address.href;
}

export function releasedEntryAddress(
  route: RouteId,
  released: ReadonlySet<string>,
  next?: string,
) {
  if (isReleased(routes[route].surface, released))
    return entryAddress(route, next);
}

export function recoveryOffered(discovery: AccountDiscovery) {
  return (
    Boolean(discovery.capabilities.flow_modes.recovery) &&
    isReleased("recovery", releasedSurfaces(discovery))
  );
}

/** A hosted server makes no account whose password nobody can reset. */
export function emailSignUpOffered(discovery: AccountDiscovery) {
  return (
    discovery.capabilities.flow_modes.sign_up !== "hosted" ||
    recoveryOffered(discovery)
  );
}

/** A sign-up link whose account the person names, and gives a password, on the confirm page. */
export function hostedSignUpLink(
  kind: ConfirmationKind,
  discovery: AccountDiscovery,
) {
  return (
    kind === "sign_up" && discovery.capabilities.flow_modes.sign_up === "hosted"
  );
}

/** Whether the sign-up page has a way to draw: the email form, or without a setup link a provider. */
export function signUpDrawn(discovery: AccountDiscovery, setup: boolean) {
  return (
    emailSignUpOffered(discovery) ||
    (!setup && entryMethods(discovery).providers.length > 0)
  );
}

/** A hosted account store signs a person in by their email address alone. */
export function emailSignInOnly(discovery: AccountDiscovery) {
  return discovery.capabilities.flow_modes.session_token === "hosted";
}

export function entryMethods(discovery: AccountDiscovery) {
  const { sign_in_methods: methods } = discovery.capabilities;
  const released = releasedSurfaces(discovery);

  // TODO(#421): offer passkey sign-in once its browser ceremony is available.
  const offered: AccountMethods = {
    password: methods.password,
    emailLink: methods.email_link && isReleased("sign_in", released),
    passkey: false,
  };
  return {
    methods: offered,
    providers:
      isReleased("sign_in", released) && isReleased("social_sign_in", released)
        ? methods.oidc
        : [],
  };
}
