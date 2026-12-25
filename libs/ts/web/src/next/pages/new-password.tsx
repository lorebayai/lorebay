import { host } from "@host";
import { notFound } from "next/navigation";

import { readDiscovery } from "../../server/discovery";
import { gate } from "../../server/gate";
import { passwordRule } from "../../views/account/accounts/sign-up/account-validation";
import { newPasswordAction } from "../actions/new-password";
import { entryAddress } from "../auth/account-entry";
import { AuthLinkNotice, withAuthPageRetry } from "../auth/auth-page";
import { withAreas } from "../messages";
import { NewPasswordClient } from "./new-password-client";

import { authPageMetadata } from "../auth/auth-page";

export const generateMetadata = authPageMetadata(
  "web.shell.pageNames.new_password",
);

const Page = withAuthPageRetry(async function NewPasswordPage() {
  const access = await gate("new_password");
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  const mode = (await readDiscovery()).capabilities.flow_modes.recovery;
  if (!mode) notFound();
  return (
    <NewPasswordClient
      action={newPasswordAction}
      passwordRule={mode === "run" ? passwordRule : host.passwordRule?.sentence}
      recovery={{
        forgotPasswordHref: entryAddress("forgot_password"),
        newerEmail: mode === "hosted",
        webBase: host.bases.web,
      }}
    />
  );
});

export default withAreas(["account"], Page);
