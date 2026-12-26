import { host } from "@host";
import { isReleased } from "../../capabilities";
import { routePath } from "../../routes";
import { readReleasedSurfaces } from "../../server/discovery";
import { gate } from "../../server/gate";
import { continueAfterDeletionAction } from "../actions/account-deleted";
import {
  AuthLinkNotice,
  authPageMetadata,
  withAuthPageRetry,
} from "../auth/auth-page";
import { withAreas } from "../messages";
import { AccountDeletedClient } from "./account-deleted-client";

export const generateMetadata = authPageMetadata("account_deleted");

const Page = withAuthPageRetry(async function AccountDeletedPage({
  searchParams,
}: {
  searchParams?: Promise<{ done?: string | string[] }>;
}) {
  const [access, released, params] = await Promise.all([
    gate("account_deleted"),
    readReleasedSurfaces(),
    searchParams ?? Promise.resolve({ done: undefined }),
  ]);
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  const signUpHref = isReleased("sign_up", released)
    ? routePath("sign_up")
    : undefined;
  const done =
    params.done === "1" ||
    (Array.isArray(params.done) && params.done.includes("1"));
  return (
    <AccountDeletedClient
      webBase={host.bases.web}
      initialDone={done}
      signUpHref={signUpHref}
      action={continueAfterDeletionAction}
    />
  );
});

export default withAreas(["account"], Page);
