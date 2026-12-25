import { host } from "@host";
import type { Metadata } from "next";
import type { ReactElement } from "react";

import { requestAddress } from "../../server/address";
import { WebApiError } from "../../server/caller";
import type { GateAnswer } from "../../server/gate";
import {
  AccountStoreUnreachable,
  endSessionOnRefusal,
} from "../../server/session";
import { noticeWayBack } from "../pages/notice-namespace";
import { StripCode } from "./auth-forms";
import { LinkNoticeView } from "../../shell/link-notice/link-notice-view";
import { AddressStateView } from "../../shell/not-found/address-state-view";

export function generateMetadata(): Metadata {
  return { referrer: "strict-origin" };
}

import type { PageNameKey } from "../page-metadata";

export function authPageMetadata(
  key: `web.shell.pageNames.${PageNameKey}`,
): () => Promise<Metadata> {
  return async () => {
    const { getTranslations } = await import("next-intl/server");
    const t = await getTranslations();
    return { title: t(key), referrer: "strict-origin" };
  };
}

export function withAuthPageRetry<Args extends unknown[]>(
  render: (...args: Args) => Promise<ReactElement>,
) {
  return async (...args: Args) => {
    try {
      return await render(...args);
    } catch (error) {
      if (
        !(error instanceof AccountStoreUnreachable) &&
        !(error instanceof WebApiError)
      )
        throw error;
      const { path, url } = await authRequest();
      endSessionOnRefusal(error, path);
      if (
        error instanceof WebApiError &&
        error.kind === "problem" &&
        error.status < 500
      )
        throw error;
      return (
        <>
          <StripCode />
          <AddressStateView
            state="error"
            outside="standalone"
            retryHref={url.href}
          />
        </>
      );
    }
  };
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
  access: Pick<Extract<GateAnswer, { kind: "notice" }>, "address">;
}) {
  const address = new URL(access.address, host.bases.web);
  address.searchParams.delete("code");
  address.searchParams.delete("email");
  return (
    <>
      <StripCode />
      <LinkNoticeView
        address={address.href}
        frame="standalone"
        back={noticeWayBack()}
      />
    </>
  );
}
