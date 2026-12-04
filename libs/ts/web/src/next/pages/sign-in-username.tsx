import { host } from "@host";

import { getProfile } from "../../api/accounts";
import { call } from "../../server/caller";
import { gate } from "../../server/gate";
import { endSessionOnRefusal } from "../../server/session";
import { acceptUsernameAction } from "../actions/sign-in-username";
import { redirectAfterAuth, returnPath } from "../auth/auth-action";
import {
  AuthLinkNotice,
  authRequest,
  singleQuery,
  withAuthPageRetry,
} from "../auth/auth-page";
import { SignInUsernameClient } from "./sign-in-username-client";

export { generateMetadata } from "../auth/auth-page";

export default withAuthPageRetry(async function SignInUsernamePage() {
  const access = await gate("sign_in_username");
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  const { path, url } = await authRequest();
  const next = returnPath(singleQuery(url.searchParams, "next"));
  const profile = await call(getProfile, {}).catch((error: unknown) => {
    endSessionOnRefusal(error, path);
    throw error;
  });
  if (profile.username_confirmed) redirectAfterAuth(next);
  return (
    <SignInUsernameClient
      suggestion={profile.username}
      webBase={host.bases.web}
      action={acceptUsernameAction.bind(null, next)}
    />
  );
});
