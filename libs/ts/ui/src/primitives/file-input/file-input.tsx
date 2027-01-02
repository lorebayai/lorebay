"use client";

import { useTranslations } from "#translator";
import {
  FileInput as UiFileInput,
  FileInputDropzone as UiFileInputDropzone,
  FileInputTrigger as UiFileInputTrigger,
  type FileInputValueChangeDetails,
  type FileRejection,
} from "@ui-sdk/react/file-input";
import { CircleAlert, Ellipsis, ImageIcon, Upload, X } from "lucide-react";
import {
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type ComponentProps,
  type ReactNode,
} from "react";
import { useFormats, type Formats } from "../../format";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import { Avatar, AvatarFallback } from "../avatar";
import { Button } from "../button";
import {
  Drawer,
  DrawerBackdrop,
  DrawerContent,
  DrawerDescription,
  DrawerTitle,
  DrawerTrigger,
} from "../drawer";
import { IconButton } from "../icon-button";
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
  removeAriaLabel?: (name: string) => string;
  retry?: string;
  retryAriaLabel?: (name: string) => string;
  moreActions?: (name: string) => string;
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
  /** Shows animated progress without a percentage when total size isn't reported. */
  indeterminate?: boolean;
  onRetry?: () => void;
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
        hideRemove?: boolean;
        renderAdjust?: (preview: FileInputPreview) => ReactNode;
      }
    | {
        variant: "logo";
        labels: FileInputLogoLabels;
        size?: "desktop" | "phone";
        fallbackAppearance?: never;
        emptyAction?: never;
        hideRemove?: never;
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
  indeterminate,
}: {
  label: string;
  progress: number;
  indeterminate: boolean;
}) {
  return (
    <>
      <VisuallyHidden>
        <progress
          aria-label={label}
          max={1}
          value={indeterminate ? undefined : progress}
        />
      </VisuallyHidden>
      <svg
        className={styles.ring}
        data-indeterminate={indeterminate || undefined}
        aria-hidden="true"
      >
        <circle cx="50%" cy="50%" />
        {(indeterminate || progress > 0) && (
          <circle
            className={styles.ringValue}
            cx="50%"
            cy="50%"
            pathLength="100"
            strokeDasharray={
              indeterminate ? "28 72" : `${String(progress * 100)} 100`
            }
          />
        )}
      </svg>
    </>
  );
}

const narrowQuery = "(width < 640px)";

function subscribeNarrow(listener: () => void) {
  const media = window.matchMedia(narrowQuery);
  media.addEventListener("change", listener);
  return () => {
    media.removeEventListener("change", listener);
  };
}

