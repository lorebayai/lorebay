import { host } from "@host";
import { headers } from "next/headers";

import { releasedSurfaces, type Discovery } from "../../api/discovery";
import { isReleased } from "../../release";
import { routePath, type RouteId } from "../../routes";
import { webAddress } from "../../server/address";
import { type AccountMethods } from "../../views/account/accounts/sign-up/account-parts";

export async function challengeNonce() {
  return (await headers()).get("x-nonce") ?? undefined;
}

export function entryAddress(route: RouteId, next?: string): string {
  const address = webAddress(host.bases, routePath(route));
  if (next !== undefined) address.searchParams.set("next", next);
  return address.href;
}

export function entryMethods(discovery: Discovery) {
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
    providers: isReleased("social_sign_in", released) ? methods.oidc : [],
  };
}
