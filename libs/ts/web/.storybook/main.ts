import { fileURLToPath } from "node:url";
import type { StorybookConfig } from "@storybook/react-vite";
import { mergeConfig } from "vite";

const config = {
  framework: "@storybook/react-vite",
  stories: ["../src/**/*.stories.tsx"],
  addons: ["@storybook/addon-docs", "@storybook/addon-a11y"],
  core: { disableTelemetry: true },
  viteFinal(config) {
    return mergeConfig(config, {
      resolve: {
        alias: {
          "@host": fileURLToPath(
            new URL("../test/stub-host.ts", import.meta.url),
          ),
        },
      },
      server: {
        fs: {
          allow: [
            ...(config.server?.fs?.allow ?? []),
            fileURLToPath(new URL("../../../../", import.meta.url)),
          ],
        },
      },
    });
  },
} satisfies StorybookConfig;

export default config;
