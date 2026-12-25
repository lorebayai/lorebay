import type { Decorator } from "@storybook/react-vite";
import type { ComponentProps } from "react";
import { IntlProvider } from "use-intl";
import { pseudoLocale, pseudoMessages } from "./pseudo";

type Messages = NonNullable<ComponentProps<typeof IntlProvider>["messages"]>;

export const localeGlobalType = {
  description: "Language",
  toolbar: {
    icon: "globe" as const,
    dynamicTitle: true,
    items: [
      { value: "en", title: "English" },
      { value: pseudoLocale, title: "Pseudo-locale" },
    ],
  },
};

export function storyLocale(globals: Record<string, unknown>): string {
  return typeof globals.locale === "string" ? globals.locale : "en";
}

// The story sweep fails on a thrown error, so a missing message can't pass unseen.
function rethrow(error: Error): never {
  throw error;
}

/** Draws each story in the language of the `locale` global, English when unset. */
export function withLocale(messages: (locale: string) => Messages): Decorator {
  return function LocaleDecorator(Story, context) {
    const locale = storyLocale(context.globals);
    const found = messages(locale);
    return (
      <IntlProvider
        locale={locale}
        messages={locale === pseudoLocale ? pseudoMessages(found) : found}
        onError={rethrow}
      >
        <Story />
      </IntlProvider>
    );
  };
}
