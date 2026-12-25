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
import { withAreas } from "../messages";
import { SignInUsernameClient } from "./sign-in-username-client";

import { authPageMetadata } from "../auth/auth-page";

export const generateMetadata = authPageMetadata(
  "web.shell.pageNames.sign_in_username",
);

const Page = withAuthPageRetry(async function SignInUsernamePage() {
  const access = await gate("sign_in_username");
  const { path, url } = await authRequest();
  const supplied = singleQuery(url.searchParams, "next");
  const next = returnPath(supplied);
  if (access.kind === "notice") {
    // A sign-in on its way to `next` must not stop on a page the server lacks.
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
      reader={access.viewer?.userId}
      returnPath={path}
      action={acceptUsernameAction.bind(null, next)}
    />
  );
});

export default withAreas(["account"], Page);
