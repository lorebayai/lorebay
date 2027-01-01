import { host } from "@host";
import { notFound } from "next/navigation";
import { getLocale, getTranslations } from "next-intl/server";

import { getProfile } from "../../api/accounts";
import { isReleased, releasedSurfaces } from "../../capabilities";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import { gate } from "../../server/gate";
import { requireViewer } from "../../server/session";
import { validation } from "../../views/account/accounts/sign-up/account-validation";
import { newPasswordAction } from "../actions/new-password";
import { entryAddress, releasedEntryAddress } from "../auth/account-entry";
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
  const discovery = await readDiscovery();
  const mode = discovery.capabilities.flow_modes.recovery;
  if (!mode) notFound();
  const released = releasedSurfaces(discovery);
  const signInHref = releasedEntryAddress("sign_in", released);
  const passwordRule =
    mode === "run"
      ? (await getTranslations())(validation.passwordRule)
      : host.passwordRule?.(await getLocale()).sentence;
  const expired = !(await host.auth.readRecoveryReference(await readCookies()));
  const { userId } = await requireViewer(await requestAddress());
  const accountEmail =
    !expired && isReleased("profile", released)
      ? await call(getProfile, {})
          .then((profile) => profile.email ?? undefined)
          .catch((error: unknown) => {
            if (error instanceof WebApiError) return undefined;
            throw error;
          })
      : undefined;
  return (
    <SignedOutLanguage show={!access.viewer}>
      <NewPasswordClient
        action={newPasswordAction.bind(null, userId)}
        passwordRule={passwordRule}
        signInHref={signInHref}
        accountEmail={accountEmail}
        recovery={{
          forgotPasswordHref: entryAddress("forgot_password"),
          newerEmail: mode === "hosted",
          webBase: host.bases.web,
          expired,
        }}
      />
    </SignedOutLanguage>
  );
});

export default withAreas(["account"], Page);
