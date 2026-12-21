import type { Decorator } from "@storybook/react-vite";
import { useLayoutEffect, useSyncExternalStore, type ReactNode } from "react";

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

const rootDirectionListeners = new Set<() => void>();

function notifyRootDirection() {
  for (const listener of rootDirectionListeners) listener();
}

function subscribeRootDirection(listener: () => void) {
  rootDirectionListeners.add(listener);
  return () => {
    rootDirectionListeners.delete(listener);
  };
}

function DocumentDirection({
  direction,
  children,
}: {
  direction: "ltr" | "rtl";
  children: ReactNode;
}) {
  const ready = useSyncExternalStore(
    subscribeRootDirection,
    () =>
      document.documentElement.getAttribute("dir") === direction &&
      document.documentElement.getAttribute("lang") === "en",
    () => false,
  );

  useLayoutEffect(() => {
    const root = document.documentElement;
    const previousDir = root.getAttribute("dir");
    const previousLang = root.getAttribute("lang");
    root.setAttribute("dir", direction);
    root.setAttribute("lang", "en");
    notifyRootDirection();
    return () => {
      if (previousDir === null) root.removeAttribute("dir");
      else root.setAttribute("dir", previousDir);
      if (previousLang === null) root.removeAttribute("lang");
      else root.setAttribute("lang", previousLang);
      notifyRootDirection();
    };
  }, [direction]);

  return ready ? children : null;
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
