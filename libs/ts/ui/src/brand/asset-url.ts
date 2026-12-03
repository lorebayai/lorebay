import type { ImportedAsset } from "../imported-asset";

export function assetUrl(asset: ImportedAsset): string {
  return typeof asset === "string" ? asset : asset.src;
}
