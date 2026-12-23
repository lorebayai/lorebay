import { getLocale, getMessages } from "next-intl/server";
import type { ReactNode } from "react";

import { MessagesProvider } from "./messages-provider";

// Every page draws these, so every set of messages carries them.
const base = {
  web: ["shell"],
  ui: ["primitives", "patterns", "blocks", "brand", "shared"],
};

function pick(
  catalog: object,
  areas: readonly string[],
): Record<string, unknown> {
  return Object.fromEntries(
    Object.entries(catalog).filter(([area]) => areas.includes(area)),
  );
}

/** Sends the browser the messages of `areas`, or every message. */
export async function Messages({
  areas,
  children,
}: {
  areas?: readonly string[];
  children: ReactNode;
}) {
  const [locale, all] = await Promise.all([getLocale(), getMessages()]);
  return (
    <MessagesProvider
      locale={locale}
      areas={areas?.join(" ") ?? "*"}
      messages={
        areas
          ? {
              ...all,
              ui: pick(all.ui, [...base.ui, ...areas]),
              web: pick(all.web, [...base.web, ...areas]),
            }
          : all
      }
    >
      {children}
    </MessagesProvider>
  );
}
