import { host } from "@host";
import { getTranslations } from "next-intl/server";
import { Suspense } from "react";
import { pageTitleMetadata } from "../page-metadata";

import { getOpenApi } from "../../api/openapi";
import { isReleased } from "../../capabilities";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { projectOpenApiDocument } from "../../shell/api-reference/api-reference-projection";
import { ApiReferenceView } from "../../shell/api-reference/api-reference-view";
import { LinkNoticeView } from "../../shell/link-notice/link-notice-view";
import { withAreas } from "../messages";
import { noticeWayBack } from "./notice-namespace";

export const generateMetadata = pageTitleMetadata("api_reference");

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
        : t("web.apiReference.view.errorDetail");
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

async function ApiReferencePage() {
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

export default withAreas(["apiReference"], ApiReferencePage);
