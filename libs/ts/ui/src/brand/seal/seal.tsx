import welcomeAsset from "../../../design/brand/mascot/export/welcome.webp";
import emptyAsset from "../../../design/brand/mascot/export/empty.webp";
import loadingAsset from "../../../design/brand/mascot/export/loading.webp";
import reviewAsset from "../../../design/brand/mascot/export/review.webp";
import approvedAsset from "../../../design/brand/mascot/export/approved.webp";
import offlineAsset from "../../../design/brand/mascot/export/offline.webp";
import notFoundAsset from "../../../design/brand/mascot/export/not-found.webp";
import errorAsset from "../../../design/brand/mascot/export/error.webp";
import noAccessAsset from "../../../design/brand/mascot/export/no-access.webp";
import emailSentAsset from "../../../design/brand/mascot/export/email-sent.webp";
import { cx } from "../../styles/cx";
import { assetUrl } from "../asset-url";
import styles from "./seal.module.css";

export type SealPose =
  | "welcome"
  | "empty"
  | "loading"
  | "review"
  | "approved"
  | "offline"
  | "not-found"
  | "error"
  | "no-access"
  | "email-sent";

export interface SealProps {
  pose: SealPose;
  size?: "empty" | "moment";
  className?: string;
}

const poses = {
  welcome: { src: assetUrl(welcomeAsset), width: 720, height: 504 },
  empty: { src: assetUrl(emptyAsset), width: 720, height: 523 },
  loading: { src: assetUrl(loadingAsset), width: 720, height: 688 },
  review: { src: assetUrl(reviewAsset), width: 720, height: 497 },
  approved: { src: assetUrl(approvedAsset), width: 720, height: 504 },
  offline: { src: assetUrl(offlineAsset), width: 720, height: 511 },
  "not-found": { src: assetUrl(notFoundAsset), width: 720, height: 508 },
  error: { src: assetUrl(errorAsset), width: 720, height: 508 },
  "no-access": { src: assetUrl(noAccessAsset), width: 720, height: 508 },
  "email-sent": { src: assetUrl(emailSentAsset), width: 720, height: 508 },
} satisfies Record<SealPose, { src: string; width: number; height: number }>;

export function Seal({ pose, size = "empty", className }: SealProps) {
  const asset = poses[pose];
  return (
    <img
      className={cx(styles.seal, className)}
      data-size={size}
      src={asset.src}
      width={asset.width}
      height={asset.height}
      alt=""
      decoding="async"
    />
  );
}
