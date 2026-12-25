import { host } from "@host";
import { gate } from "../../server/gate";
import { continueAfterDeletionAction } from "../actions/account-deleted";
import { AuthLinkNotice, withAuthPageRetry } from "../auth/auth-page";
import { withAreas } from "../messages";
import { AccountDeletedClient } from "./account-deleted-client";

import { authPageMetadata } from "../auth/auth-page";

export const generateMetadata = authPageMetadata(
  "web.shell.pageNames.account_deleted",
);

const Page = withAuthPageRetry(async function AccountDeletedPage() {
  const access = await gate("account_deleted");
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  return (
    <AccountDeletedClient
      webBase={host.bases.web}
      action={continueAfterDeletionAction}
    />
  );
});

export default withAreas(["account"], Page);
