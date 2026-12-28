import { host } from "@host";
import { notFound } from "next/navigation";
import { getLocale, getTranslations } from "next-intl/server";

import { readDiscovery } from "../../server/discovery";
import { gate } from "../../server/gate";
import { requireViewer } from "../../server/session";
import { validation } from "../../views/account/accounts/sign-up/account-validation";
import { newPasswordAction } from "../actions/new-password";
import { entryAddress } from "../auth/account-entry";
import { readCookies } from "../auth/auth-action";
import {
  AuthLinkNotice,
  authPageMetadata,
  authRequest,
  withAuthPageRetry,
} from "../auth/auth-page";
import { withAreas } from "../messages";
import { NewPasswordClient } from "./new-password-client";
import { StandaloneNoticeClient } from "./standalone-notice-client";

export const generateMetadata = authPageMetadata("new_password");

const Page = withAuthPageRetry(async function NewPasswordPage() {
  const access = await gate("new_password");
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  const mode = (await readDiscovery()).capabilities.flow_modes.recovery;
  if (!mode) notFound();
  const { path } = await authRequest();
  const viewer = access.viewer ?? (await requireViewer(path));
  const forgotPasswordHref = entryAddress("forgot_password");
  const expired = !(await host.auth.readRecoveryReference(await readCookies()));
  const passwordRule =
    mode === "run"
      ? (await getTranslations())(validation.passwordRule)
      : host.passwordRule?.(await getLocale()).sentence;
  return (
    <StandaloneNoticeClient
      key={viewer.userId}
      webBase={host.bases.web}
      reader={viewer.userId}
      returnPath={path}
    >
      <NewPasswordClient
        action={newPasswordAction.bind(null, viewer.userId)}
        passwordRule={passwordRule}
        recovery={{
          forgotPasswordHref,
          newerEmail: mode === "hosted",
          webBase: host.bases.web,
          expired,
        }}
      />
    </StandaloneNoticeClient>
  );
});

export default withAreas(["account"], Page);
