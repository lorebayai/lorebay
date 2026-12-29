import { host } from "@host";
import { cookies } from "next/headers";
import { accountDeletedCookie } from "../../server/address";
import { readReleasedSurfaces } from "../../server/discovery";
import { gate } from "../../server/gate";
import { continueAfterDeletionAction } from "../actions/account-deleted";
import { releasedEntryAddress } from "../auth/account-entry";
import {
  AuthLinkNotice,
  authPageMetadata,
  withAuthPageRetry,
} from "../auth/auth-page";
import { SignedOutLanguage } from "../auth/signed-out-language";
import { withAreas } from "../messages";
import { AccountDeletedClient } from "./account-deleted-client";

export const generateMetadata = authPageMetadata("account_deleted");

const Page = withAuthPageRetry(async function AccountDeletedPage() {
  const [access, released, store] = await Promise.all([
    gate("account_deleted"),
    readReleasedSurfaces(),
    cookies(),
  ]);
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  const signUpHref = releasedEntryAddress("sign_up", released);
  const completedAccountId = store.get(accountDeletedCookie)?.value;
  return (
    <SignedOutLanguage show={!access.viewer} variant="menu">
      <AccountDeletedClient
        webBase={host.bases.web}
        completedAccountId={completedAccountId || undefined}
        signUpHref={signUpHref}
        action={continueAfterDeletionAction}
      />
    </SignedOutLanguage>
  );
});

export default withAreas(["account"], Page);
