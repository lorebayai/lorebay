import "@lorebay/ui/styles.css";

import { host } from "@host";
import { surfaceDark, surfaceLight } from "@lorebay/ui/tokens";
import type { Metadata, Viewport } from "next";
import { getLocale } from "next-intl/server";
import { connection } from "next/server";
import type { ReactNode } from "react";

import { getAppearance } from "../../api/accounts";
import { isReleased } from "../../capabilities";
import { readInboxDocumentRestriction } from "../../server/address";
import { call } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { readFrameTimeZone } from "../../server/frame";
import { getViewer } from "../../server/session";
import { AppNavigation } from "../../shell/navigation";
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
                ? call(getAppearance, {}).catch(() => null)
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
    >
      <body>
        <BaseMessages timeZone={timeZone}>
          <AppNavigation>{children}</AppNavigation>
        </BaseMessages>
      </body>
    </html>
  );
}
