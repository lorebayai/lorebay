import "@lorebay/ui/styles.css";

import { host } from "@host";
import { surfaceDark, surfaceLight } from "@lorebay/ui/tokens";
import type { Metadata, Viewport } from "next";
import { getLocale } from "next-intl/server";
import { connection } from "next/server";
import type { ReactNode } from "react";

import { isReleased } from "../../capabilities";
import { readInboxDocumentRestriction } from "../../server/address";
import { readReleasedSurfaces } from "../../server/discovery";
import { readAppearance } from "../../server/appearance";
import { getConfig } from "../../server/config";
import { readFrameTimeZone } from "../../server/frame";
import { getViewer } from "../../server/session";
import { AppNavigation } from "../../shell/navigation";
import { WebSettingsProvider } from "../../shell/web-settings";
import { pickWebSettings } from "../../web-settings";
import { BaseMessages } from "../messages";

export function generateMetadata(): Metadata {
  return {
    title: {
      default: host.brand.name,
      template: `%s · ${host.brand.name}`,
    },
  };
}

export function generateViewport(): Viewport {
  return {
    viewportFit: "cover",
    themeColor: [
      { media: "(prefers-color-scheme: light)", color: surfaceLight },
      { media: "(prefers-color-scheme: dark)", color: surfaceDark },
    ],
  };
}

export default async function RootLayout({
  children,
}: {
  children: ReactNode;
}) {
  await connection();
  const webSettings = pickWebSettings(getConfig());
  const locale = await getLocale();
  const restriction = await readInboxDocumentRestriction();
  const [appearance, timeZone] =
    restriction === "scope-denied"
      ? []
      : await getViewer()
          .then(async (viewer) => {
            if (!viewer) return [];
            const released = await readReleasedSurfaces();
            return Promise.all([
              isReleased("appearance", released)
                ? readAppearance().catch(() => null)
                : null,
              readFrameTimeZone().catch(() => undefined),
            ]);
          })
          .catch(() => []);
  return (
    <html
      lang={locale}
      dir={new Intl.Locale(locale).getTextInfo().direction}
      data-theme={
        appearance?.theme === "device" ? undefined : appearance?.theme
      }
      data-motion={appearance?.motion === "less" ? "reduce" : undefined}
      data-text={appearance?.text === "larger" ? "larger" : undefined}
      data-underline-links={appearance?.underline_links ? "" : undefined}
      data-retry-first={String(webSettings.live.reconnectFirstMs)}
      data-retry-longest={String(webSettings.live.reconnectLongestMs)}
    >
      <body>
        <BaseMessages timeZone={timeZone}>
          <WebSettingsProvider value={webSettings}>
            <AppNavigation>{children}</AppNavigation>
          </WebSettingsProvider>
        </BaseMessages>
      </body>
    </html>
  );
}
