import { readReleasedSurfaces } from "../../server/discovery";
import { gateConfirmation } from "../../server/gate";
import { confirmAuthAction } from "../actions/auth-confirm";
import { releasedEntryAddress } from "../auth/account-entry";
import { confirmationKind, opaqueCode } from "../auth/auth-action";
import {
  AuthLinkNotice,
  authRequest,
  singleQuery,
  withAuthPageRetry,
} from "../auth/auth-page";
import { withAreas } from "../messages";
import { AuthConfirmClient, InvalidAuthLink } from "./auth-confirm-client";

export { generateMetadata } from "../auth/auth-page";

const Page = withAuthPageRetry(async function AuthConfirmPage() {
  const { url } = await authRequest();
  const code = opaqueCode.safeParse(singleQuery(url.searchParams, "code"));
  const kind = confirmationKind.safeParse(
    singleQuery(url.searchParams, "kind"),
  );
  const access = await gateConfirmation(kind.success ? kind.data : undefined);
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  if (!code.success || !kind.success) return <InvalidAuthLink />;
  return (
    <AuthConfirmClient
      action={confirmAuthAction.bind(null, code.data, kind.data)}
      kind={kind.data}
      newLinkHref={releasedEntryAddress(
        kind.data === "recovery" ? "forgot_password" : "sign_in",
        await readReleasedSurfaces(),
      )}
    />
  );
});

export default withAreas(["account"], Page);
