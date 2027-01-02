import {
  directionGlobalType,
  withDirection,
} from "../../ui/.storybook/direction";
import { localeGlobalType, withLocale } from "../../ui/.storybook/locale";
import { uiMessages } from "@lorebay/ui/messages";
import { webMessages } from "../messages";
import { drawUnbuiltPages } from "../src/shell/route-navigation";
import { WebSettingsProvider } from "../src/shell/web-settings";
import { defaultWebSettings } from "../src/web-settings";
import type { Preview } from "@storybook/react-vite";
import { useEffect, type ReactNode } from "react";
import "@lorebay/ui/styles.css";

drawUnbuiltPages();

// Story plays press a decision as soon as it shows.
const storySettings = {
  ...defaultWebSettings,
  forms: { ...defaultWebSettings.forms, decisionPressDelayMs: 0 },
};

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
  }, [theme]);
  useEffect(() => {
    const root = document.documentElement;
    const reduced = motion === "reduce";
    root.toggleAttribute("data-storybook-reduced-motion", reduced);
    if (reduced || root.hasAttribute("data-account-less-motion")) {
      root.dataset.motion = "reduce";
    } else {
      delete root.dataset.motion;
    }
  }, [motion]);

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
    (Story) => (
      <WebSettingsProvider value={storySettings}>
        <Story />
      </WebSettingsProvider>
    ),
    (Story, context) => (
      <FoundationGlobals
        theme={context.globals.theme as unknown}
        motion={context.globals.motion as unknown}
      >
        <Story />
      </FoundationGlobals>
    ),
    withDirection,
    withLocale((locale) => ({
      brand: "Lorebay",
      ui: uiMessages(locale),
      web: webMessages(locale),
    })),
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
        shortPhone: {
          name: "Short phone",
          styles: { width: "390px", height: "667px" },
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
        order: ["Shell", "*"],
      },
    },
  },
} satisfies Preview;

export default preview;
