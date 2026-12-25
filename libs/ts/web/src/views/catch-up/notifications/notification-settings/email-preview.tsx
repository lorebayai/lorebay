import { useLocale, useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { isReleased } from "../../../../capabilities";
import {
  allowedRouteHref,
  followRouteLink,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import { requestHref } from "../../../spaces/requests/request";
import { requestTargetHref } from "../../../spaces/requests/request-target";
import { DotValues } from "@lorebay/ui/ltr-value";
import { Icon } from "@lorebay/ui/icon";
import { Link } from "@lorebay/ui/link";
import { Tile } from "@lorebay/ui/tile";
import { Mail, MailX } from "lucide-react";
import type { ReactNode } from "react";
import {
  digestTime,
  type NotificationExample,
  type NotificationPreferences,
  type NotificationPreview,
} from "./model";
import styles from "./notification-settings-view.module.css";

function digestScheduleSummary(
  t: Translate,
  preferences: NotificationPreferences,
  locale: string,
): string {
  const { digest } = preferences;
  if (!digest.enabled) return t("web.catchUp.emailPreview.digestOff");
  return t("web.catchUp.emailPreview.digestSchedule", {
    frequency: digest.frequency,
    time: digestTime(digest.time, locale),
    timeZone: digest.timeZone,
    skipQuiet: String(digest.skipQuiet),
  });
}

function EmailSender({ recipient }: { recipient: string }) {
  const t = useTranslations();
  const brand = t("brand");
  return (
    <div className={styles.sender}>
      <Tile letter="L" size="sm" />
      <div>
        <strong>{brand}</strong>
        <p>
          {t.rich("web.catchUp.emailPreview.toRecipient", {
            recipient,
            v: (chunks) => <bdi>{chunks}</bdi>,
          })}
        </p>
      </div>
    </div>
  );
}

function DigestItemCard({
  heading,
  blocking,
  title,
  wait,
  detail,
}: {
  heading: string;
  blocking?: boolean;
  title: ReactNode;
  wait: string;
  detail: string;
}) {
  const t = useTranslations();
  return (
    <>
      <h2>{heading}</h2>
      <div className={styles.digestItem}>
        <div className={styles.digestRow}>
          {blocking && (
            <span className={styles.digestBlocking}>
              {t("web.catchUp.emailPreview.blocking")}
            </span>
          )}
          <strong>{title}</strong>
          <span className={styles.digestWait}>· {wait}</span>
        </div>
        <p className={styles.digestDetail}>{detail}</p>
      </div>
    </>
  );
}

function IllustrativeDigestBody() {
  const t = useTranslations();
  return (
    <DigestItemCard
      heading={t("web.catchUp.emailPreview.illustrativeHeading")}
      blocking
      title={t("web.catchUp.emailPreview.illustrativeTitle")}
      wait={t("web.catchUp.emailPreview.illustrativeWait")}
      detail={t("web.catchUp.emailPreview.illustrativeDetail")}
    />
  );
}

function ExampleDigestBody({
  digest,
  frequency,
  digestLink,
  navigation,
}: {
  digest: NotificationExample["digest"];
  frequency: NotificationPreferences["digest"]["frequency"];
  digestLink?: string;
  navigation: RouteNavigation;
}) {
  return (
    <DigestItemCard
      heading={digest.titles[frequency]}
      blocking={digest.row.blocking}
      title={
        digestLink ? (
          <Link
            href={digestLink}
            variant="prose"
            onClick={(event) => {
              followRouteLink(event, digestLink, navigation.onNavigate);
            }}
          >
            {digest.row.title}
          </Link>
        ) : (
          digest.row.title
        )
      }
      wait={digest.row.wait}
      detail={digest.row.detail}
    />
  );
}

function IllustrativeEmailPreview({
  mode,
  preferences,
  recipient,
  caption,
}: {
  mode: NotificationPreview;
  preferences: NotificationPreferences;
  recipient?: string;
  caption?: boolean;
}) {
  const t = useTranslations();
  const sends =
    mode === "request" ? preferences.requestEmails : preferences.digest.enabled;
  const showDigestFallback =
    mode === "request" &&
    !preferences.requestEmails &&
    preferences.digest.enabled;
  const showsMail = sends || showDigestFallback;
  const locale = useLocale();
  const scheduleSummary = digestScheduleSummary(t, preferences, locale);
  const recipientLabel = recipient || t("web.catchUp.emailPreview.youFallback");
  return (
    <figure
      className={styles.preview}
      aria-label={
        caption ? undefined : t("web.catchUp.emailPreview.previewLabel")
      }
    >
      {caption && (
        <figcaption>
          <Icon icon={showsMail ? Mail : MailX} />{" "}
          {t("web.catchUp.emailPreview.previewLabel")}
        </figcaption>
      )}
      <div className={styles.mail}>
        {showsMail ? (
          <>
            <EmailSender recipient={recipientLabel} />
            <div className={styles.message}>
              {showDigestFallback && (
                <p className={styles.offNote}>
                  {t("web.catchUp.emailPreview.requestOffNote")}
                </p>
              )}
              {sends && mode === "request" ? (
                <>
                  <p className={styles.provenance}>
                    {t("web.catchUp.emailPreview.illustrativeProvenance")}
                  </p>
                  <blockquote className={styles.quote}>
                    {t("web.catchUp.emailPreview.illustrativeQuote")}
                  </blockquote>
                  <p>{t("web.catchUp.emailPreview.illustrativeReason")}</p>
                </>
              ) : (
                <IllustrativeDigestBody />
              )}
              <footer className={styles.mailFoot}>
                <p>{scheduleSummary}</p>
              </footer>
            </div>
          </>
        ) : (
          <div className={styles.message}>
            <h2>
              {mode === "request"
                ? t("web.catchUp.emailPreview.requestOffTitle")
                : t("web.catchUp.emailPreview.digestOffTitle")}
            </h2>
            <footer className={styles.mailFoot}>
              <p>
                {mode === "request"
                  ? t("web.catchUp.emailPreview.requestOffFooter")
                  : t("web.catchUp.emailPreview.digestOffFooter")}
              </p>
              <p>{scheduleSummary}</p>
            </footer>
          </div>
        )}
      </div>
    </figure>
  );
}

export function EmailPreview({
  mode,
  preferences,
  example,
  recipient,
  caption,
  base,
  navigation,
}: {
  mode: NotificationPreview;
  preferences: NotificationPreferences;
  example?: NotificationExample;
  recipient?: string;
  caption?: boolean;
  base: string;
  navigation: RouteNavigation;
}) {
  const t = useTranslations();
  if (!example) {
    return (
      <IllustrativeEmailPreview
        mode={mode}
        preferences={preferences}
        recipient={recipient}
        caption={caption}
      />
    );
  }
  const brand = t("brand");
  const {
    agent,
    request,
    digest,
    organization,
    recipient: exampleRecipient,
    space,
    blockingSince,
    hasAgentChat,
  } = example;
  const sends =
    mode === "request" ? preferences.requestEmails : preferences.digest.enabled;
  const showDigestFallback =
    mode === "request" &&
    !preferences.requestEmails &&
    preferences.digest.enabled;
  const showsMail = sends || showDigestFallback;
  const asksQuestion = request.kind === "Question";
  const needsAnswer =
    asksQuestion ||
    (request.kind === "Goal decision" && request.goalAction === "provide");
  const targetHref = requestTargetHref(base, navigation, request.target);
  const requestLink =
    targetHref && isReleased("focused_view", navigation.released)
      ? requestHref({
          ...request,
          target: { ...request.target, href: targetHref },
        })
      : undefined;
  const digestLink = allowedRouteHref(base, navigation, digest.row.href);
  const targetText = [request.target.objectKey, request.target.title]
    .filter(Boolean)
    .join(" ");
  return (
    <figure
      className={styles.preview}
      aria-label={
        caption ? undefined : t("web.catchUp.emailPreview.previewLabel")
      }
    >
      {caption && (
        <figcaption>
          <Icon icon={showsMail ? Mail : MailX} />{" "}
          {t("web.catchUp.emailPreview.previewLabel")}
        </figcaption>
      )}
      <div className={styles.mail}>
        {showsMail ? (
          <>
            <EmailSender recipient={exampleRecipient} />
            <div className={styles.message}>
              {showDigestFallback && (
                <p className={styles.offNote}>
                  {t("web.catchUp.emailPreview.requestOffNote")}
                </p>
              )}
              {sends && mode === "request" ? (
                <>
                  <p className={styles.provenance}>
                    {targetText
                      ? t.rich("web.catchUp.emailPreview.exampleProvenance", {
                          agentName: agent.name,
                          vendor: agent.vendor,
                          sponsor: agent.sponsor,
                          place: space ?? organization,
                          target: targetText,
                          ag: (chunks) => <bdi>{chunks}</bdi>,
                          sp: (chunks) => <bdi>{chunks}</bdi>,
                          pl: (chunks) => <bdi>{chunks}</bdi>,
                          tg: (chunks) => <bdi>{chunks}</bdi>,
                        })
                      : t.rich(
                          "web.catchUp.emailPreview.exampleProvenanceNoTarget",
                          {
                            agentName: agent.name,
                            vendor: agent.vendor,
                            sponsor: agent.sponsor,
                            place: space ?? organization,
                            ag: (chunks) => <bdi>{chunks}</bdi>,
                            sp: (chunks) => <bdi>{chunks}</bdi>,
                            pl: (chunks) => <bdi>{chunks}</bdi>,
                          },
                        )}
                  </p>
                  <blockquote className={styles.quote}>
                    “<bdi>{request.question}</bdi>”
                  </blockquote>
                  {asksQuestion && request.options?.length ? (
                    <p>
                      {t.rich("web.catchUp.emailPreview.exampleOptions", {
                        opt: () => (
                          <DotValues
                            values={
                              request.options?.map(({ label }) => label) ?? []
                            }
                          />
                        ),
                      })}
                    </p>
                  ) : null}
                  {request.blocking && blockingSince && (
                    <p>
                      {t("web.catchUp.emailPreview.blockingSince", {
                        since: blockingSince,
                      })}
                    </p>
                  )}
                  {requestLink && (
                    <Link
                      href={requestLink}
                      onClick={(event) => {
                        followRouteLink(
                          event,
                          requestLink,
                          navigation.onNavigate,
                        );
                      }}
                    >
                      {needsAnswer
                        ? t("web.catchUp.emailPreview.answerInBrand", { brand })
                        : t("web.catchUp.emailPreview.openInBrand", { brand })}
                    </Link>
                  )}
                  <footer className={styles.mailFoot}>
                    <p>
                      {t.rich("web.catchUp.emailPreview.exampleReason", {
                        kind: asksQuestion ? "question" : "request",
                        organization,
                        o: (chunks) => <bdi>{chunks}</bdi>,
                      })}
                    </p>
                    <p>
                      {t("web.catchUp.emailPreview.exampleAnswerWhere", {
                        hasAgentChat: String(Boolean(hasAgentChat)),
                      })}
                    </p>
                  </footer>
                </>
              ) : (
                <ExampleDigestBody
                  digest={digest}
                  frequency={preferences.digest.frequency}
                  digestLink={digestLink}
                  navigation={navigation}
                />
              )}
            </div>
          </>
        ) : (
          <div className={styles.message}>
            <h2>
              {mode === "request"
                ? t("web.catchUp.emailPreview.requestOffTitle")
                : t("web.catchUp.emailPreview.digestOffTitle")}
            </h2>
          </div>
        )}
      </div>
    </figure>
  );
}
