import { ArrowUpRight, Film, Image } from "lucide-react";
import { Icon } from "../../../icon";
import styles from "./cover.module.css";

export type FileKind =
  | "document"
  | "email"
  | "sheet"
  | "link"
  | "deck"
  | "image"
  | "video"
  | "pdf"
  | "archive";

export type FileCoverPreview = {
  kind: FileKind;
  preview?: "none" | "scanning";
  draft?: boolean;
  image?: string;
  monogram?: string;
  excerpt?: readonly string[];
};

function Lines() {
  return (
    <span className={styles.lines}>
      <i />
      <i />
      <i />
    </span>
  );
}

function Sheet() {
  return (
    <span className={styles.sheet}>
      {Array.from({ length: 6 }, (_, row) => (
        <span className={styles.sheetRow} key={row}>
          <i />
          <i />
          <i />
          <i />
        </span>
      ))}
    </span>
  );
}

function ObjectView({ file }: { file: FileCoverPreview }) {
  if (file.preview && file.kind !== "archive") {
    return (
      <span className={styles.unavailable}>
        <span className={styles.page}>
          <Lines />
        </span>
      </span>
    );
  }

  switch (file.kind) {
    case "document":
    case "pdf":
      return (
        <span className={styles.page}>
          {file.kind === "pdf" && <span className={styles.fold} />}
          <Lines />
        </span>
      );
    case "email":
      return (
        <span className={styles.email}>
          <i className={styles.sender} />
          {file.excerpt?.length ? (
            <span className={styles.mailExcerpt}>
              {file.excerpt.map((line, index) => (
                <span key={index} dir="auto">
                  {line}
                </span>
              ))}
            </span>
          ) : (
            <span className={styles.mailCopy}>
              <i />
              <i />
            </span>
          )}
        </span>
      );
    case "deck":
      return (
        <span className={styles.deck}>
          <span className={styles.slide}>
            <i />
            <i />
            <i />
          </span>
        </span>
      );
    case "sheet":
      return <Sheet />;
    case "image":
      return file.image ? (
        <img className={styles.media} src={file.image} alt="" />
      ) : (
        <span className={styles.mediaPlaceholder}>
          <Icon icon={Image} />
        </span>
      );
    case "video":
      return (
        <>
          {file.image ? (
            <img className={styles.media} src={file.image} alt="" />
          ) : (
            <span className={styles.mediaPlaceholder}>
              <Icon icon={Film} />
            </span>
          )}
          <span className={styles.play} />
        </>
      );
    case "link":
      return (
        <span className={styles.site}>
          {file.monogram ?? <Icon icon={ArrowUpRight} />}
        </span>
      );
    case "archive":
      return (
        <span className={styles.archive}>
          <i />
        </span>
      );
  }
}

export function FileCover({
  file,
  wide,
}: {
  file: FileCoverPreview;
  wide: boolean;
}) {
  return (
    <span
      aria-hidden="true"
      className={styles.cover}
      data-kind={file.kind}
      data-preview={file.preview}
      data-draft={file.draft || undefined}
      data-wide={wide || undefined}
    >
      <ObjectView file={file} />
      {!file.preview &&
      (file.kind === "document" || file.kind === "pdf") &&
      file.excerpt?.length ? (
        <span className={styles.excerpt}>
          {file.excerpt.map((line, index) => (
            <span key={index} dir="auto">
              {line}
            </span>
          ))}
        </span>
      ) : null}
    </span>
  );
}
