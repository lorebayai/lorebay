import { coreConfig } from "./src/config";
import { lorebayd } from "./src/lorebayd/target";

const config = coreConfig({ core: lorebayd });

export default {
  ...config,
  projects: config.projects?.map((project) => ({
    ...project,
    testDir: "./src",
    testMatch: ["**/journeys/**/*.test.ts", "**/lorebayd/language.test.ts"],
  })),
  globalSetup: "./src/lorebayd/start.ts",
};
