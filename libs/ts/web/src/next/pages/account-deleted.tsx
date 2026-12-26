import { host } from "@host";
import { cookies } from "next/headers";
import { isReleased } from "../../capabilities";
import { routePath } from "../../routes";
import { readReleasedSurfaces } from "../../server/discovery";
import { gate } from "../../server/gate";
import { getViewer } from "../../server/session";
import { continueAfterDeletionAction } from "../actions/account-deleted";
import {
  AuthLinkNotice,
  authPageMetadata,
  withAuthPageRetry,
} from "../auth/auth-page";
import { withAreas } from "../messages";
import { AccountDeletedClient } from "./account-deleted-client";

export const generateMetadata = authPageMetadata("account_deleted");

const Page = withAuthPageRetry(async function AccountDeletedPage() {
  const [access, released, store, viewer] = await Promise.all([
    gate("account_deleted"),
    readReleasedSurfaces(),
    cookies(),
    getViewer(),
  ]);
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  const signUpHref = isReleased("sign_up", released)
    ? routePath("sign_up")
    : undefined;
  const completedAccountId = store.get("lorebay-account-deleted-done")?.value;
  return (
    <AccountDeletedClient
      webBase={host.bases.web}
      completedAccountId={completedAccountId || undefined}
      expectedViewerId={viewer?.userId}
      signUpHref={signUpHref}
      action={continueAfterDeletionAction}
    />
  );
});

export default withAreas(["account"], Page);
