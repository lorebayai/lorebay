import { host } from "@host";
import { notFound } from "next/navigation";
import { getLocale, getTranslations } from "next-intl/server";

import { readDiscovery } from "../../server/discovery";
import { gate } from "../../server/gate";
import { validation } from "../../views/account/accounts/sign-up/account-validation";
import { ExpiredEmailLinkView } from "../../views/account/accounts/sign-up/email-link-view";
import { newPasswordAction } from "../actions/new-password";
import { entryAddress } from "../auth/account-entry";
import { readCookies } from "../auth/auth-action";
import {
  AuthLinkNotice,
  authPageMetadata,
  withAuthPageRetry,
} from "../auth/auth-page";
import { SignedOutLanguage } from "../auth/signed-out-language";
import { withAreas } from "../messages";
import { NewPasswordClient } from "./new-password-client";

export const generateMetadata = authPageMetadata("new_password");

const Page = withAuthPageRetry(async function NewPasswordPage() {
  const access = await gate("new_password");
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  const mode = (await readDiscovery()).capabilities.flow_modes.recovery;
  if (!mode) notFound();
  const forgotPasswordHref = entryAddress("forgot_password");
  if (!(await host.auth.readRecoveryReference(await readCookies())))
    return <ExpiredEmailLinkView href={forgotPasswordHref} />;
  const passwordRule =
    mode === "run"
      ? (await getTranslations())(validation.passwordRule)
      : host.passwordRule?.(await getLocale()).sentence;
  return (
    <SignedOutLanguage show={!access.viewer}>
      <NewPasswordClient
        action={newPasswordAction}
        passwordRule={passwordRule}
        recovery={{
          forgotPasswordHref,
          newerEmail: mode === "hosted",
          webBase: host.bases.web,
        }}
      />
    </SignedOutLanguage>
  );
});

export default withAreas(["account"], Page);
