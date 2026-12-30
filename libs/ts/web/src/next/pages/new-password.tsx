import { host } from "@host";
import { notFound } from "next/navigation";
import { getLocale, getTranslations } from "next-intl/server";

import { releasedSurfaces } from "../../capabilities";
import { readDiscovery } from "../../server/discovery";
import { gate } from "../../server/gate";
import { validation } from "../../views/account/accounts/sign-up/account-validation";
import { newPasswordAction } from "../actions/new-password";
import { entryAddress, releasedEntryAddress } from "../auth/account-entry";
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
  const discovery = await readDiscovery();
  const mode = discovery.capabilities.flow_modes.recovery;
  if (!mode) notFound();
  const signInHref = releasedEntryAddress(
    "sign_in",
    releasedSurfaces(discovery),
  );
  const passwordRule =
    mode === "run"
      ? (await getTranslations())(validation.passwordRule)
      : host.passwordRule?.(await getLocale()).sentence;
  return (
    <SignedOutLanguage show={!access.viewer}>
      <NewPasswordClient
        action={newPasswordAction}
        passwordRule={passwordRule}
        signInHref={signInHref}
        recovery={{
          forgotPasswordHref: entryAddress("forgot_password"),
          newerEmail: mode === "hosted",
          webBase: host.bases.web,
        }}
      />
    </SignedOutLanguage>
  );
});

export default withAreas(["account"], Page);
