import { cp, mkdtemp } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { addresses, builds, requireFreePort } from "../lorebayd/server";
import { startProvider } from "./provider";
import { startReferenceHost } from "./server";

export default async function start() {
  for (const port of addresses().ports) await requireFreePort(port);
  const folder = await mkdtemp(join(tmpdir(), "lorebay-reference-journeys-"));
  const { app } = builds();
  const standalone = join(app, ".next", "standalone", "apps", "app");
  await cp(join(app, ".next", "static"), join(standalone, ".next", "static"), {
    recursive: true,
  });
  await cp(join(app, "public"), join(standalone, "public"), {
    recursive: true,
  });
  const provider = await startProvider();
  try {
    const stop = await startReferenceHost(folder, provider.url);
    process.env.LOREBAY_E2E_REFERENCE_PROVIDER = provider.url;
    return async () => {
      try {
        await stop();
      } finally {
        await provider.stop();
      }
    };
  } catch (error) {
    await provider.stop();
    throw error;
  }
}
