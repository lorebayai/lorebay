import type { Decorator } from "@storybook/react-vite";
import type { ComponentProps } from "react";
import { IntlProvider } from "use-intl";

export function storyLocale(globals: Record<string, unknown>): string {
  return typeof globals.locale === "string" ? globals.locale : "en";
}

/** Draws each story in the language of the `locale` global, English when unset. */
export function withLocale(
  messages: (locale: string) => ComponentProps<typeof IntlProvider>["messages"],
): Decorator {
  return function LocaleDecorator(Story, context) {
    const locale = storyLocale(context.globals);
    return (
      <IntlProvider locale={locale} messages={messages(locale)}>
        <Story />
      </IntlProvider>
    );
  };
}
