"use client";

import { useTranslations } from "#translator";
import {
  FileInput as UiFileInput,
  FileInputDropzone as UiFileInputDropzone,
  FileInputTrigger as UiFileInputTrigger,
  type FileInputValueChangeDetails,
  type FileRejection,
} from "@ui-sdk/react/file-input";
import { CircleAlert, ImageIcon, Upload } from "lucide-react";
import {
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ComponentProps,
  type ReactNode,
} from "react";
import { useFormats, type Formats } from "../../format";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import { Avatar, AvatarFallback } from "../avatar";
import { Button } from "../button";
import { VisuallyHidden } from "../visually-hidden";
import styles from "./file-input.module.css";

export type FileInputImage = File | { src: string; name: string; size: number };

export interface FileInputPreview {
  image: FileInputImage;
  src: string;
}

/** Sentences shown when the input rejects a file; each receives the chosen file's name. */
export interface FileInputErrors {
  /** `size` and `limit` are the exact file size and maximum, formatted for display. */
  tooLarge: (file: { name: string; size: string; limit: string }) => string;
  /** The file isn't a PNG, JPEG or WebP image, and its name has no extension or an image one. */
  notImage: (file: { name: string }) => string;
  /** The file's lowercase extension, such as "key" or "pdf", names another kind of file. */
  wrongType: (file: { name: string; extension: string }) => string;
  /** The image's data can't be decoded. */
  unreadable: (file: { name: string }) => string;
}

interface FileInputSharedLabels {
  /** The file rule below the action. */
  hint: string;
  remove: string;
  /** Shown while the caller uploads the selected image. */
  uploading: string;
  /** The accessible name of the upload progress bar. */
  progress: string;
  errors: FileInputErrors;
}

export interface FileInputPhotoLabels extends FileInputSharedLabels {
  upload: string;
  replace: string;
  /** The hint while a file is dragged over the photo. */
  dropHint: string;
  /** The hint while the named photo uploads. */
  uploadingFile: (name: string) => string;
}

export interface FileInputLogoLabels extends FileInputSharedLabels {
  /** The zone's prompt, followed by `choose`. */
  drop: string;
  /** The zone's prompt while a file is dragged over it. */
  dropOver: string;
  /** The highlighted end of the zone's prompt. */
  choose: string;
}

type FileInputSharedProps = Omit<
  ComponentProps<typeof UiFileInput>,
  | "accept"
  | "children"
  | "className"
  | "defaultValue"
  | "directory"
  | "maxFiles"
  | "maxSize"
  | "minSize"
  | "multiple"
  | "onReject"
  | "onValueChange"
  | "validate"
  | "value"
> & {
  className?: string;
  label: string;
  value?: FileInputImage | null;
  defaultValue?: FileInputImage | null;
  onValueChange?: (image: FileInputImage | null) => void;
  /** Maximum file size in bytes. Defaults to 5,000,000 bytes. */
  maxSize?: number;
  /** A fraction from 0 to 1 while the caller is uploading the selected image. */
  progress?: number;
  error?: string;
};

export type FileInputProps = FileInputSharedProps &
  (
    | {
        variant?: "photo";
        labels: FileInputPhotoLabels;
        size?: "desktop" | "phone";
        fallbackAppearance?: "hollow" | "filled";
        emptyAction?: ReactNode;
        renderAdjust?: (preview: FileInputPreview) => ReactNode;
      }
    | {
        variant: "logo";
        labels: FileInputLogoLabels;
        size?: never;
        fallbackAppearance?: never;
        emptyAction?: never;
        renderAdjust?: never;
      }
  );

const megabyte = 1024 * 1024;
export const defaultImageMaxSize = 5_000_000;
const imageTypes = ["image/png", "image/jpeg", "image/webp"];
const imageExtensions = ["png", "jpg", "jpeg", "webp"];
const accept = [
  ...imageTypes,
  ...imageExtensions.map((extension) => `.${extension}`),
];
const graphemes = new Intl.Segmenter(undefined, { granularity: "grapheme" });

function fileExtension(file: File) {
  return file.name.match(/\.([a-z0-9]+)$/i)?.[1]?.toLowerCase();
}

