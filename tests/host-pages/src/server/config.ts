import "server-only";
import { z } from "zod";

const environment = z.object({
  WEB__FIXTURE__VARIANT: z
    .enum([
      "rail",
      "any",
      "signed_out",
      "permission",
      "mode",
      "static",
      "space_mode",
      "settings",
      "second-step",
      "hosted",
    ])
    .default("rail"),
});
let config: Readonly<z.output<typeof environment>> | undefined;
export function getConfig() {
  return (config ??= Object.freeze(environment.parse(process.env)));
}
