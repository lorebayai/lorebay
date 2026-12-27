import { notFound } from "next/navigation";

import { releasedSurfaces } from "../../capabilities";
import { readAccountDiscovery } from "../../server/discovery";
import { gate } from "../../server/gate";
import { forgotPasswordAction } from "../actions/forgot-password";
import {
  challengeDelivery,
  documentBotCheck,
  releasedEntryAddress,
} from "../auth/account-entry";
import { returnPath } from "../auth/auth-action";
import {
  AuthLinkNotice,
  authPageMetadata,
  authRequest,
  singleQuery,
  withAuthPageRetry,
} from "../auth/auth-page";
import { SignedOutLanguage } from "../auth/signed-out-language";
import { withAreas } from "../messages";
import { ForgotPasswordClient } from "./forgot-password-client";

export const generateMetadata = authPageMetadata("forgot_password");

const Page = withAuthPageRetry(async function ForgotPasswordPage() {
  const discovery = await readAccountDiscovery();
  const { capabilities } = discovery;
  // Ahead of the gate: without recovery this address is unknown, never "not on the web yet".
  if (!capabilities.flow_modes.recovery) notFound();
  const access = await gate("forgot_password");
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  const { url } = await authRequest();
  const supplied = singleQuery(url.searchParams, "next");
  const next = supplied === undefined ? undefined : returnPath(supplied);
  const botCheck = await documentBotCheck(capabilities.bot_check);
  return (
    <SignedOutLanguage show={!access.viewer}>
      <ForgotPasswordClient
        action={forgotPasswordAction.bind(null, next)}
        entry={{ returnTo: next }}
        signInHref={
          access.viewer
            ? undefined
            : releasedEntryAddress("sign_in", releasedSurfaces(discovery), next)
        }
        botCheck={botCheck}
        delivery={botCheck ? await challengeDelivery() : undefined}
      />
    </SignedOutLanguage>
  );
});

export default withAreas(["account"], Page);
