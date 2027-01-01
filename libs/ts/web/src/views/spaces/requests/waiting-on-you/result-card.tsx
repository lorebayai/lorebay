import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { CheckPipsTrack } from "@lorebay/ui/check-pips";
import { FileThumbnail } from "@lorebay/ui/file-thumbnail";
import { useFormats } from "@lorebay/ui/format";
import { Icon } from "@lorebay/ui/icon";
import { FileText } from "lucide-react";
import type { ReactNode } from "react";
import { followRouteLink } from "../../../../shell/route-navigation";
import type { ResultEvidence } from "../request";
import css from "./decision-view.module.css";

export function ResultCard({
  name,
  checks,
  preview,
  fact,
  href,
  onNavigate,
  after,
  excerpt,
  presentation,
  hideName,
  linkOnly,
}: ResultEvidence & {
  name: string;
  href?: string;
  onNavigate?: (href: string) => void;
  after?: ReactNode;
  excerpt?: string;
  presentation?: "pips";
  hideName?: boolean;
  linkOnly?: boolean;
}) {
  const t = useTranslations();
  const { number } = useFormats();
  const summary = checks
    ? t("web.requests.resultCard.testedSummary", {
        checked: number(checks.passed, { useGrouping: false }),
        total: number(checks.total, { useGrouping: false }),
        totalNumber: checks.total,
      })
    : fact;
  if (excerpt !== undefined) {
    return (
      <>
        <div className={css.excerptTitle}>
          <Icon icon={FileText} />
          <div>
            <h2>{name}</h2>
            <p dir="auto">{summary}</p>
          </div>
        </div>
        <blockquote className={css.excerpt}>{excerpt}</blockquote>
      </>
    );
  }
  const link = href && (
    <Button
      className={css.resultLink}
      render={<a href={href} />}
      size="sm"
      onClick={(event) => {
        followRouteLink(event, href, onNavigate);
      }}
    >
      {t("web.requests.resultCard.seeResult")}
    </Button>
  );
  if (linkOnly) return <div>{link}</div>;
  const states = Array.from({ length: checks?.total ?? 0 }, (_, index) => {
    const passed = checks?.passed ?? 0;
    if (index < passed) return "passed" as const;
    return index < passed + (checks?.claimed ?? 0)
      ? ("says" as const)
      : ("unchecked" as const);
  });
  return (
    <div className={css.objectCard} data-preview={preview ? "" : undefined}>
      {preview && (
        <span className={css.objectThumb} aria-hidden="true">
          <FileThumbnail preview={preview} />
        </span>
      )}
      <span className={css.objectWords}>
        {!hideName && <strong>{name}</strong>}
        {states.length > 0 &&
          (presentation === "pips" ? (
            <CheckPipsTrack
              variant="pips"
              name={t("web.requests.resultCard.tested")}
              items={states.map((state, index) => ({
                key: String(index + 1),
                label: t("web.requests.resultCard.checkState", {
                  index: number(index + 1, { useGrouping: false }),
                  state,
                }),
                state,
              }))}
            />
          ) : (
            <CheckPipsTrack states={states} />
          ))}
        {(summary || after) && (
          <span>
            {summary && after
              ? t.rich("web.requests.resultCard.summaryWithAfter", {
                  summary,
                  after: () => after,
                })
              : (summary ?? after)}
          </span>
        )}
      </span>
      {link}
    </div>
  );
}
