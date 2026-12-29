"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import {
  DiffView,
  PlainTextDiff,
  splitDifference,
} from "@lorebay/ui/diff-view";
import { ErrorState } from "@lorebay/ui/error-state";
import { Notice } from "@lorebay/ui/notice";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectLabel,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import type {
  FileCopy,
  FileTextComparison,
  FileViewRecord,
} from "./file-record";
import css from "./file-view.module.css";

export function DeletedFileComparison({
  tombstones,
  sides,
  href,
  onBack,
  headingLevel,
}: {
  tombstones: string[];
  sides: FileTextComparison["sides"];
  href?: string;
  onBack?: () => void;
  headingLevel?: 1 | 2;
}) {
  const t = useTranslations();
  return (
    <ErrorState
      variant="generic"
      headingLevel={headingLevel}
      title={t("web.files.fileView.deletedComparison")}
      detail={[
        ...tombstones,
        ...sides.flatMap(({ number, hiddenRuns }) =>
          hiddenRuns
            ? [
                t("web.files.fileView.compareHiddenRuns", {
                  version: number,
                  count: hiddenRuns,
                }),
              ]
            : [],
        ),
      ]}
      back={
        <Button render={href ? <a href={href} /> : undefined} onClick={onBack}>
          {t("web.files.fileClient.backToCurrent")}
        </Button>
      }
    />
  );
}

export function FileComparisonControls({
  versions,
  pair,
  markdown,
  source,
  phone,
  onPair,
  onSource,
}: {
  versions: readonly FileCopy[];
  pair: readonly [number, number];
  markdown: boolean;
  source: boolean;
  phone: boolean;
  onPair: (pair: readonly [number, number]) => void;
  onSource: () => void;
}) {
  const t = useTranslations();
  const items = versions.map(({ number }) => ({
    value: String(number),
    label: t("web.files.fileView.fileVersion", { version: number }),
  }));
  const size = phone ? "touch" : "lg";
  return (
    <div
      className={[css.compareTools, css.compareSelectors]
        .filter(Boolean)
        .join(" ")}
      data-phone={phone || undefined}
    >
      {([0, 1] as const).map((side) => (
        <div className={css.compareSelect} key={side}>
          <Select
            items={items}
            value={String(pair[side])}
            onValueChange={(value) => {
              if (value === null) return;
              const version = Number(value);
              if (version === pair[side]) return;
              if (side === 0)
                onPair([version, version === pair[1] ? pair[0] : pair[1]]);
              else onPair([version === pair[0] ? pair[1] : pair[0], version]);
            }}
          >
            <SelectLabel>
              {t(
                side === 0
                  ? "web.files.fileView.compareFrom"
                  : "web.files.fileView.compareTo",
              )}
            </SelectLabel>
            <SelectTrigger size="lg">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {items.map(({ value, label }) => (
                <SelectItem key={value} value={value}>
                  {label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
      ))}
      {markdown && (
        <Button
          size={size}
          variant="secondary"
          aria-pressed={source}
          onClick={onSource}
        >
          {t("web.files.fileView.source")}
        </Button>
      )}
    </div>
  );
}

export function FileComparisonContent({
  file,
  source,
  dir,
}: {
  file: FileViewRecord & {
    comparison: NonNullable<FileViewRecord["comparison"]>;
  };
  source: boolean;
  dir: "ltr" | "auto";
}) {
  const t = useTranslations();
  const { difference, unavailable, largest, sides } = file.comparison;
  const texts = difference === null ? undefined : splitDifference(difference);
  return (
    <div className={css.comparison}>
      {sides.map(({ number, hiddenRuns }) =>
        hiddenRuns ? (
          <Notice key={number}>
            {t("web.files.fileView.compareHiddenRuns", {
              version: number,
              count: hiddenRuns,
            })}
          </Notice>
        ) : null,
      )}
      {unavailable || difference === null || !texts ? (
        <>
          <p>
            {unavailable === "too_large"
              ? largest
                ? t("web.files.fileView.compareLimit", { largest })
                : t("web.files.fileView.compareTooLarge")
              : t("web.files.fileView.compareNotText")}
          </p>
          <div className={css.compareTools}>
            {sides.map(
              ({ number, download }) =>
                download && (
                  <Button
                    key={number}
                    variant="secondary"
                    render={<a href={download} download={file.filename} />}
                  >
                    {t("web.files.fileView.downloadVersion", {
                      version: number,
                    })}
                  </Button>
                ),
            )}
          </div>
        </>
      ) : !texts.changed && !source ? (
        <p>
          {t("web.files.fileView.compareIdentical", {
            from: sides[0]?.number ?? "",
            to: sides[1]?.number ?? "",
          })}
        </p>
      ) : file.kindCode !== "markdown" ||
        source ||
        texts.before === texts.after ? (
        <div className={css.compareSource}>
          <PlainTextDiff difference={difference} dir={dir} />
        </div>
      ) : (
        <DiffView
          path={file.filename}
          title={file.title}
          surface="embedded"
          header="legend"
          changes={[{ byline: null, body: texts }]}
        />
      )}
    </div>
  );
}
