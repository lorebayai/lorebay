"use client";

import { directionGlobalType, withDirection } from "./direction";
import { localeGlobalType, withLocale } from "./locale";
import { uiMessages } from "../messages";
import type { Preview } from "@storybook/react-vite";
import { useEffect, type ReactNode } from "react";
import "../src/styles/styles.css";

function FoundationGlobals({
  theme,
  motion,
  children,
}: {
  theme: unknown;
  motion: unknown;
  children: ReactNode;
}) {
  useEffect(() => {
    const root = document.documentElement;
    if (theme === "light" || theme === "dark") {
      root.dataset.theme = theme;
    } else {
      delete root.dataset.theme;
    }
    if (motion === "reduce") {
      root.dataset.motion = motion;
    } else {
      delete root.dataset.motion;
    }
  }, [theme, motion]);

  return children;
}

const preview = {
  globalTypes: {
    locale: localeGlobalType,
    direction: directionGlobalType,
    theme: {
      description: "Color theme",
      toolbar: {
        icon: "mirror",
        dynamicTitle: true,
        items: [
          { value: "system", title: "System theme" },
          { value: "light", title: "Light theme" },
          { value: "dark", title: "Dark theme" },
        ],
      },
    },
    motion: {
      description: "Motion preference",
      toolbar: {
        icon: "play",
        dynamicTitle: true,
        items: [
          { value: "system", title: "System motion" },
          { value: "reduce", title: "Reduced motion" },
        ],
      },
    },
  },
  initialGlobals: {
    locale: "en",
    direction: "ltr",
    theme: "system",
    motion: "system",
  },
  decorators: [
    (Story, context) => (
      <FoundationGlobals
        theme={context.globals.theme as unknown}
        motion={context.globals.motion as unknown}
      >
        <Story />
      </FoundationGlobals>
    ),
    withDirection,
    withLocale((locale) => ({ brand: "Lorebay", ui: uiMessages(locale) })),
  ],
  parameters: {
    backgrounds: { disable: true },
    viewport: {
      options: {
        phone: {
          name: "Phone",
          styles: { width: "375px", height: "812px" },
          type: "mobile",
        },
        phoneLandscape: {
          name: "Phone landscape",
          styles: { width: "812px", height: "375px" },
          type: "mobile",
        },
        tabletPortrait: {
          name: "Tablet portrait",
          styles: { width: "820px", height: "1180px" },
          type: "tablet",
        },
        tabletLandscape: {
          name: "Tablet landscape",
          styles: { width: "1180px", height: "820px" },
          type: "tablet",
        },
        laptop: {
          name: "Laptop",
          styles: { width: "1280px", height: "800px" },
          type: "desktop",
        },
        desktop: {
          name: "Desktop",
          styles: { width: "1920px", height: "1080px" },
          type: "desktop",
        },
      },
    },
    options: {
      storySort: {
        order: [
          "Foundations",
          "Brand",
          "Primitives",
          "Patterns",
          "Blocks",
          "Marketing",
          "Product",
        ],
      },
    },
  },
} satisfies Preview;

export default preview;
