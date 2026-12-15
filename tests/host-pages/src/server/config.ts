import "server-only";
import { z } from "zod";

const environment = z.object({
  HOST_PAGES__VARIANT: z
    .enum(["rail", "any", "signed_out", "permission", "mode", "static"])
    .default("rail"),
});
let config: z.output<typeof environment> | undefined;
export function getFixtureConfig() {
  return (config ??= environment.parse(process.env));
}
