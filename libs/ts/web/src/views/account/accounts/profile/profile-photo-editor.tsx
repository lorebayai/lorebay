"use client";

import type { OverlayLifecycle } from "../../../../shell/overlay-presence";
import { Button } from "@lorebay/ui/button";
import {
  Dialog,
  DialogBackdrop,
  DialogBody,
  DialogClose,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@lorebay/ui/dialog";
import {
  FileInput,
  type FileInputImage,
  type FileInputPhotoLabels,
  type FileInputPreview,
} from "@lorebay/ui/file-input";
import {
  ImageCropper,
  type ImageCropperFrame,
} from "@lorebay/ui/image-cropper";
import { Notice } from "@lorebay/ui/notice";
import { useEffect, useRef, useState } from "react";
import type { ProfileSave } from "./model";
import styles from "./profile-view.module.css";

const photoLabels: FileInputPhotoLabels = {
  upload: "Choose photo",
  replace: "Choose another photo",
  remove: "Clear selected photo",
  hint: "PNG, JPEG or WebP up to 5 MB.",
  dropHint: "Drop your photo here.",
  uploading: "Opening photo",
  uploadingFile: (name) => `Opening ${name}`,
  progress: "Photo upload",
  errors: {
    tooLarge: ({ name }) => `${name} is larger than 5 MB.`,
    notImage: ({ name }) =>
      `${name} is not an image. Choose a PNG, JPEG or WebP.`,
    wrongType: ({ name }) => `Choose a PNG, JPEG or WebP for ${name}.`,
    unreadable: ({ name }) => `Couldn’t open ${name}. Try another photo.`,
  },
};

export function ProfilePhotoEditor({
  lifecycle,
  name,
  photo,
  compact,
  container,
  save,
  onSave,
  onClose,
  finalFocus,
}: {
  lifecycle: OverlayLifecycle;
  name: string;
  photo?: string;
  compact: boolean;
  container: HTMLElement;
  save?: ProfileSave;
  onSave: (file: File | null) => void;
  onClose: () => void;
  finalFocus: () => HTMLElement | null;
}) {
  const [selected, setSelected] = useState<FileInputImage | null>(
    photo ? { src: photo, name: "Profile photo", size: 0 } : null,
  );
  const [crop, setCrop] = useState<{ src: string; objectUrl: boolean }>();
  const [cropFrame, setCropFrame] = useState<ImageCropperFrame>();
  const adjust = useRef<HTMLButtonElement>(null);
  const cropBody = useRef<HTMLDivElement>(null);
  const cropPreviouslyOpened = useRef(false);
  const saving = save?.state === "saving";
  const message = save?.state === "error" ? save.message : undefined;

  useEffect(() => {
    if (!lifecycle.open) return;
    if (crop) cropBody.current?.focus();
    else if (cropPreviouslyOpened.current) adjust.current?.focus();
  }, [crop, compact, lifecycle.open]);

  useEffect(() => {
    if (crop?.objectUrl)
      return () => {
        URL.revokeObjectURL(crop.src);
      };
  }, [crop]);

  function beginCrop({ image, src }: FileInputPreview) {
    cropPreviouslyOpened.current = true;
    const objectUrl = image instanceof File;
    setCropFrame(undefined);
    setCrop({ src: objectUrl ? URL.createObjectURL(image) : src, objectUrl });
  }

  return (
    <Dialog
      {...lifecycle}
      container={container}
      dismissible={!saving}
      presentation={compact ? "sheet" : "dialog"}
      onOpenChange={(open) => {
        if (!open && !saving) onClose();
      }}
    >
      <DialogBackdrop />
      <DialogContent
        keepMounted
        inert={!lifecycle.open}
        layout="divided"
        initialFocus="content"
        finalFocus={finalFocus}
      >
        <DialogHeader>
          <DialogTitle>Photo</DialogTitle>
          <DialogClose disabled={saving} />
        </DialogHeader>
        <DialogBody>
          {crop ? (
            <div ref={cropBody} tabIndex={-1} className={styles.cropBody}>
              <ImageCropper
                src={crop.src}
                label="Crop your photo"
                variant="round"
                size={compact ? "phone" : "desktop"}
                initialFrame={cropFrame}
                onFrameChange={(frame) => {
                  setCropFrame((previous) =>
                    previous?.zoom === frame.zoom &&
                    previous.x === frame.x &&
                    previous.y === frame.y
                      ? previous
                      : frame,
                  );
                }}
                stickyActions
                disabled={saving}
                onCancel={() => {
                  setCrop(undefined);
                }}
                onSave={onSave}
              />
            </div>
          ) : (
            <FileInput
              label={name}
              labels={photoLabels}
              fallbackAppearance="filled"
              value={selected}
              disabled={saving}
              size={compact ? "phone" : "desktop"}
              onValueChange={setSelected}
              renderAdjust={(preview) => (
                <Button
                  ref={adjust}
                  size={compact ? "touch" : "lg"}
                  onClick={() => {
                    beginCrop(preview);
                  }}
                >
                  Crop photo
                </Button>
              )}
            />
          )}
          {saving && (
            <p className={styles.saveMessage} role="status">
              Saving photo…
            </p>
          )}
          {message && (
            <Notice role="alert" tone="danger">
              {message}
            </Notice>
          )}
        </DialogBody>
        {!crop && (
          <DialogFooter align="start">
            {photo && (
              <Button
                data-dialog-submit=""
                size={compact ? "touch" : "lg"}
                variant="secondary"
                disabled={saving}
                onClick={() => {
                  onSave(null);
                }}
              >
                Remove photo
              </Button>
            )}
            <Button
              size={compact ? "touch" : "lg"}
              variant="ghost"
              disabled={saving}
              onClick={onClose}
            >
              Cancel
            </Button>
          </DialogFooter>
        )}
      </DialogContent>
    </Dialog>
  );
}
