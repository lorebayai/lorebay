import { host } from "@host";
import { notFound } from "next/navigation";

import { routePath } from "../../routes";
import { decodePath } from "../../routes/web-address";
import { requestAddress, webAddress } from "../../server/address";
import { redirectWithPageQuery } from "../../server/page-routes";
import { gate } from "../../server/gate";
import LinkNoticePage from "./link-notice";

export default async function GoalCheckFilePage({
  params,
}: {
  params: Promise<{
    namespace: string;
    space: string;
    key: string;
    check: string;
    name: string[];
  }>;
}) {
  const address = await requestAddress();
  const access = await gate("file");
  if (access.kind === "notice") return <LinkNoticePage />;
  const { namespace, space, key, check, name } = await params;
  const path = decodePath(["goals", key, "checks", check, "files", ...name]);
  if (!path) notFound();
  // The file page reads this address and leads on to the file's ID.
  const target = routePath("file", { namespace, space, path: path.join("/") });
  redirectWithPageQuery(
    host.bases.web,
    webAddress(host.bases, target).href,
    new URL(address, host.bases.web).searchParams,
  );
}
