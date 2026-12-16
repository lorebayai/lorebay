import { cp } from "node:fs/promises";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const build = fileURLToPath(
  new URL("../../../host-pages/.next/", import.meta.url),
);
const standalone = join(build, "standalone", "tests", "host-pages");

export const serverEntry = join(standalone, "server.js");

/** Places the static files, which Next's standalone output leaves to its host. */
export default async function placeStaticFiles(): Promise<void> {
  await cp(join(build, "static"), join(standalone, ".next", "static"), {
    recursive: true,
    force: true,
  });
}
