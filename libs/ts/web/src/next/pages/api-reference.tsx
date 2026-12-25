import { host } from "@host";
import { getTranslations } from "next-intl/server";

import { getOpenApi } from "../../api/openapi";
import { isReleased } from "../../capabilities";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { ApiReferenceView } from "../../shell/api-reference/api-reference-view";
import { LinkNoticeView } from "../../shell/link-notice/link-notice-view";
import { projectOpenApiDocument } from "./api-reference-projection";
import { noticeWayBack } from "./notice-namespace";

export default async function ApiReferencePage() {
  const [address, released] = await Promise.all([
    requestAddress(),
    readReleasedSurfaces(),
  ]);
  const full = new URL(address, host.bases.web);
  if (!isReleased("api_reference", released)) {
    return (
      <LinkNoticeView
        address={full.href}
        frame="standalone"
        back={noticeWayBack()}
      />
    );
  }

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
          address={full.href}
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
        backHref={noticeWayBack().href}
        detail={detail}
        retryHref={full.href}
      />
    );
  }

  return (
    <ApiReferenceView
      state="ready"
      document={document}
      apiBase={host.bases.api}
      backHref={noticeWayBack().href}
    />
  );
}
