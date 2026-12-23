import { notFound } from "next/navigation";

import { readDiscovery } from "../../server/discovery";
import { gate } from "../../server/gate";
import { passwordRule } from "../../views/account/accounts/sign-up/account-validation";
import { newPasswordAction } from "../actions/new-password";
import { AuthLinkNotice, withAuthPageRetry } from "../auth/auth-page";
import { withAreas } from "../messages";
import { NewPasswordClient } from "./new-password-client";

export { generateMetadata } from "../auth/auth-page";

const Page = withAuthPageRetry(async function NewPasswordPage() {
  const access = await gate("new_password");
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  if ((await readDiscovery()).capabilities.flow_modes.recovery !== "run")
    notFound();
  return (
    <NewPasswordClient action={newPasswordAction} passwordRule={passwordRule} />
  );
});

export default withAreas(["account"], Page);
