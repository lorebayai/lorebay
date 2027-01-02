"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import {
  ArchiveListingPreview,
  CodeLinesPreview,
  CutNotice,
  ImagePreview,
  MarkdownBlocksPreview,
  MarkdownSourceLines,
  PageImagePreview,
  TablePreview,
} from "@lorebay/ui/file-preview";
import { useFormats } from "@lorebay/ui/format";
import {
  useEffect,
  useEffectEvent,
  useState,
  useSyncExternalStore,
} from "react";
import {
  plainViewerRendition,
  previewPartUrl,
  type PlainFilePreview,
} from "../../../../api/previews";
import { fileExtension, formatDurationMs } from "../../../../file-kind";
import styles from "./file-view.module.css";

const reduceMotionQuery = "(prefers-reduced-motion: reduce)";
const animatedExtensions = new Set([".gif", ".png", ".webp"]);

function reducedMotion() {
  return (
    window.matchMedia(reduceMotionQuery).matches ||
    document.documentElement.dataset.motion === "reduce"
  );
}

function watchMotion(change: () => void) {
  const query = window.matchMedia(reduceMotionQuery);
  const observer = new MutationObserver(change);
  observer.observe(document.documentElement, {
    attributeFilter: ["data-motion"],
  });
  query.addEventListener("change", change);
  return () => {
    query.removeEventListener("change", change);
    observer.disconnect();
  };
}

export function plainPreviewState(data: PlainFilePreview) {
  if (data.text || data.listing || plainViewerRendition(data)) return "viewer";
  if (
    data.kind === "audio" &&
    data.preview?.state === "ready" &&
    data.preview.facts.duration_ms != null
  )
    return "audio";
  if (data.preview?.state === "preparing") return "preparing";
  return "fallback";
}

export type PlainPreviewActions = {
  source?: (signal: AbortSignal) => Promise<string>;
  renew?: () => Promise<boolean>;
};

function RenditionImage({
  src,
  alt,
  strip,
  renew,
  onFailure,
  onLoad,
}: {
  src: string;
  alt: string;
  strip?: boolean;
  renew?: PlainPreviewActions["renew"];
  onFailure: () => void;
  onLoad?: () => void;
}) {
  const [attempt, setAttempt] = useState<"first" | "retry" | "failed">("first");
  const [pending, setPending] = useState(false);
  if (attempt === "failed") return null;
  return (
    <img
      key={attempt}
      src={src}
      alt={alt}
      loading={strip ? "lazy" : undefined}
      onLoad={onLoad}
      onError={() => {
        if (pending) return;
        if (attempt === "first" && renew) {
          setPending(true);
          void renew().then((renewed) => {
            if (renewed) {
              setAttempt("retry");
              setPending(false);
            } else {
              setAttempt("failed");
              onFailure();
            }
          });
        } else {
          setAttempt("failed");
          onFailure();
        }
      }}
    />
  );
}

function TextPreview({
  text,
  source,
  hiddenCount,
  textOnlyFault,
}: {
  text: NonNullable<PlainFilePreview["text"]>;
  source?: PlainPreviewActions["source"];
  hiddenCount: number;
  textOnlyFault: boolean;
}) {
  const t = useTranslations();
  const [sourceOpen, setSourceOpen] = useState(false);
  const [showHidden, setShowHidden] = useState(false);
  const [raw, setRaw] = useState<string>();
  const [failed, setFailed] = useState(false);
  const load = useEffectEvent((signal: AbortSignal) => source?.(signal));
  useEffect(() => {
    if (!sourceOpen || raw !== undefined || failed) return;
    const controller = new AbortController();
    void load(controller.signal)?.then(
      (text) => {
        if (!controller.signal.aborted) setRaw(text);
      },
      () => {
        if (!controller.signal.aborted) setFailed(true);
      },
    );
    return () => {
      controller.abort();
    };
  }, [sourceOpen, raw, failed]);
  const countOnly = sourceOpen || text.form === "table";
  const firstBlock =
    text.form === "markdown" && !sourceOpen && (source || hiddenCount > 0)
      ? text.blocks[0]
      : undefined;
  const leadingHeading =
    firstBlock?.type === "heading" ? firstBlock : undefined;
  return (
    <div
      className={styles.plainPaper}
      data-markdown={text.form === "markdown" || undefined}
    >
      {textOnlyFault && (
        <p role="status">{t("web.files.plainPreview.loadFailed")}</p>
      )}
      <div
        className={
          text.form === "markdown" ? styles.markdownPreviewHead : undefined
        }
      >
        {leadingHeading && (
          <MarkdownBlocksPreview
            blocks={[leadingHeading]}
            showHidden={showHidden}
          />
        )}
        <div className={styles.previewTools}>
          {text.form === "lines" && text.language && <bdi>{text.language}</bdi>}
          {hiddenCount > 0 &&
            (countOnly ? (
              <span>
                {t("web.files.plainPreview.hiddenCount", {
                  count: hiddenCount,
                })}
              </span>
            ) : (
              <Button
                size="sm"
                variant="secondary"
                aria-pressed={showHidden}
                onClick={() => {
                  setShowHidden(!showHidden);
                }}
              >
                {showHidden
                  ? t("web.files.plainPreview.hideHidden", {
                      count: hiddenCount,
                    })
                  : t("web.files.plainPreview.showHidden", {
                      count: hiddenCount,
                    })}
              </Button>
            ))}
          {source && text.form === "markdown" && (
            <Button
              size="sm"
              variant="secondary"
              aria-pressed={sourceOpen}
              onClick={() => {
                setSourceOpen(!sourceOpen);
              }}
            >
              {t("web.files.fileView.source")}
            </Button>
          )}
        </div>
      </div>
      {text.form === "markdown" &&
        (sourceOpen ? (
          raw !== undefined ? (
            <MarkdownSourceLines text={raw} />
          ) : failed ? (
            <div className={styles.previewTools}>
              <span role="status">{t("web.files.fileClient.readError")}</span>
              <Button
                size="sm"
                variant="secondary"
                onClick={() => {
                  setFailed(false);
                }}
              >
                {t("web.files.fileView.tryAgain")}
              </Button>
            </div>
          ) : (
            <p role="status">{t("web.files.plainPreview.loadingSource")}</p>
          )
        ) : (
          <MarkdownBlocksPreview
            blocks={leadingHeading ? text.blocks.slice(1) : text.blocks}
            showHidden={showHidden}
          />
        ))}
      {text.form === "lines" && (
        <CodeLinesPreview lines={text.lines} showHidden={showHidden} />
      )}
      {text.form === "table" && <TablePreview sheets={text.sheets} />}
      {text.cut && <CutNotice cut={text.cut} />}
    </div>
  );
}

