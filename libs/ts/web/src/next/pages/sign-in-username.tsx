import { host } from "@host";

import { getProfile } from "../../api/accounts";
import { call, WebApiError } from "../../server/caller";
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
  const { path, url } = await authRequest();
  const supplied = singleQuery(url.searchParams, "next");
  const next = returnPath(supplied);
  if (access.kind === "notice") {
    // Every sign-in comes through here, so a server without this page must not stop one.
    if (supplied !== undefined) redirectAfterAuth(next);
    return <AuthLinkNotice access={access} />;
  }
  const profile = await call(getProfile, {}).catch((error: unknown) => {
    endSessionOnRefusal(error, path);
    if (error instanceof WebApiError) return undefined;
    throw error;
  });
  // An unreadable profile must not stop a sign-in either.
  if (!profile || profile.username_confirmed) redirectAfterAuth(next);
  // The server numbers `person` where it could make no username, and the person types one.
  const unnamed =
    /^person(-\d+)?$/u.test(profile.username) &&
    (profile.name === profile.username ||
      !/[a-z0-9]/iu.test(profile.name.normalize("NFKD")));
  return (
    <SignInUsernameClient
      suggestion={unnamed ? "" : profile.username}
      webBase={host.bases.web}
      action={acceptUsernameAction.bind(null, next)}
    />
  );
});
