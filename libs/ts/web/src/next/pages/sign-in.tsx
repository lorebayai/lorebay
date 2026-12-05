import { releasedSurfaces } from "../../api/discovery";
import { readAccountDiscovery } from "../../server/discovery";
import { gate } from "../../server/gate";
import { signInAction } from "../actions/sign-in";
import {
  challengeDelivery,
  documentBotCheck,
  entryMethods,
  releasedEntryAddress,
} from "../auth/account-entry";
import { returnPath } from "../auth/auth-action";
import {
  AuthLinkNotice,
  authRequest,
  singleQuery,
  withAuthPageRetry,
} from "../auth/auth-page";
import { SignInClient } from "./sign-in-client";

export { generateMetadata } from "../auth/auth-page";

export default withAuthPageRetry(async function SignInPage() {
  const access = await gate("sign_in");
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  const { url } = await authRequest();
  const discovery = await readAccountDiscovery();
  const supplied = singleQuery(url.searchParams, "next");
  const next = supplied === undefined ? undefined : returnPath(supplied);
  const { methods, providers } = entryMethods(discovery);
  const released = releasedSurfaces(discovery);
  const { sign_up: signUp, bot_check: config } = discovery.capabilities;
  const botCheck = await documentBotCheck(methods.password ? config : null);
  return (
    <SignInClient
      action={signInAction.bind(null, next)}
      entry={{ returnTo: next }}
      methods={methods}
      providers={providers}
      notice={singleQuery(url.searchParams, "notice")}
      botCheck={botCheck}
      delivery={botCheck ? await challengeDelivery() : undefined}
      signUpHref={
        signUp === "open" || signUp === "allowlist"
          ? releasedEntryAddress("sign_up", released, next)
          : undefined
      }
      recoveryHref={releasedEntryAddress("forgot_password", released, next)}
    />
  );
});
