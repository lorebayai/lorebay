import { host } from "@host";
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