export function PlainPreviewViewer({
  data,
  actions,
  file,
  onLoadFailed,
}: {
  data: PlainFilePreview;
  actions?: PlainPreviewActions;
  file: {
    title: string;
    kind: string;
    filename: string;
    description?: string;
    hiddenRuns?: number;
  };
  onLoadFailed?: (failed: boolean) => void;
}) {
  const t = useTranslations();
  const format = useFormats();
  const reduced = useSyncExternalStore(watchMotion, reducedMotion, () => false);
  const [failedImage, setFailedImage] = useState<{
    address: string;
    path: string;
  }>();
  const part = plainViewerRendition(data);
  const facts = data.preview?.facts;
  const dimensions =
    facts?.width && facts.height
      ? t("web.files.plainPreview.dimensions", {
          width: format.number(facts.width),
          height: format.number(facts.height),
        })
      : undefined;
  const alt =
    file.description ||
    format.list(
      [file.title, file.kind, ...(dimensions ? [dimensions] : [])],
      "dot",
    );
  const address = data.grant?.address;
  const still = "still/960";
  const display =
    reduced &&
    data.kind === "image" &&
    animatedExtensions.has(fileExtension(file.filename)) &&
    data.preview?.renditions.some(
      ({ kind, state }) => kind === "still" && state === "ready",
    )
      ? still
      : "display";
  const imagePath =
    part === "display" ? display : part === "still" ? still : undefined;
  const broken =
    failedImage !== undefined &&
    failedImage.address === address &&
    (!imagePath || failedImage.path === imagePath);
  const duration =
    facts?.duration_ms != null
      ? formatDurationMs(facts.duration_ms)
      : undefined;
  const media = data.kind === "video" || data.kind === "page";
  const showMediaFact = media && (duration || !part || broken);
  const visibleHidden = data.text?.hidden_runs ?? file.hiddenRuns ?? 0;
  const image = (path: string, alt: string, strip?: boolean) =>
    address && (
      <RenditionImage
        key={previewPartUrl(address, path)}
        src={previewPartUrl(address, path)}
        alt={alt}
        strip={strip}
        renew={actions?.renew}
        onFailure={() => {
          if (!strip) {
            setFailedImage({ address, path });
            if (part === "display" || part === "still") onLoadFailed?.(true);
          }
        }}
        onLoad={
          strip
            ? undefined
            : () => {
                setFailedImage(undefined);
                if (part === "display" || part === "still")
                  onLoadFailed?.(false);
              }
        }
      />
    );

  return (
    <div className={styles.plainViewer}>
      {!data.text && part === "pages" && visibleHidden > 0 && (
        <p className={styles.viewerFact}>
          {t("web.files.plainPreview.hiddenCount", { count: visibleHidden })}
        </p>
      )}
      {broken && (
        <p className={styles.viewerFact} role="status">
          {t("web.files.plainPreview.loadFailed")}
        </p>
      )}
      {part === "display" && !broken && (
        <ImagePreview naturalAspect image={image(display, alt)} />
      )}
      {part === "pages" && facts?.pages && (
        <PageImagePreview
          count={facts.pages}
          image={(page, strip, label) =>
            image(`pages/${String(page)}${strip ? "/strip" : ""}`, label, strip)
          }
        />
      )}
      {part === "still" && !broken && (
        <div className={styles.mediaPoster}>{image(still, alt)}</div>
      )}
      {showMediaFact && (
        <p className={styles.viewerFact}>
          {file.kind}
          {duration && <bdi dir="ltr">{duration}</bdi>}
        </p>
      )}
      {data.text && (
        <TextPreview
          text={data.text}
          source={actions?.source}
          hiddenCount={visibleHidden}
          textOnlyFault={data.kind === "document" && data.fault && !part}
        />
      )}
      {data.listing && (
        <div className={styles.plainPaper}>
          <ArchiveListingPreview
            entries={data.listing.entries}
            total={data.listing.entries_total}
          />
          {data.listing.cut && <CutNotice cut={data.listing.cut} />}
        </div>
      )}
    </div>
  );
}
