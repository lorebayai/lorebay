"use client";

import { useTranslations } from "#translator";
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
import { useEffect, useMemo, useRef, useState } from "react";
import type { OverlayLifecycle } from "../../../../shell/overlay-presence";
import type { ProfileSave } from "./model";
import styles from "./profile-view.module.css";

const isolate = (value: string) => `\u2068${value}\u2069`;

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
  const t = useTranslations();
  const photoLabels: FileInputPhotoLabels = useMemo(
    () => ({
      upload: t("web.account.profile.photo.upload"),
      replace: t("web.account.profile.photo.replace"),
      remove: t("web.account.profile.photo.clear"),
      hint: t("web.account.profile.photo.hint"),
      dropHint: t("web.account.profile.photo.dropHint"),
      uploading: t("web.account.profile.photo.opening"),
      uploadingFile: (fileName) =>
        t("web.account.profile.photo.openingFile", {
          name: isolate(fileName),
        }),
      progress: t("web.account.profile.photo.progress"),
      errors: {
        tooLarge: ({ name: fileName }) =>
          t("web.account.profile.photo.errorTooLarge", {
            name: isolate(fileName),
          }),
        notImage: ({ name: fileName }) =>
          t("web.account.profile.photo.errorNotImage", {
            name: isolate(fileName),
          }),
        wrongType: ({ name: fileName }) =>
          t("web.account.profile.photo.errorWrongType", {
            name: isolate(fileName),
          }),
        unreadable: ({ name: fileName }) =>
          t("web.account.profile.photo.errorUnreadable", {
            name: isolate(fileName),
          }),
      },
    }),
    [t],
  );
  const [selected, setSelected] = useState<FileInputImage | null>(
    photo ? { src: photo, name: "", size: 0 } : null,
  );
  const displayedSelected = useMemo(
    () =>
      selected && !(selected instanceof File) && selected.name === ""
        ? {
            src: selected.src,
            name: t("web.account.profile.photo.profilePhoto"),
            size: selected.size,
          }
        : selected,
    [selected, t],
  );
  const [crop, setCrop] = useState<{ src: string; objectUrl: boolean }>();
  const [cropFrame, setCropFrame] = useState<ImageCropperFrame>();
  const adjust = useRef<HTMLButtonElement>(null);
  const cropBody = useRef<HTMLDivElement>(null);
  const cropPreviouslyOpened = useRef(false);
  const saving = save?.state === "saving";
  const message = save?.state === "error" ? save.message : undefined;

  useEffect(() => {
    if (crop) cropBody.current?.focus();
    else if (cropPreviouslyOpened.current) adjust.current?.focus();
  }, [crop, compact]);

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
      key={compact ? "sheet" : "dialog"}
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
        inert={!lifecycle.open}
        layout="divided"
        initialFocus="content"
        finalFocus={finalFocus}
      >
        <DialogHeader>
          <DialogTitle>{t("web.account.profile.photo.title")}</DialogTitle>
          <DialogClose disabled={saving} />
        </DialogHeader>
        <DialogBody>
          {crop ? (
            <div ref={cropBody} tabIndex={-1} className={styles.cropBody}>
              <ImageCropper
                src={crop.src}
                label={t("web.account.profile.photo.cropLabel")}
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
              value={displayedSelected}
              disabled={saving}
              size={compact ? "phone" : "desktop"}
              error={message}
              onValueChange={setSelected}
              renderAdjust={(preview) => (
                <Button
                  ref={adjust}
                  size={compact ? "touch" : "lg"}
                  onClick={() => {
                    beginCrop(preview);
                  }}
                >
                  {t("web.account.profile.photo.cropAction")}
                </Button>
              )}
            />
          )}
          {saving && (
            <p className={styles.saveMessage} role="status">
              {t("web.account.profile.photo.saving")}
            </p>
          )}
          {crop && message && (
            <Notice role="alert" tone="danger">
              {message}
            </Notice>
          )}
        </DialogBody>
        {!crop && (
          <DialogFooter>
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
                {t("web.account.profile.photo.remove")}
              </Button>
            )}
            <Button
              size={compact ? "touch" : "lg"}
              variant="secondary"
              disabled={saving}
              onClick={onClose}
            >
              {t("web.account.profile.photo.cancel")}
            </Button>
          </DialogFooter>
        )}
      </DialogContent>
    </Dialog>
  );
}
