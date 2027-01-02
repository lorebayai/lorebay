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
  defaultImageMaxSize,
  type FileInputImage,
  type FileInputPhotoLabels,
  type FileInputPreview,
} from "@lorebay/ui/file-input";
import { useFormats } from "@lorebay/ui/format";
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
  maxSize = defaultImageMaxSize,
  compact,
  container,
  save,
  onSave,
  onRetry,
  onClose,
  finalFocus,
}: {
  lifecycle: OverlayLifecycle;
  name: string;
  photo?: string;
  maxSize?: number;
  compact: boolean;
  container: HTMLElement;
  save?: ProfileSave;
  onSave: (file: File | null) => void;
  onRetry?: () => void;
  onClose: () => void;
  finalFocus: () => HTMLElement | null;
}) {
  const t = useTranslations();
  const formats = useFormats();
  const limit = formats.decimalSize(maxSize, "exact");
  const photoLabels: FileInputPhotoLabels = useMemo(
    () => ({
      upload: t("web.account.profile.photo.upload"),
      replace: t("web.account.profile.photo.replace"),
      remove: t("web.account.profile.photo.clear"),
      removeAriaLabel: (fileName) =>
        t("web.account.profile.photo.removeFile", {
          name: isolate(fileName),
        }),
      retry: t("web.account.profile.photo.sendAgain"),
      retryAriaLabel: (fileName) =>
        t("web.account.profile.photo.sendAgainFile", {
          name: isolate(fileName),
        }),
      hint: t("web.account.profile.photo.hint", { limit: isolate(limit) }),
      dropHint: t("web.account.profile.photo.dropHint"),
      uploading: t("web.account.profile.photo.opening"),
      progress: t("web.account.profile.photo.progress"),
      errors: {
        tooLarge: ({ name: fileName, limit }) =>
          t("web.account.profile.photo.errorTooLarge", {
            name: isolate(fileName),
            limit: isolate(limit),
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
    [limit, t],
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
  const [cropTooLarge, setCropTooLarge] = useState(false);
  const adjust = useRef<HTMLButtonElement>(null);
  const cropBody = useRef<HTMLDivElement>(null);
  const cropPreviouslyOpened = useRef(false);
  const [lastSubmitted, setLastSubmitted] = useState<
    { kind: "upload"; file: File } | { kind: "remove" } | undefined
  >(undefined);
  const [selectionChanged, setSelectionChanged] = useState(false);
  const saving = save?.state === "saving";
  const isUploading = saving && lastSubmitted?.kind !== "remove";
  const message =
    !selectionChanged && save?.state === "error"
      ? save.code === "network"
        ? t("web.account.profile.photo.noConnection")
        : save.code === "too_large"
          ? t("web.account.profile.photo.errorCropTooLarge")
          : save.message || t("web.account.profile.photo.sendFailed")
      : undefined;
  const cropMessage = cropTooLarge
    ? t("web.account.profile.photo.errorCropTooLarge")
    : message;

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
    setCropTooLarge(false);
    setCrop({ src: objectUrl ? URL.createObjectURL(image) : src, objectUrl });
  }

  function saveCrop(file: File) {
    if (file.size > maxSize) {
      setCropTooLarge(true);
      return;
    }
    setCropTooLarge(false);
    setSelected(file);
    setLastSubmitted({ kind: "upload", file });
    setSelectionChanged(false);
    setCrop(undefined);
    onSave(file);
  }

  const canRetry =
    save?.state === "error" &&
    Boolean(save.retryable) &&
    !selectionChanged &&
    (Boolean(onRetry) ||
      lastSubmitted?.kind === "upload" ||
      displayedSelected instanceof File);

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
                onSave={saveCrop}
              />
            </div>
          ) : (
            <FileInput
              className={styles.photoInput}
              label={name}
              labels={photoLabels}
              fallbackAppearance="filled"
              maxSize={maxSize}
              value={displayedSelected}
              disabled={saving}
              size={compact ? "phone" : "desktop"}
              hideRemove={Boolean(
                photo && !(displayedSelected instanceof File),
              )}
              progress={isUploading ? (save.progress ?? 0) : undefined}
              indeterminate={
                isUploading
                  ? (save.indeterminate ?? save.progress === undefined)
                  : undefined
              }
              onRetry={
                canRetry
                  ? () => {
                      if (lastSubmitted?.kind === "remove") {
                        onSave(null);
                        return;
                      }
                      const file =
                        lastSubmitted?.kind === "upload"
                          ? lastSubmitted.file
                          : displayedSelected instanceof File
                            ? displayedSelected
                            : undefined;
                      if (file) onSave(file);
                      else onRetry?.();
                    }
                  : undefined
              }
              error={message}
              onValueChange={(next) => {
                setSelected(next);
                setLastSubmitted(undefined);
                setSelectionChanged(true);
              }}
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
          {saving && !isUploading && (
            <p className={styles.saveMessage} role="status">
              {t("web.account.profile.photo.saving")}
            </p>
          )}
          {crop && cropMessage && (
            <Notice role="alert" tone="danger">
              {cropMessage}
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
                  setSelectionChanged(false);
                  setLastSubmitted({ kind: "remove" });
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
