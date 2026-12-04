import { gate } from "../../server/gate";
import { continueAfterDeletionAction } from "../actions/account-deleted";
import { AuthLinkNotice } from "../auth/auth-page";
import { AccountDeletedClient } from "./account-deleted-client";

export { generateMetadata } from "../auth/auth-page";

export default async function AccountDeletedPage() {
  const access = await gate("account_deleted");
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  return <AccountDeletedClient action={continueAfterDeletionAction} />;
}
