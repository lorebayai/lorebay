import { host } from "@host";
import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import { isReleased } from "../../capabilities";
import { routePath } from "../../routes";
import { makeDeletedProof } from "../../server/account-deleted-proof";
import {
  accountDeletedCookie,
  accountDeletedOtherCookie,
  webAddress,
} from "../../server/address";
import { readReleasedSurfaces } from "../../server/discovery";
import { gate, isDeletedSignIn } from "../../server/gate";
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
  if (viewer) {
    if (!(await isDeletedSignIn())) {
      redirect(webAddress(host.bases, routePath("start")).href);
    }
    const session = Object.fromEntries(
      store.getAll().map(({ name, value }) => [name, value]),
    );
    const deletedProof = makeDeletedProof(viewer.userId, session);
    return (
      <AccountDeletedClient
        webBase={host.bases.web}
        expectedViewerId={viewer.userId}
        deletedProof={deletedProof}
        signUpHref={signUpHref}
        action={continueAfterDeletionAction}
      />
    );
  }
  const completedAccountId = store.get(accountDeletedCookie)?.value;
  if (completedAccountId) {
    return (
      <AccountDeletedClient
        webBase={host.bases.web}
        completedAccountId={completedAccountId}
        signUpHref={signUpHref}
        action={continueAfterDeletionAction}
      />
    );
  }
  if (!store.has(accountDeletedOtherCookie)) {
    redirect(webAddress(host.bases, routePath("start")).href);
  }
  return (
    <AccountDeletedClient
      webBase={host.bases.web}
      signUpHref={signUpHref}
      action={continueAfterDeletionAction}
    />
  );
});

export default withAreas(["account"], Page);