function fileSize(formats: Formats, bytes: number) {
  return formats.size(
    bytes < megabyte ? Math.max(1024, Math.round(bytes / 1024) * 1024) : bytes,
  );
}

function fileError(
  formats: Formats,
  errors: FileInputErrors,
  { file, reasons }: FileRejection,
  maxSize: number,
) {
  const { name } = file;
  if (!reasons.includes("file-type")) {
    return errors.tooLarge({
      name,
      size: formats.decimalSize(file.size, "exact"),
      limit: formats.decimalSize(maxSize, "exact"),
    });
  }
  const extension = fileExtension(file);
  if (!extension || imageExtensions.includes(extension)) {
    return errors.notImage({ name });
  }
  return errors.wrongType({ name, extension });
}

type FileInputRejectionDetails = Parameters<
  NonNullable<ComponentProps<typeof UiFileInput>["onReject"]>
>[1];

function firstEventFile(
  details: FileInputValueChangeDetails | FileInputRejectionDetails,
) {
  if (details.reason === "drop") return details.event?.dataTransfer?.files[0];
  if (details.reason === "paste") return details.event?.clipboardData?.files[0];
  if (
    details.reason === "picker" &&
    details.event?.target instanceof HTMLInputElement
  ) {
    return details.event.target.files?.[0];
  }
}

function usePreview(image: FileInputImage | null) {
  const [preview, setPreview] = useState<{ file: File; src?: string }>();
  useEffect(() => {
    if (!image || "src" in image) return;
    const src = URL.createObjectURL(image);
    const candidate = new Image();
    candidate.src = src;
    let active = true;
    void candidate.decode().then(
      () => {
        if (active) setPreview({ file: image, src });
      },
      () => {
        if (active) setPreview({ file: image });
      },
    );
    return () => {
      active = false;
      URL.revokeObjectURL(src);
    };
  }, [image]);

  if (!image) return {};
  if ("src" in image) return { src: image.src };
  return preview?.file === image
    ? { src: preview.src, unreadable: !preview.src }
    : {};
}

type FileInputTriggerProps = Omit<
  ComponentProps<typeof UiFileInputTrigger>,
  "className"
> & { className?: string };

function FileInputTrigger({ className, ...props }: FileInputTriggerProps) {
  return (
    <UiFileInputTrigger {...props} className={cx(styles.trigger, className)} />
  );
}

type FileInputDropzoneProps = Omit<
  ComponentProps<typeof UiFileInputDropzone>,
  "className"
> & { className?: string };

function FileInputDropzone({ className, ...props }: FileInputDropzoneProps) {
  return (
    <UiFileInputDropzone
      {...props}
      className={cx(styles.dropzone, className)}
    />
  );
}

function PhotoProgress({
  label,
  progress,
}: {
  label: string;
  progress: number;
}) {
  return (
    <>
      <VisuallyHidden>
        <progress aria-label={label} max={1} value={progress} />
      </VisuallyHidden>
      <svg className={styles.ring} aria-hidden="true">
        <circle cx="50%" cy="50%" />
        {progress > 0 && (
          <circle
            className={styles.ringValue}
            cx="50%"
            cy="50%"
            pathLength="100"
            strokeDasharray={`${String(progress * 100)} 100`}
          />
        )}
      </svg>
    </>
  );
}

