import { host } from "@host";
import { getLocale } from "next-intl/server";

import { webMessages } from "../../../messages";
import { requestAddress } from "../../server/address";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { requireViewer } from "../../server/session";
import { readTokensPage } from "../../server/settings-tokens";
import { SettingsReadFailure } from "../../shell/settings-section";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import { pageTitleMetadata } from "../page-metadata";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";
import { SettingsTokensClient } from "./settings-tokens-client";

export const generateMetadata = pageTitleMetadata("settings_tokens");

async function SettingsTokensPage() {
  const address = await requestAddress();
  const result = await guardedRead(address, async () => {
    const access = await gate("settings_tokens");
    if (access.kind === "notice") return { kind: "notice" as const };
    const viewer = await requireViewer(address);
    const [namespace, data] = await Promise.all([
      pageNamespace(),
      readTokensPage(),
    ]);
    return {
      kind: "open" as const,
      viewerId: viewer.userId,
      namespaceId: namespace.id,
      data,
    };
  });

  const locale = await getLocale();
  const title = webMessages(locale).shell.pageNames.settings_tokens;
  if (result.kind === "failed") {
    return (
      <SettingsReadFailure
        detail={result.detail}
        retryHref={new URL(address, host.bases.web).href}
        sectionTitle={title}
      />
    );
  }
  if (result.value.kind === "notice") {
    return <LinkNoticePage />;
  }

  const { viewerId, namespaceId, data } = result.value;
  return (
    <>
      <DrawnNamespace id={namespaceId} address={address} />
      <SettingsTokensClient
        key={viewerId}
        viewerId={viewerId}
        title={title}
        data={data}
      />
    </>
  );
}

export default withAreas(["account"], SettingsTokensPage);
