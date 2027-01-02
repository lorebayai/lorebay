"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { FactList } from "@lorebay/ui/fact-list";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import type { Translate } from "@lorebay/ui/messages";
import { GonePage } from "@lorebay/ui/tombstone";
import { ArrowLeft } from "lucide-react";
import type { ReactNode } from "react";
import css from "./file-view.module.css";

export function nonBreakingDate(date: string): string {
  return date.replaceAll(" ", "\u00a0");
}

export function DeletedVersionView({
  fileTitle,
  filename,
  version,
  title,
  line,
  phone,
  headingLevel = 1,
  onBack,
  backHref,
  action,
}: {
  fileTitle?: string;
  filename?: string;
  version: string | number;
  title?: string;
  line: ReactNode;
  phone: boolean;
  headingLevel?: 1 | 2;
  onBack?: () => void;
  backHref?: string;
  action?: ReactNode;
}) {
  const t = useTranslations();
  const label = fileTitle || t("web.files.fileView.goneFallbackTitle");
  const hasHeader = Boolean(onBack || backHref);
  return (
    <div className={css.goneWrap} data-phone={phone || undefined}>
      {hasHeader && (
        <header
          className={css.goneHeader}
          data-phone-header={phone ? "" : undefined}
        >
          {phone ? (
            <>
              {backHref && !onBack ? (
                <a
                  className={css.phoneBack}
                  href={backHref}
                  aria-label={t("web.files.fileView.goBack")}
                >
                  <Icon icon={ArrowLeft} />
                </a>
              ) : (
                <IconButton
                  icon={ArrowLeft}
                  label={t("web.files.fileView.goBack")}
                  onClick={onBack}
                />
              )}
              <h1 className={css.goneTitle} dir="auto">
                {label}
              </h1>
            </>
          ) : backHref && !onBack ? (
            <a className={css.goneBack} href={backHref}>
              <Icon icon={ArrowLeft} />
              <span>{label}</span>
            </a>
          ) : (
            <button type="button" className={css.goneBack} onClick={onBack}>
              <Icon icon={ArrowLeft} />
              <span>{label}</span>
            </button>
          )}
        </header>
      )}
      <div className={css.goneBody} data-phone={phone || undefined}>
        <GonePage
          headingLevel={phone && hasHeader ? 2 : headingLevel}
          title={title ?? t("web.files.fileView.goneVersionTitle")}
          line={line}
          action={action}
          detailsLabel={t("web.files.fileView.deleteSeeDetails")}
          details={
            <FactList
              variant="detail"
              facts={[
                ...(filename
                  ? [
                      {
                        label: t("web.files.fileView.deleteFactFile"),
                        value: filename,
                      },
                    ]
                  : []),
                {
                  label: t("web.files.fileView.deleteFactVersion"),
                  value: String(version),
                },
              ]}
            />
          }
        />
      </div>
    </div>
  );
}

export function deletedVersionSentence(
  t: Translate,
  parts: { by?: string; date?: string; reason?: string },
): ReactNode {
  const { by, date, reason } = parts;
  const v = (chunks: ReactNode) => <bdi>{chunks}</bdi>;
  if (by && date && reason)
    return t.rich("web.files.fileView.goneLineByDateReason", {
      by,
      date,
      reason,
      v,
    });
  if (by && date)
    return t.rich("web.files.fileView.goneLineByDate", { by, date, v });
  if (date && reason)
    return t.rich("web.files.fileView.goneLineDateReason", { date, reason, v });
  if (by && reason)
    return t.rich("web.files.fileView.goneLineByReason", { by, reason, v });
  if (reason) return t.rich("web.files.fileView.goneLineReason", { reason, v });
  if (date) return t("web.files.fileView.goneLineDate", { date });
  return t("web.files.fileView.goneLinePlain");
}

export function DeletedVersionAction({
  label,
  phone,
  href,
  onClick,
}: {
  label: string;
  phone: boolean;
  href?: string;
  onClick?: () => void;
}) {
  return (
    <Button
      variant="primary"
      size={phone ? "touch" : "lg"}
      className={phone ? css.goneActionPhone : undefined}
      render={href ? <a href={href} /> : undefined}
      onClick={onClick}
    >
      {label}
    </Button>
  );
}
