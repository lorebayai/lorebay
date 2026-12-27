import { host } from "@host";
import { notFound, redirect } from "next/navigation";
import { getLocale, getTranslations } from "next-intl/server";
import { pageTitleMetadata } from "../page-metadata";

import { routePath } from "../../routes";
import { withPageQuery } from "../../routes/web-address";
import { requestAddress, webAddress } from "../../server/address";
import { readDiscovery } from "../../server/discovery";
import { frameAvailability } from "../../server/frame-counts";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { readPageRoutes } from "../../server/page-routes";
import { namespaceSettingsStart } from "../../server/settings";
import { SettingsReadFailure } from "../../shell/settings-section";
import { slotContext } from "../../slots";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import LinkNoticePage from "./link-notice";
import { NamespaceSettingsEntry } from "./namespace-settings-entry";
import { guardedRead } from "./read-guard";

export const generateMetadata = pageTitleMetadata("namespace_settings");

async function NamespaceSettingsPage() {
  const address = await requestAddress();
  const full = new URL(address, host.bases.web);
  const result = await guardedRead(address, async () => {
    const access = await gate("namespace_settings");
    if (access.kind === "notice") return { kind: "notice" } as const;
    const [namespace, discovery] = await Promise.all([
      pageNamespace(),
      readDiscovery(),
    ]);
    const locale = await getLocale();
    const { released, restrictedTo } = frameAvailability(
      discovery,
      namespace,
      locale,
    );
    const start = namespaceSettingsStart(
      { released, restrictedTo, pageRoutes: readPageRoutes() },
      namespace,
      host.slots.settingsNavItems?.(
        slotContext(discovery, namespace, null, locale),
      ) ?? [],
    );
    return { kind: "ready", namespace, start } as const;
  });
  if (result.kind === "failed") {
    const t = await getTranslations();
    return (
      <SettingsReadFailure
        detail={result.detail}
        retryHref={full.href}
        sectionTitle={t("web.spaces.namespace.settingsTitle")}
      />
    );
  }
  if (result.value.kind === "notice") return <LinkNoticePage />;

  const { namespace, start } = result.value;
  const personal = webAddress(host.bases, routePath("settings"));
  personal.searchParams.set("namespace", namespace.slug);
  const destination =
    start ?? (namespace.kind === "personal" ? personal.href : notFound());
  const href = withPageQuery(host.bases.web, destination, full.searchParams);
  if (namespace.kind === "personal") redirect(href);

  const t = await getTranslations();
  return (
    <>
      <DrawnNamespace id={namespace.id} address={address} />
      <NamespaceSettingsEntry
        start={href}
        title={t("web.spaces.namespace.namedSettingsTitle", {
          name: `\u2068${namespace.name}\u2069`,
        })}
      />
    </>
  );
}

export default withAreas(["spaces"], NamespaceSettingsPage);
