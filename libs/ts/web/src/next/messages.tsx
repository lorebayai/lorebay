import { getLocale, getMessages } from "next-intl/server";
import type { ReactNode } from "react";

import { baseAreas } from "./base-areas";
import { AreaMessagesProvider, MessagesProvider } from "./messages-provider";

/** A catalog area of either package, such as `home` or `widgets`. */
export type Area = keyof LorebayMessages["ui"] | keyof LorebayMessages["web"];

function pick(
  catalog: object,
  areas: readonly string[],
): Record<string, unknown> {
  return Object.fromEntries(
    Object.entries(catalog).filter(([area]) => areas.includes(area)),
  );
}

/** Sends the browser the base areas and the Host's own messages; the root layout draws it. */
export async function BaseMessages({
  timeZone = "UTC",
  children,
}: {
  timeZone?: string;
  children: ReactNode;
}) {
  const [locale, all] = await Promise.all([getLocale(), getMessages()]);
  return (
    <MessagesProvider
      locale={locale}
      timeZone={timeZone}
      messages={{
        ...all,
        ui: pick(all.ui, baseAreas.ui),
        web: pick(all.web, baseAreas.web),
      }}
    >
      {children}
    </MessagesProvider>
  );
}

/** Adds the messages of `areas` for the client components under it. */
export async function Messages({
  areas,
  children,
}: {
  areas: readonly Area[];
  children: ReactNode;
}) {
  const [locale, all] = await Promise.all([getLocale(), getMessages()]);
  return (
    <AreaMessagesProvider
      locale={locale}
      areas={areas.join(" ")}
      messages={{ ui: pick(all.ui, areas), web: pick(all.web, areas) }}
    >
      {children}
    </AreaMessagesProvider>
  );
}

/** A route's page or layout, drawn with the messages of `areas`. */
export function withAreas<Props extends object>(
  areas: readonly Area[],
  Route: (props: Props) => ReactNode | Promise<ReactNode>,
) {
  return function AreaRoute(props: Props) {
    return (
      <Messages areas={areas}>
        <Route {...props} />
      </Messages>
    );
  };
}
