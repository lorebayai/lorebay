import { host } from "@host";
import type { Metadata } from "next";

import { requestAddress } from "../../server/address";
import type { GateAnswer } from "../../server/gate";
import { StripCode } from "./auth-forms";
import { LinkNoticeView } from "../../shell/link-notice/link-notice-view";

export function generateMetadata(): Metadata {
  return { referrer: "strict-origin" };
}

export async function authRequest() {
  const path = await requestAddress();
  return { path, url: new URL(path, host.bases.web) };
}

export function singleQuery(query: URLSearchParams, name: string) {
  const values = query.getAll(name);
  return values.length === 1 ? values[0] : undefined;
}

export function AuthLinkNotice({
  access,
}: {
  access: Extract<GateAnswer, { kind: "notice" }>;
}) {
  const address = new URL(access.address, host.bases.web);
  address.searchParams.delete("code");
  return (
    <>
      <StripCode />
      <LinkNoticeView address={address.href} frame="standalone" />
    </>
  );
}
