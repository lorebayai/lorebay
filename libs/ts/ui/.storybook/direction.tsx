import type { Decorator } from "@storybook/react-vite";
import { useLayoutEffect, type ReactNode } from "react";
import { storyLocale } from "./locale";

export const directionGlobalType = {
  description: "Reading direction",
  toolbar: {
    icon: "transfer" as const,
    dynamicTitle: true,
    items: [
      { value: "ltr", title: "Left to right" },
      { value: "rtl", title: "Right to left" },
    ],
  },
};

function DocumentDirection({
  direction,
  locale,
  children,
}: {
  direction: "ltr" | "rtl";
  locale: string;
  children: ReactNode;
}) {
  useLayoutEffect(() => {
    const root = document.documentElement;
    const previousDir = root.getAttribute("dir");
    const previousLang = root.getAttribute("lang");
    root.setAttribute("dir", direction);
    root.setAttribute("lang", locale);
    return () => {
      if (previousDir === null) root.removeAttribute("dir");
      else root.setAttribute("dir", previousDir);
      if (previousLang === null) root.removeAttribute("lang");
      else root.setAttribute("lang", previousLang);
    };
  }, [direction, locale]);

  return (
    <div dir={direction} lang={locale} style={{ display: "contents" }}>
      {children}
    </div>
  );
}

export const withDirection: Decorator = (Story, context) => {
  const direction = context.globals.direction === "rtl" ? "rtl" : "ltr";
  const locale = storyLocale(context.globals);
  return context.viewMode === "docs" ? (
    <div dir={direction} lang={locale} style={{ display: "contents" }}>
      <Story />
    </div>
  ) : (
    <DocumentDirection key={direction} direction={direction} locale={locale}>
      <Story />
    </DocumentDirection>
  );
};
