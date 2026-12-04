import { readDiscovery } from "../../server/discovery";
import { gate } from "../../server/gate";
import { forgotPasswordAction } from "../actions/forgot-password";
import { challengeNonce, entryAddress } from "../auth/account-entry";
import { returnPath } from "../auth/auth-action";
import { AuthLinkNotice, authRequest, singleQuery } from "../auth/auth-page";
import { ForgotPasswordClient } from "./forgot-password-client";

export { generateMetadata } from "../auth/auth-page";

export default async function ForgotPasswordPage() {
  const access = await gate("forgot_password");
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  const { url } = await authRequest();
  const supplied = singleQuery(url.searchParams, "next");
  const next = supplied === undefined ? undefined : returnPath(supplied);
  const { capabilities } = await readDiscovery();
  return (
    <ForgotPasswordClient
      action={forgotPasswordAction}
      entry={{ returnTo: next }}
      hosted={capabilities.flow_modes.recovery === "hosted"}
      signInHref={entryAddress("sign_in", next)}
      botCheck={capabilities.bot_check}
      nonce={capabilities.bot_check ? await challengeNonce() : undefined}
    />
  );
}
