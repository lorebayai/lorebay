type ImportedAsset = import("./imported-asset").ImportedAsset;

declare module "*styles.css";

declare module "*.module.css" {
  const classes: Readonly<Record<string, string>>;
  export default classes;
}

declare module "*.svg" {
  const asset: ImportedAsset;
  export default asset;
}

declare module "*.webp" {
  const asset: ImportedAsset;
  export default asset;
}

declare module "*.png" {
  const asset: ImportedAsset;
  export default asset;
}

declare module "*.jpg" {
  const asset: ImportedAsset;
  export default asset;
}
