import "@lorebay/ui/styles.css";

import { host } from "@host";
import { surfaceDark, surfaceLight } from "@lorebay/ui/tokens";
import type { Metadata, Viewport } from "next";
import { connection } from "next/server";
import type { ReactNode } from "react";

import { getAppearance } from "../../api/accounts";
import { call } from "../../server/caller";
import { getViewer } from "../../server/session";
import { AppNavigation } from "../../shell/navigation";

export function generateMetadata(): Metadata {
  return { title: host.brand.name };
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
  const appearance = await getViewer()
    .then((viewer) => viewer && call(getAppearance, {}))
    .catch(() => null);
  return (
    <html
      lang="en"
      data-theme={
        appearance?.theme === "device" ? undefined : appearance?.theme
      }
      data-motion={appearance?.motion === "less" ? "reduce" : undefined}
      data-text={appearance?.text === "larger" ? "larger" : undefined}
      data-underline-links={appearance?.underline_links ? "" : undefined}
    >
      <body>
        <AppNavigation>{children}</AppNavigation>
      </body>
    </html>
  );
}
