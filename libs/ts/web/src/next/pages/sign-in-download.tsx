import { redirect } from "next/navigation";

import { routePath } from "../../routes";
import { gate } from "../../server/gate";
import {
  isDownloadAddress,
  returnAddress,
  signInAddress,
} from "../auth/auth-action";
import { DownloadStarted } from "../auth/auth-forms";
import {
  AuthLinkNotice,
  authPageMetadata,
  authRequest,
  singleQuery,
  withAuthPageRetry,
} from "../auth/auth-page";
import { withAreas } from "../messages";

export const generateMetadata = authPageMetadata("sign_in_download");

const Page = withAuthPageRetry(async function SignInDownloadPage() {
  const access = await gate("sign_in_download");
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  const { url } = await authRequest();
  const target = returnAddress(singleQuery(url.searchParams, "next"));
  const download = isDownloadAddress(target);
  if (!access.viewer) {
    redirect(
      signInAddress(download ? target.pathname + target.search : undefined)
        .href,
    );
  }
  if (!download) redirect(target.href);
  const onward = returnAddress(routePath("start"));
  // Continue stays in the namespace of the tab that asked for the download.
  const shown =
    target.searchParams.get("shown") ?? target.searchParams.get("namespace");
  if (shown) onward.searchParams.set("namespace", shown);
  return <DownloadStarted href={target.href} continueHref={onward.href} />;
});

export default withAreas(["account"], Page);