function useIsNarrow() {
  return useSyncExternalStore(
    subscribeNarrow,
    () => window.matchMedia(narrowQuery).matches,
    () => false,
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
  indeterminate = false,
  onRetry,
  error,
  onFocusCapture,
  size,
  emptyAction,
  hideRemove = false,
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
  const clientMessage =
    (rejection.image === image ? rejection.message : "") ||
    (image && unreadable ? labels.errors.unreadable({ name: image.name }) : "");
  const message = error || clientMessage;
  const hasImage = Boolean(image && !unreadable);
  const uploading = progress !== undefined && hasImage && !message;
  const fraction = Math.min(1, Math.max(0, progress ?? 0));
  const ready = hasImage && !uploading;
  const logoRow = variant === "logo" && hasImage;
  const logoCallerError = logoRow && Boolean(error);
  const bottomMessage = logoCallerError ? clientMessage : message;
  const isNarrow = useIsNarrow();
  const phoneLogo =
    variant === "logo" &&
    (size === "phone" || (size === undefined && isNarrow));
  const hintId = useId();
  const labelId = useId();
  const errorId = useId();
  const rowNameId = useId();
  const describedBy = bottomMessage && variant !== "logo" ? errorId : hintId;
  const primaryAction = useRef<HTMLButtonElement>(null);
  const logoRowRef = useRef<HTMLDivElement>(null);
  const focusedAction = useRef<HTMLElement>(null);
  const selection = useRef(0);
  const reportValueChange = useRef(onValueChange);
  const [sheetOpen, setSheetOpen] = useState(false);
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
    if (!last || last.isConnected) return;
    focusedAction.current = null;
    if (last.ownerDocument.activeElement === last.ownerDocument.body) {
      if (variant === "logo" && uploading) {
        logoRowRef.current?.focus({ preventScroll: true });
      } else {
        primaryAction.current?.focus({ preventScroll: true });
      }
    }
  }, [logoRow, message, ready, uploading, variant]);

  function changeImage(next: FileInputImage | null) {
    selection.current += 1;
    setRejection({ image, message: "" });
    setSheetOpen(false);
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
      size="md"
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
                    : labels.hint}
              </p>
            );
            const alert = (
              <p id={errorId} role="alert" className={styles.error}>
                {bottomMessage && (
                  <>
                    <Icon icon={CircleAlert} className={styles.errorIcon} />
                    <span>{bottomMessage}</span>
                  </>
                )}
              </p>
            );
            const preview = image && src && !unreadable && (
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
              const rowStatus = error
                ? error
                : uploading
                  ? labels.uploading
                  : image
                    ? fileSize(formats, image.size)
                    : undefined;
              const rowRetryLabel = labels.retry;
              const canRetry = Boolean(error && onRetry && rowRetryLabel);
              return (
                <>
                  <p className={styles.logoLabel} id={labelId}>
                    {label}
                  </p>
                  {logoRow && image ? (
                    <div
                      ref={logoRowRef}
                      className={styles.logoRow}
                      data-phone={phoneLogo || undefined}
                      data-has-action={(!phoneLogo && canRetry) || undefined}
                      tabIndex={-1}
                    >
                      <span className={styles.thumb} aria-hidden="true">
                        {preview || <Icon icon={ImageIcon} />}
                      </span>
                      <span className={styles.filename}>
                        <bdi id={rowNameId} className={styles.rowName}>
                          {image.name}
                        </bdi>
                        {rowStatus && (
                          <span
                            className={cx(
                              styles.rowStatus,
                              Boolean(error) && styles.rowError,
                            )}
                            role={error ? "alert" : undefined}
                          >
                            {error && (
                              <VisuallyHidden>
                                <bdi>{image.name}</bdi>{" "}
                              </VisuallyHidden>
                            )}
                            <span>{rowStatus}</span>
                          </span>
                        )}
                      </span>
                      {!uploading &&
                        (phoneLogo ? (
                          <Drawer
                            side="bottom"
                            open={sheetOpen}
                            onOpenChange={setSheetOpen}
                          >
                            <DrawerTrigger
                              render={
                                <button
                                  type="button"
                                  tabIndex={-1}
                                  className={styles.rowOpen}
                                  aria-labelledby={rowNameId}
                                  disabled={disabled}
                                />
                              }
                            />
                            <DrawerTrigger
                              render={
                                <IconButton
                                  ref={primaryAction}
                                  className={styles.rowEnd}
                                  icon={Ellipsis}
                                  size="touch"
                                  disabled={disabled}
                                  label={
                                    labels.moreActions?.(image.name) ??
                                    labels.remove
                                  }
                                />
                              }
                            />
                            <DrawerBackdrop />
                            <DrawerContent className={styles.logoSheet}>
                              <span
                                className={styles.sheetGrip}
                                aria-hidden="true"
                              />
                              <div className={styles.sheetHead}>
                                <span
                                  className={styles.thumb}
                                  aria-hidden="true"
                                >
                                  {preview || <Icon icon={ImageIcon} />}
                                </span>
                                <div className={styles.sheetCopy}>
                                  <DrawerTitle>
                                    <bdi>{image.name}</bdi>
                                  </DrawerTitle>
                                  {rowStatus && (
                                    <DrawerDescription
                                      className={cx(
                                        styles.sheetReason,
                                        Boolean(error) && styles.rowError,
                                      )}
                                    >
                                      {rowStatus}
                                    </DrawerDescription>
                                  )}
                                </div>
                              </div>
                              <div className={styles.sheetActions}>
                                {canRetry && (
                                  <Button
                                    variant="primary"
                                    size="touch"
                                    aria-label={labels.retryAriaLabel?.(
                                      image.name,
                                    )}
                                    onClick={() => {
                                      setSheetOpen(false);
                                      onRetry?.();
                                    }}
                                  >
                                    {rowRetryLabel}
                                  </Button>
                                )}
                                <Button
                                  variant="secondary"
                                  size="touch"
                                  aria-label={labels.removeAriaLabel?.(
                                    image.name,
                                  )}
                                  onClick={() => {
                                    changeImage(null);
                                  }}
                                >
                                  {labels.remove}
                                </Button>
                              </div>
                            </DrawerContent>
                          </Drawer>
                        ) : (
                          <>
                            {canRetry && (
                              <Button
                                className={styles.rowAction}
                                variant="secondary"
                                disabled={disabled}
                                aria-label={labels.retryAriaLabel?.(image.name)}
                                onClick={onRetry}
                              >
                                {rowRetryLabel}
                              </Button>
                            )}
                            <IconButton
                              ref={primaryAction}
                              className={styles.rowEnd}
                              icon={X}
                              disabled={disabled}
                              label={
                                labels.removeAriaLabel?.(image.name) ??
                                labels.remove
                              }
                              onClick={() => {
                                changeImage(null);
                              }}
                            />
                          </>
                        ))}
                      {uploading && (
                        <div
                          className={styles.bar}
                          role="progressbar"
                          aria-label={labels.progress}
                          aria-valuenow={
                            indeterminate
                              ? undefined
                              : Math.round(fraction * 100)
                          }
                          data-indeterminate={indeterminate || undefined}
                        >
                          <span
                            className={styles.barFill}
                            style={
                              indeterminate
                                ? undefined
                                : { transform: `scaleX(${String(fraction)})` }
                            }
                          />
                        </div>
                      )}
                    </div>
                  ) : (
                    <FileInputTrigger
                      {...nativeFocusOriginProps}
                      ref={primaryAction}
                      className={styles.zone}
                      aria-describedby={
                        bottomMessage
                          ? `${labelId} ${hintId} ${errorId}`
                          : `${labelId} ${hintId}`
                      }
                      aria-invalid={bottomMessage ? true : undefined}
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
                      indeterminate={indeterminate}
                    />
                  )}
                </div>
                <div className={styles.side}>
                  <p className={styles.person} id={labelId}>
                    {label}
                  </p>
                  <div className={styles.actions} data-actions="">
                    {error && onRetry && labels.retry && !state.disabled && (
                      <Button
                        variant="primary"
                        aria-label={
                          image
                            ? labels.retryAriaLabel?.(image.name)
                            : undefined
                        }
                        onClick={onRetry}
                      >
                        {labels.retry}
                      </Button>
                    )}
                    <FileInputTrigger
                      ref={primaryAction}
                      render={
                        <Button
                          leadingIcon={ready || uploading ? undefined : Upload}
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
                    {ready && !hideRemove && remove}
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
