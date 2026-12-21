import type { Decorator } from "@storybook/react-vite";
import { useLayoutEffect, type ReactNode } from "react";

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
  children,
}: {
  direction: "ltr" | "rtl";
  children: ReactNode;
}) {
  useLayoutEffect(() => {
    const root = document.documentElement;
    const previousDir = root.getAttribute("dir");
    const previousLang = root.getAttribute("lang");
    root.setAttribute("dir", direction);
    root.setAttribute("lang", "en");
    return () => {
      if (previousDir === null) root.removeAttribute("dir");
      else root.setAttribute("dir", previousDir);
      if (previousLang === null) root.removeAttribute("lang");
      else root.setAttribute("lang", previousLang);
    };
  }, [direction]);

  return (
    <div dir={direction} lang="en" style={{ display: "contents" }}>
      {children}
    </div>
  );
}

export const withDirection: Decorator = (Story, context) => {
  const direction = context.globals.direction === "rtl" ? "rtl" : "ltr";
  return context.viewMode === "docs" ? (
    <div dir={direction} lang="en" style={{ display: "contents" }}>
      <Story />
    </div>
  ) : (
    <DocumentDirection key={direction} direction={direction}>
      <Story />
    </DocumentDirection>
  );
};
