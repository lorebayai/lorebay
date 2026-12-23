"use client";

import { NextIntlClientProvider } from "next-intl";
import { useState, type ComponentProps, type ReactNode } from "react";

import { noMessage, reportMessageError } from "./message-fallbacks";

type Messages = ComponentProps<typeof NextIntlClientProvider>["messages"];

export function MessagesProvider({
  locale,
  areas,
  messages,
  children,
}: {
  locale: string;
  /** Names the message set, so a refresh that changes nothing keeps it. */
  areas: string;
  messages: Messages;
  children: ReactNode;
}) {
  // A live refresh sends equal messages in a new object, which would give every component a new `t` and rerun its effects.
  const [held, setHeld] = useState({ locale, areas, messages });
  if (held.locale !== locale || held.areas !== areas)
    setHeld({ locale, areas, messages });
  return (
    <NextIntlClientProvider
      locale={held.locale}
      messages={held.messages}
      onError={reportMessageError}
      getMessageFallback={noMessage}
    >
      {children}
    </NextIntlClientProvider>
  );
}
