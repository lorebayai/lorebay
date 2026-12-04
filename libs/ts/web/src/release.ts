// TODO(#353): views read the server's released surfaces instead.
import { surfaces, type Surface } from "./api/discovery";

/** Every release gate recognized by the shared web. */
export const everySurface: ReadonlySet<Surface> = new Set(surfaces);

/** Checks a view's release gate, with every gate on by default. */
export function isReleased(
  surface: Surface,
  released: ReadonlySet<Surface> = everySurface,
): boolean {
  return released.has(surface);
}
