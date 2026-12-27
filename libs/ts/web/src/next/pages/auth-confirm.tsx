import { host } from "@host";
import { getLocale } from "next-intl/server";

import { releasedSurfaces, signUpOffered } from "../../capabilities";
import { readAccountDiscovery, readDiscovery } from "../../server/discovery";
import { gateConfirmation } from "../../server/gate";
import { slotContext } from "../../slots";
import { emailInput } from "../../views/account/accounts/sign-up/account-validation";
import { confirmAuthAction } from "../actions/auth-confirm";
import { recoveryLinkAction } from "../actions/new-password";
import {
  emailSignUpOffered,
  entryAddress,
  hostedSignUpLink,
  recoveryOffered,
  releasedEntryAddress,
} from "../auth/account-entry";
import { confirmationKind, opaqueCode } from "../auth/auth-action";
import {
  AuthLinkNotice,
  authPageMetadata,
  authRequest,
  singleQuery,
  withAuthPageRetry,
} from "../auth/auth-page";
import { SignedOutLanguage } from "../auth/signed-out-language";
import { withAreas } from "../messages";
import { AuthConfirmClient, InvalidAuthLink } from "./auth-confirm-client";
import { NewPasswordClient } from "./new-password-client";

export const generateMetadata = authPageMetadata("auth_confirm");

const Page = withAuthPageRetry(async function AuthConfirmPage() {
  const { url } = await authRequest();
  const code = opaqueCode.safeParse(singleQuery(url.searchParams, "code"));
  const kind = confirmationKind.safeParse(
    singleQuery(url.searchParams, "kind"),
  );
  const access = await gateConfirmation(kind.success ? kind.data : undefined);
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  const showLanguage = !access.viewer;
  if (!code.success || !kind.success)
    return (
      <SignedOutLanguage show={showLanguage}>
        <InvalidAuthLink />
      </SignedOutLanguage>
    );
  const discovery = await readAccountDiscovery();
  const released = releasedSurfaces(discovery);
  const link = { code: code.data, kind: kind.data };
  const forgotPassword = recoveryOffered(discovery)
    ? releasedEntryAddress("forgot_password", released)
    : undefined;
  // A hosted reset is one form, and saving it uses the link.
  if (
    kind.data === "recovery" &&
    discovery.capabilities.flow_modes.recovery === "hosted"
  ) {
    const locale = await getLocale();
    return (
      <SignedOutLanguage show={showLanguage} holdsCode>
        <NewPasswordClient
          action={recoveryLinkAction.bind(null, code.data)}
          passwordRule={host.passwordRule?.(locale).sentence}
          recovery={{
            forgotPasswordHref: entryAddress("forgot_password"),
            newerEmail: true,
            webBase: host.bases.web,
            replacesSession: true,
          }}
        />
      </SignedOutLanguage>
    );
  }
  if (!hostedSignUpLink(kind.data, discovery))
    return (
      <SignedOutLanguage show={showLanguage} holdsCode>
        <AuthConfirmClient
          action={confirmAuthAction.bind(null, link)}
          kind={kind.data}
          newLinkHref={
            kind.data === "recovery"
              ? forgotPassword
              : releasedEntryAddress("sign_in", released)
          }
        />
      </SignedOutLanguage>
    );
  const email = emailInput.safeParse(singleQuery(url.searchParams, "email"));
  if (!email.success)
    return (
      <SignedOutLanguage show={showLanguage}>
        <InvalidAuthLink />
      </SignedOutLanguage>
    );
  const signUpAgain =
    signUpOffered(discovery, false) && emailSignUpOffered(discovery)
      ? releasedEntryAddress("sign_up", released)
      : undefined;
  const locale = await getLocale();
  return (
    <SignedOutLanguage show={showLanguage} holdsCode>
      <AuthConfirmClient
        action={confirmAuthAction.bind(null, { ...link, email: email.data })}
        kind={kind.data}
        newLinkHref={signUpAgain}
        newAccount={{
          email: email.data,
          notice: host.slots.newAccountNotice?.(
            slotContext(await readDiscovery(), null, null, locale),
          ),
          rule: host.passwordRule?.(locale).sentence,
          continueHref: entryAddress("start"),
          signInHref: releasedEntryAddress("sign_in", released),
          forgotPasswordHref: forgotPassword,
          inviteOnly: discovery.capabilities.sign_up === "invite_only",
        }}
      />
    </SignedOutLanguage>
  );
});

export default withAreas(["account"], Page);
