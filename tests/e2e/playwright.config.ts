import { coreConfig } from "./src/config";
import { lorebayd } from "./src/lorebayd/target";

export default {
  ...coreConfig({ core: lorebayd }),
  globalSetup: "./src/lorebayd/start.ts",
};