export function FileInput({
  className,
  fallbackAppearance,
  variant,
  labels,
  label,
  value,
  defaultValue = null,
  onValueChange,
  maxSize = defaultImageMaxSize,
  disabled,
  progress,
  error,
  onFocusCapture,
  size,
  emptyAction,
  renderAdjust,
  ...props
}: FileInputProps) {
  const t = useTranslations();
  const formats = useFormats();
  const [uncontrolledImage, setUncontrolledImage] = useState(defaultValue);
  const image = value === undefined ? uncontrolledImage : value;
  const [rejection, setRejection] = useState({ image, message: "" });
  if (rejection.image !== image) setRejection({ image, message: "" });
  const { src, unreadable } = usePreview(image);
  const message =
    error ||
    (rejection.image === image ? rejection.message : "") ||
    (image && unreadable ? labels.errors.unreadable({ name: image.name }) : "");
  const uploading = progress !== undefined && Boolean(image) && !message;
  const fraction = Math.min(1, Math.max(0, progress ?? 0));
  const ready = Boolean(image && !uploading && !message);
  const logoRow = variant === "logo" && (ready || uploading);
  const hintId = useId();
  const labelId = useId();
  const errorId = useId();
  const describedBy = message && variant !== "logo" ? errorId : hintId;
  const primaryAction = useRef<HTMLButtonElement>(null);
  const focusedAction = useRef<HTMLElement>(null);
  const selection = useRef(0);
  const reportValueChange = useRef(onValueChange);
  // A rejected replacement leaves the committed file available for submission.
  const files = image && !("src" in image) && !unreadable ? [image] : [];

  useLayoutEffect(() => {
    reportValueChange.current = onValueChange;
  }, [onValueChange]);

  useLayoutEffect(() => {
    return () => {
      selection.current += 1;
    };
  }, [value, image, disabled, uploading, variant]);

  useLayoutEffect(() => {
    const last = focusedAction.current;
    if (!last || last.isConnected || !primaryAction.current) return;
    focusedAction.current = null;
    if (last.ownerDocument.activeElement === last.ownerDocument.body) {
      primaryAction.current.focus({ preventScroll: true });
    }
  }, [logoRow, message, ready, uploading]);

  function changeImage(next: FileInputImage | null) {
    selection.current += 1;
    setRejection({ image, message: "" });
    if (value === undefined) setUncontrolledImage(next);
    reportValueChange.current?.(next);
  }

  function rejectImage(message: string) {
    selection.current += 1;
    setRejection({ image, message });
  }

  function rejectFile(
    rejected: FileRejection[],
    details: FileInputRejectionDetails,
  ) {
    const first = firstEventFile(details);
    const rejectedChoice = rejected.find(
      ({ file, reasons }) =>
        (!first || file === first) &&
        reasons.some((reason) => reason !== "too-many-files"),
    );
    if (!uploading && rejectedChoice) {
      rejectImage(fileError(formats, labels.errors, rejectedChoice, maxSize));
    }
  }

  function selectImage(file: File) {
    const current = ++selection.current;
    void createImageBitmap(file).then(
      (bitmap) => {
        bitmap.close();
        if (selection.current === current) changeImage(file);
      },
      () => {
        if (selection.current === current) {
          rejectImage(labels.errors.unreadable({ name: file.name }));
        }
      },
    );
  }

  const remove = (
    <Button
      ref={logoRow ? primaryAction : undefined}
      variant="ghost"
      size={variant === "logo" ? "sm" : "md"}
      disabled={disabled}
      onClick={() => {
        changeImage(null);
      }}
    >
      {labels.remove}
    </Button>
  );

  return (
    <UiFileInput
      {...props}
      className={cx(styles.root, className)}
      data-variant={variant ?? "photo"}
      data-size={size}
      data-busy={uploading ? "" : undefined}
      value={files}
      accept={accept}
      maxSize={maxSize}
      disabled={disabled}
      validate={(file) =>
        file.type && !imageTypes.includes(file.type) ? "file-type" : null
      }
      onValueChange={([file], details) => {
        if (details.reason === "reset") {
          changeImage(defaultValue);
          return;
        }
        if (!file) {
          changeImage(null);
          return;
        }
        details.cancel();
        if (variant !== "logo" && uploading) return;
        // The drop picks the first file, even when the SDK accepts a later one.
        const first = firstEventFile(details);
        if (!first || first === file) selectImage(file);
      }}
      onReject={rejectFile}
      onFocusCapture={(event) => {
        if (event.target instanceof HTMLElement)
          focusedAction.current = event.target;
        onFocusCapture?.(event);
      }}
    >
      {(state) => (
        <FileInputDropzone
          className={variant === "logo" ? undefined : styles.photo}
        >
          {({ dragging }) => {
            const over = dragging && !uploading;
            const hint = (
              <p id={hintId} className={styles.hint} aria-live="polite">
                {variant === "logo"
                  ? labels.hint
                  : over
                    ? labels.dropHint
                    : uploading && image
                      ? labels.uploadingFile(image.name)
                      : labels.hint}
              </p>
            );
            const alert = (
              <p id={errorId} role="alert" className={styles.error}>
                {message && (
                  <>
                    <Icon icon={CircleAlert} className={styles.errorIcon} />
                    <span>{message}</span>
                  </>
                )}
              </p>
            );
            const preview = image && src && !message && (
              <img
                className={styles.image}
                src={src}
                alt=""
                onError={() => {
                  setRejection({
                    image,
                    message: labels.errors.unreadable({ name: image.name }),
                  });
                }}
              />
            );

            if (variant === "logo") {
              return (
                <>
                  <p className={styles.logoLabel} id={labelId}>
                    {label}
                  </p>
                  {logoRow && image ? (
                    <div className={styles.logoRow}>
                      <span className={styles.thumb}>
                        {preview || <Icon icon={ImageIcon} />}
                      </span>
                      <span className={styles.filename}>
                        <b>{image.name}</b>
                        <small>
                          {uploading
                            ? labels.uploading
                            : fileSize(formats, image.size)}
                        </small>
                      </span>
                      {remove}
                      {uploading && (
                        <progress
                          className={styles.bar}
                          aria-label={labels.progress}
                          max={1}
                          value={fraction}
                        />
                      )}
                    </div>
                  ) : (
                    <FileInputTrigger
                      {...nativeFocusOriginProps}
                      ref={primaryAction}
                      className={styles.zone}
                      aria-describedby={
                        message
                          ? `${labelId} ${hintId} ${errorId}`
                          : `${labelId} ${hintId}`
                      }
                      aria-invalid={message ? true : undefined}
                    >
                      <span className={styles.zoneIcon}>
                        <Icon icon={Upload} className={styles.logoUploadIcon} />
                      </span>
                      <span>
                        {t.rich("ui.primitives.fileInput.dropPrompt", {
                          prompt: over ? labels.dropOver : labels.drop,
                          choose: labels.choose,
                          highlight: (chunks) => (
                            <span className={styles.choose}>{chunks}</span>
                          ),
                        })}
                      </span>
                    </FileInputTrigger>
                  )}
                  {hint}
                  {alert}
                </>
              );
            }

            return (
              <>
                <div className={styles.circle}>
                  {over ? (
                    <span className={styles.dropIcon}>
                      <Icon icon={Upload} size="md" />
                    </span>
                  ) : (
                    preview || (
                      <Avatar
                        variant={
                          fallbackAppearance === "filled" ? "default" : "hollow"
                        }
                        className={styles.avatar}
                        aria-hidden="true"
                      >
                        <AvatarFallback>
                          {
                            graphemes
                              .segment(label.trim())
                              [Symbol.iterator]()
                              .next().value?.segment
                          }
                        </AvatarFallback>
                      </Avatar>
                    )
                  )}
                  {uploading && (
                    <PhotoProgress
                      label={labels.progress}
                      progress={fraction}
                    />
                  )}
                </div>
                <div className={styles.side}>
                  <p className={styles.person} id={labelId}>
                    {label}
                  </p>
                  <div className={styles.actions}>
                    <FileInputTrigger
                      ref={primaryAction}
                      render={
                        <Button
                          leadingIcon={ready ? undefined : Upload}
                          disabled={state.disabled || uploading}
                          focusableWhenDisabled={uploading}
                        />
                      }
                      aria-describedby={describedBy}
                      aria-invalid={message ? true : undefined}
                      aria-busy={uploading || undefined}
                    >
                      {uploading
                        ? labels.uploading
                        : ready
                          ? labels.replace
                          : labels.upload}
                    </FileInputTrigger>
                    {ready && image && src && !state.disabled
                      ? renderAdjust?.({ image, src })
                      : null}
                    {ready && remove}
                    {!ready && !uploading && !state.disabled && emptyAction}
                  </div>
                  {(!message || over) && hint}
                  {alert}
                </div>
              </>
            );
          }}
        </FileInputDropzone>
      )}
    </UiFileInput>
  );
}
