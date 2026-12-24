"use client";

import { NextIntlClientProvider, useMessages } from "next-intl";
import { useState, type ComponentProps, type ReactNode } from "react";

import { noMessage, reportMessageError } from "./message-fallbacks";

type Messages = ComponentProps<typeof NextIntlClientProvider>["messages"];
type AreaCatalogs = Record<"ui" | "web", Record<string, unknown>>;

function Catalogs({
  locale,
  timeZone,
  messages,
  children,
}: {
  locale: string;
  timeZone?: string;
  messages: Messages;
  children: ReactNode;
}) {
  return (
    <NextIntlClientProvider
      locale={locale}
      timeZone={timeZone}
      messages={messages}
      onError={reportMessageError}
      getMessageFallback={noMessage}
    >
      {children}
    </NextIntlClientProvider>
  );
}

export function MessagesProvider({
  locale,
  timeZone,
  messages,
  children,
}: {
  locale: string;
  timeZone?: string;
  messages: Messages;
  children: ReactNode;
}) {
  // A live refresh sends equal messages in a new object, which would give every component a new `t` and rerun its effects.
  const [held, setHeld] = useState({ locale, messages });
  if (held.locale !== locale) setHeld({ locale, messages });
  return (
    <Catalogs locale={held.locale} timeZone={timeZone} messages={held.messages}>
      {children}
    </Catalogs>
  );
}

/** Lays an area's messages over those of the provider above, which a nested provider would otherwise replace. */
export function AreaMessagesProvider({
  locale,
  areas,
  messages,
  children,
}: {
  locale: string;
  /** Names the message set, so a refresh that changes nothing keeps it. */
  areas: string;
  messages: AreaCatalogs;
  children: ReactNode;
}) {
  const above = useMessages();
  const merged = () => ({
    locale,
    areas,
    above,
    messages: {
      ...above,
      ui: { ...above.ui, ...messages.ui },
      web: { ...above.web, ...messages.web },
    } as Messages,
  });
  const [held, setHeld] = useState(merged);
  if (held.locale !== locale || held.areas !== areas || held.above !== above)
    setHeld(merged);
  return (
    <Catalogs locale={held.locale} messages={held.messages}>
      {children}
    </Catalogs>
  );
}
