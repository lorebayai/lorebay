import { coreConfig } from "./src/config";
import { referenceHost } from "./src/reference-host/target";

const config = coreConfig({ core: referenceHost });
export default {
  ...config,
  globalSetup: "./src/reference-host/start.ts",
  projects: config.projects?.map((project) => ({
    ...project,
    testMatch: ["**/org-join.test.ts"],
  })),
};
