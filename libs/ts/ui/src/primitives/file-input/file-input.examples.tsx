import { useEffect, useState } from "react";
import { assetUrl } from "../../brand/asset-url";
import { Button } from "../button";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogFooter,
  DialogTitle,
  DialogTrigger,
} from "../dialog";
import {
  FileInput,
  defaultImageMaxSize,
  type FileInputErrors,
  type FileInputImage,
  type FileInputLogoLabels,
  type FileInputPhotoLabels,
} from "./index";
import samplePhoto from "./fixtures/sample-photo.webp";
import styles from "./file-input-stories.module.css";

const sample = {
  src: assetUrl(samplePhoto),
  name: "sample-photo.webp",
  size: 18570,
};
const uploadMs = 1200;
const fileRule = "PNG, JPG or WebP, up to 5 MB.";
const fileKinds: Readonly<Record<string, string | undefined>> = {
  bmp: "BMP",
  csv: "CSV",
  doc: "Word",
  docx: "Word",
  gif: "GIF",
  heic: "HEIC",
  heif: "HEIF",
  key: "Keynote",
  mov: "video",
  mp4: "MP4",
  pdf: "PDF",
  ppt: "PowerPoint",
  pptx: "PowerPoint",
  svg: "SVG",
  tif: "TIFF",
  tiff: "TIFF",
  txt: "text",
  xls: "Excel",
  xlsx: "Excel",
  zip: "ZIP",
};

function withArticle(kind: string) {
  // Initialisms take the article of their first letter's name: "an MP4", "a PDF".
  const vowelSound = /^[A-Z0-9]{2,}$/.test(kind)
    ? /^[AEFHILMNORSX]/.test(kind)
    : /^[aeiou]/i.test(kind);
  return `${vowelSound ? "an" : "a"} ${kind}`;
}

const errors: FileInputErrors = {
  tooLarge: ({ name, size, limit }) =>
    `${name} is ${size}. Use one up to ${limit}.`,
  notImage: ({ name }) => `${name} isn't a photo. Use PNG, JPG or WebP.`,
  wrongType: ({ name, extension }) =>
    `${name} is ${withArticle(fileKinds[extension] ?? extension.toUpperCase())} file. Use PNG, JPG or WebP.`,
  unreadable: ({ name }) => `${name} couldn't be read. Try another file.`,
};

export const photoLabels: FileInputPhotoLabels = {
  upload: "Upload photo",
  replace: "Replace",
  remove: "Remove",
  removeAriaLabel: (name) => `Remove ${name}`,
  retry: "Send again",
  retryAriaLabel: (name) => `Send again, ${name}`,
  moreActions: (name) => `More actions for ${name}`,
  uploading: "Sending",
  uploadingFile: (name) => `Sending ${name}`,
  progress: "Upload progress",
  hint: fileRule,
  dropHint: "Drop to upload",
  errors,
};

const logoLabels: FileInputLogoLabels = {
  drop: "Drop a logo here, or",
  dropOver: "Drop to upload your logo, or",
  choose: "choose a file",
  remove: "Remove",
  removeAriaLabel: (name) => `Remove ${name}`,
  retry: "Send again",
  retryAriaLabel: (name) => `Send again, ${name}`,
  moreActions: (name) => `More actions for ${name}`,
  uploading: "Sending",
  progress: "Upload progress",
  hint: `Square works best. ${fileRule}`,
  errors,
};

function useUploadExample(
  initial: FileInputImage | null,
  initialProgress?: number,
) {
  const [image, setImage] = useState(initial);
  const [progress, setProgress] = useState(initialProgress);
  const [upload, setUpload] = useState<FileInputImage | null>(null);

  useEffect(() => {
    if (!upload) return;
    const start = performance.now();
    let frame = requestAnimationFrame(update);

    function update(now: number) {
      const fraction = Math.min(1, (now - start) / uploadMs);
      if (fraction === 1) {
        setProgress(undefined);
        setUpload(null);
      } else {
        setProgress(1 - (1 - fraction) ** 2);
        frame = requestAnimationFrame(update);
      }
    }

    return () => {
      cancelAnimationFrame(frame);
    };
  }, [upload]);

  function choose(next: FileInputImage | null) {
    setImage(next);
    setProgress(next ? 0 : undefined);
    setUpload(next);
  }

  return { image, progress, choose };
}

