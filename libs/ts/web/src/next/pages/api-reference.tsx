import { host } from "@host";
import type { Metadata } from "next";
import { getTranslations } from "next-intl/server";
import { Suspense } from "react";

export async function generateMetadata(): Promise<Metadata> {
  const t = await getTranslations();
  return { title: t("web.shell.pageNames.api_reference") };
}

import { getOpenApi } from "../../api/openapi";
import { isReleased } from "../../capabilities";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { projectOpenApiDocument } from "../../shell/api-reference/api-reference-projection";
import { ApiReferenceView } from "../../shell/api-reference/api-reference-view";
import { LinkNoticeView } from "../../shell/link-notice/link-notice-view";
import { noticeWayBack } from "./notice-namespace";

async function ApiReferenceContent({
  fullHref,
  backHref,
}: {
  fullHref: string;
  backHref: string;
}) {
  let document;
  try {
    document = projectOpenApiDocument(await call(getOpenApi, {}));
  } catch (error) {
    if (
      error instanceof WebApiError &&
      error.code === "server.feature_unsupported"
    ) {
      return (
        <LinkNoticeView
          address={fullHref}
          frame="standalone"
          back={noticeWayBack()}
        />
      );
    }
    const t = await getTranslations();
    const detail =
      error instanceof WebApiError && error.detail
        ? error.detail
        : t("web.shell.apiReference.errorDetail");
    return (
      <ApiReferenceView
        state="error"
        apiBase={host.bases.api}
        backHref={backHref}
        detail={detail}
        retryHref={fullHref}
      />
    );
  }

  return (
    <ApiReferenceView
      state="ready"
      document={document}
      apiBase={host.bases.api}
      backHref={backHref}
    />
  );
}

export default async function ApiReferencePage() {
  const [address, released] = await Promise.all([
    requestAddress(),
    readReleasedSurfaces(),
  ]);
  const full = new URL(address, host.bases.web);
  const backHref = noticeWayBack().href;
  if (!isReleased("api_reference", released)) {
    return (
      <LinkNoticeView
        address={full.href}
        frame="standalone"
        back={noticeWayBack()}
      />
    );
  }

  return (
    <Suspense
      fallback={
        <ApiReferenceView
          state="loading"
          apiBase={host.bases.api}
          backHref={backHref}
        />
      }
    >
      <ApiReferenceContent fullHref={full.href} backHref={backHref} />
    </Suspense>
  );
}
