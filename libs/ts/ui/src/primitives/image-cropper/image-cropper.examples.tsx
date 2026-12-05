import { useEffect, useId, useState, type ReactNode } from "react";
import { assetUrl } from "../../brand/asset-url";
import { cx } from "../../styles/cx";
import { Avatar, AvatarFallback, AvatarImage } from "../avatar";
import { Kbd } from "../kbd";
import { createToaster, ToastRegion } from "../toast";
import sample from "../file-input/fixtures/sample-photo.webp";
import { ImageCropper, type ImageCropperCrop, type ImageCropperProps } from ".";
import styles from "./image-cropper-stories.module.css";

export const samplePhoto = {
  src: assetUrl(sample),
  name: "sample-photo.webp",
  size: 18_570,
};

export const zoomedPhoto = { zoom: 1.8, x: 0, y: 0.2 };
export const phonePhoto = { zoom: 1.3, x: 0, y: 0.08 };
export const photoLabel =
  "Photo crop. Drag or use the arrow keys to move it. Use plus and minus to zoom.";

export function useCropFile() {
  const [file, saveFile] = useState<File>();
  const [saved, setSaved] = useState<{
    src: string;
    name: string;
    size: number;
  }>();
  useEffect(() => {
    if (!file) return;
    const src = URL.createObjectURL(file);
    let active = true;
    queueMicrotask(() => {
      if (active) setSaved({ src, name: file.name, size: file.size });
    });
    return () => {
      active = false;
      URL.revokeObjectURL(src);
    };
  }, [file]);
  return { saved, saveFile };
}

export function useCropToast() {
  const [toaster] = useState(() => createToaster());
  useEffect(
    () => () => {
      toaster.dismiss();
    },
    [toaster],
  );
  return toaster;
}

export function CropStage({
  children,
  preview,
}: {
  children: ReactNode;
  preview?: ReactNode;
}) {
  return (
    <div className={styles.stage}>
      {children}
      {preview && <div className={styles.side}>{preview}</div>}
    </div>
  );
}

export function CropCard({
  title,
  ...props
}: ImageCropperProps & { title: string }) {
  const id = useId();
  return (
    <section className={styles.card} role="dialog" aria-labelledby={id}>
      <h2 className={styles.title} id={id}>
        {title}
      </h2>
      <ImageCropper {...props} />
    </section>
  );
}

export function DraftCrop({
  src,
  crop,
  width,
  height,
}: {
  src: string;
  crop?: ImageCropperCrop;
  width: number;
  height: number;
}) {
  if (!crop) return null;
  return (
    <img
      alt=""
      src={src}
      className={styles.cropArt}
      style={{
        width: `${String((100 * width) / crop.size)}%`,
        height: `${String((100 * height) / crop.size)}%`,
        left: `${String((-100 * crop.x) / crop.size)}%`,
        top: `${String((-100 * crop.y) / crop.size)}%`,
      }}
    />
  );
}

function CropKeys() {
  return (
    <p className={cx(styles.caption, styles.keys)}>
      <Kbd label="Left arrow">←</Kbd>
      <Kbd label="Right arrow">→</Kbd>
      <Kbd label="Up arrow">↑</Kbd>
      <Kbd label="Down arrow">↓</Kbd> move · <Kbd label="Plus">+</Kbd>
      <Kbd label="Minus">−</Kbd> zoom
    </p>
  );
}

export function ProfileCropExample({
  name,
  email,
  state = "fit",
  disabled,
}: {
  name: string;
  email: string;
  state?: "fit" | "zoomed" | "saved";
  disabled?: boolean;
}) {
  const { saved, saveFile } = useCropFile();
  const toaster = useCropToast();
  const savedOnOpen = state === "saved";
  const [openingCrop, setOpeningCrop] = useState<ImageCropperCrop>();
  return (
    <>
      <CropStage
        preview={
          <>
            <p className={styles.caption}>Your profile</p>
            <div className={styles.profile}>
              <span className={styles.face}>
                <Avatar
                  size="md"
                  className={styles.faceAvatar}
                  aria-hidden="true"
                >
                  <AvatarFallback>{name[0]}</AvatarFallback>
                  {saved && (
                    <AvatarImage
                      key={saved.src}
                      src={saved.src}
                      alt=""
                      className={styles.savedPhoto}
                    />
                  )}
                </Avatar>
                {savedOnOpen && !saved && (
                  <DraftCrop
                    src={samplePhoto.src}
                    crop={openingCrop}
                    width={640}
                    height={640}
                  />
                )}
              </span>
              <span className={styles.profileText}>
                <strong>{name}</strong>
                <small>{email}</small>
              </span>
            </div>
            <CropKeys />
          </>
        }
      >
        <CropCard
          title="Adjust your photo"
          label={photoLabel}
          src={samplePhoto.src}
          name={samplePhoto.name}
          initialFrame={state === "fit" ? undefined : zoomedPhoto}
          disabled={disabled}
          onCropChange={
            savedOnOpen
              ? (next) => {
                  setOpeningCrop((first) => first ?? next);
                }
              : undefined
          }
          onSave={(file) => {
            saveFile(file);
            toaster.success("Photo saved");
          }}
        />
      </CropStage>
      <ToastRegion toaster={toaster} />
    </>
  );
}