export interface PhotoExampleProps {
  label?: string;
  size?: "desktop" | "phone";
  state?: "uploading" | "uploaded";
  indeterminate?: boolean;
  initialError?: string;
  retryable?: boolean;
  disabled?: boolean;
}

export function PhotoExample({
  label = "Elena Ortiz",
  size = "desktop",
  state,
  indeterminate,
  initialError,
  retryable,
  disabled,
}: PhotoExampleProps) {
  const { image, progress, choose } = useUploadExample(
    state ? sample : null,
    state === "uploading" ? 0.62 : undefined,
  );
  const [error, setError] = useState(initialError);

  function change(next: FileInputImage | null) {
    setError(undefined);
    choose(next);
  }

  return (
    <FileInput
      variant="photo"
      labels={photoLabels}
      label={label}
      size={size}
      value={image}
      progress={progress}
      indeterminate={indeterminate}
      onRetry={
        retryable
          ? () => {
              setError(undefined);
              if (image) choose(image);
            }
          : undefined
      }
      error={error}
      disabled={disabled}
      onValueChange={change}
      emptyAction={
        <Button
          variant="ghost"
          onClick={() => {
            change(sample);
          }}
        >
          Try a sample
        </Button>
      }
      renderAdjust={({ src }) => (
        <Dialog>
          <DialogTrigger render={<Button variant="ghost" />}>
            Adjust
          </DialogTrigger>
          <DialogContent>
            <DialogTitle>Adjust photo</DialogTitle>
            <img className={styles.adjustPreview} src={src} alt={label} />
            <DialogFooter>
              <DialogClose render={<Button />}>Close</DialogClose>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      )}
    />
  );
}

function useLogoFixture(worst: boolean) {
  const [fixture, setFixture] = useState<FileInputImage | null>(null);

  useEffect(() => {
    const root = document.documentElement;
    function load() {
      const theme = getComputedStyle(root);
      const background = theme.getPropertyValue("--color-inverse-surface");
      const foreground = theme.getPropertyValue("--color-inverse-on-surface");
      const mark = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" fill="${background}"/><path d="M19 47 32 17 45 47M24.5 37h15" fill="none" stroke="${foreground}" stroke-width="6" stroke-linecap="round" stroke-linejoin="round"/></svg>`;
      setFixture({
        src: `data:image/svg+xml,${encodeURIComponent(mark)}`,
        name: worst
          ? "rowanfield-corporation-brand-refresh-2026-primary-logo-full-color-on-transparent.png"
          : "rowanfield-logo.png",
        size: worst ? defaultImageMaxSize : 48 * 1024,
      });
    }
    load();
    const changes = new MutationObserver(load);
    changes.observe(root, {
      attributes: true,
      attributeFilter: ["data-theme"],
    });
    return () => {
      changes.disconnect();
    };
  }, [worst]);

  return fixture;
}

interface LogoExampleProps {
  state?: "uploaded" | "uploading";
  indeterminate?: boolean;
  size?: "desktop" | "phone";
  initialError?: string;
  retryable?: boolean;
  customLabels?: Partial<FileInputLogoLabels>;
  worst?: boolean;
  disabled?: boolean;
}

export function LogoExample({
  state,
  indeterminate,
  size,
  initialError,
  retryable,
  customLabels,
  worst = false,
  disabled,
}: LogoExampleProps) {
  const fixture = useLogoFixture(worst);
  const { image, progress, choose } = useUploadExample(
    null,
    state === "uploading" ? 0.62 : undefined,
  );
  const [error, setError] = useState(initialError);
  const [replaced, setReplaced] = useState(false);
  const activeImage = state && !replaced ? fixture : image;

  return (
    <FileInput
      variant="logo"
      labels={customLabels ? { ...logoLabels, ...customLabels } : logoLabels}
      label="Logo"
      size={size}
      value={activeImage}
      progress={progress}
      indeterminate={indeterminate}
      onRetry={
        retryable
          ? () => {
              setError(undefined);
              if (activeImage) choose(activeImage);
            }
          : undefined
      }
      error={error}
      disabled={disabled}
      onValueChange={(next) => {
        setError(undefined);
        setReplaced(true);
        choose(next);
      }}
    />
  );
}
