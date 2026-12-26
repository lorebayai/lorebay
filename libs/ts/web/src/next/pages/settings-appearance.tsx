import { host } from "@host";
import { getLocale } from "next-intl/server";
import { webMessages } from "../../../messages";
import { pageTitleMetadata } from "../page-metadata";

import { requestAddress } from "../../server/address";
import { readAppearance } from "../../server/appearance";
import { configuredLocales } from "../../server/configured-locales";
import { languageOptions } from "../../language-options";
import { newIdempotencyKey } from "../../shell/action-result";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { requireViewer } from "../../server/session";
import { SettingsReadFailure } from "../../shell/settings-section";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";
import { SettingsAppearanceClient } from "./settings-appearance-client";

export const generateMetadata = pageTitleMetadata("settings_appearance");

async function SettingsAppearancePage() {
  const address = await requestAddress();
  const result = await guardedRead(address, async () => {
    const access = await gate("settings_appearance");
    if (access.kind === "notice") return { kind: "notice" as const };
    const viewer = await requireViewer(address);
    const [appearance, namespace] = await Promise.all([
      readAppearance(),
      pageNamespace(),
    ]);
    return {
      kind: "open" as const,
      viewerId: viewer.userId,
      namespaceId: namespace.id,
      appearance,
    };
  });

  const title = webMessages(await getLocale()).shell.pageNames
    .settings_appearance;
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

  const { viewerId, namespaceId, appearance } = result.value;
  const offered = configuredLocales();
  const languages = offered.length > 1 ? languageOptions(offered) : undefined;

  return (
    <>
      <DrawnNamespace id={namespaceId} address={address} />
      <SettingsAppearanceClient
        key={viewerId}
        viewerId={viewerId}
        title={title}
        initialAppearance={appearance}
        languages={languages}
        languageKey={languages && newIdempotencyKey()}
      />
    </>
  );
}

export default withAreas(["account"], SettingsAppearancePage);
