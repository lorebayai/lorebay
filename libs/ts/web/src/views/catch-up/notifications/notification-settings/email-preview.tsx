import { useTranslations } from "#translator";
import { agentNameForReader } from "@lorebay/ui/agent-name";
import { isReleased } from "../../../../capabilities";
import {
  allowedRouteHref,
  followRouteLink,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import { requestHref } from "../../../spaces/requests/request";
import { requestTargetHref } from "../../../spaces/requests/request-target";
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

function digestScheduleSummary(preferences: NotificationPreferences): string {
  const { digest } = preferences;
  if (!digest.enabled) return "Digest: Off";
  const cadence = digest.frequency === "weekly" ? "Weekly on Monday" : "Daily";
  const quiet = digest.skipQuiet ? " · skips quiet days" : "";
  return `Digest: ${cadence} at ${digestTime(digest.time)} (${digest.timeZone})${quiet}`;
}

function EmailSender({ recipient }: { recipient: string }) {
  return (
    <div className={styles.sender}>
      <Tile letter="L" size="sm" />
      <div>
        <strong>Lorebay</strong>
        <p>To {recipient}</p>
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
  return (
    <>
      <h2>{heading}</h2>
      <div className={styles.digestItem}>
        <div className={styles.digestRow}>
          {blocking && <span className={styles.digestBlocking}>Blocking</span>}
          <strong>{title}</strong>
          <span className={styles.digestWait}>· {wait}</span>
        </div>
        <p className={styles.digestDetail}>{detail}</p>
      </div>
    </>
  );
}

function IllustrativeDigestBody() {
  return (
    <DigestItemCard
      heading="What’s new for you"
      blocking
      title="T-41 Refunds batch 3"
      wait="25 min"
      detail="Harbor asks: “Order #4821 is $640, over the $500 cap. Refund in full?”"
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
  const sends =
    mode === "request" ? preferences.requestEmails : preferences.digest.enabled;
  const showDigestFallback =
    mode === "request" &&
    !preferences.requestEmails &&
    preferences.digest.enabled;
  const showsMail = sends || showDigestFallback;
  const scheduleSummary = digestScheduleSummary(preferences);
  const recipientLabel = recipient || "you";
  return (
    <figure
      className={styles.preview}
      aria-label={caption ? undefined : "Email preview"}
    >
      {caption && (
        <figcaption>
          <Icon icon={showsMail ? Mail : MailX} /> Email preview
        </figcaption>
      )}
      <div className={styles.mail}>
        {showsMail ? (
          <>
            <EmailSender recipient={recipientLabel} />
            <div className={styles.message}>
              {showDigestFallback && (
                <p className={styles.offNote}>
                  Request emails are off. Requests still appear in your Inbox.
                </p>
              )}
              {sends && mode === "request" ? (
                <>
                  <p className={styles.provenance}>
                    Agent in your space · Active task
                  </p>
                  <blockquote className={styles.quote}>
                    “Should we apply this change before wrapping up?”
                  </blockquote>
                  <p>Sent because an agent request is waiting on you.</p>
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
                ? "Request emails are off"
                : "The digest is off"}
            </h2>
            <footer className={styles.mailFoot}>
              <p>
                {mode === "request"
                  ? "Requests still appear in your Inbox."
                  : "Turn the digest back on to pick a schedule."}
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
  const agentLabel =
    agent.sponsor && agent.sponsor !== "you"
      ? agentNameForReader(t, agent.name, agent.sponsor, recipient)
      : agent.name;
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
  return (
    <figure
      className={styles.preview}
      aria-label={caption ? undefined : "Email preview"}
    >
      {caption && (
        <figcaption>
          <Icon icon={showsMail ? Mail : MailX} /> Email preview
        </figcaption>
      )}
      <div className={styles.mail}>
        {showsMail ? (
          <>
            <EmailSender recipient={exampleRecipient} />
            <div className={styles.message}>
              {showDigestFallback && (
                <p className={styles.offNote}>
                  Request emails are off. Requests still appear in your Inbox.
                </p>
              )}
              {sends && mode === "request" ? (
                <>
                  <p className={styles.provenance}>
                    {agentLabel} ({agent.vendor})
                    {agent.sponsor === "you" ? " for you" : ""} ·{" "}
                    {space ?? organization} ·{" "}
                    {[request.target.objectKey, request.target.title]
                      .filter(Boolean)
                      .join(" ")}
                  </p>
                  <blockquote className={styles.quote}>
                    “<bdi>{request.question}</bdi>”
                  </blockquote>
                  {asksQuestion && request.options?.length ? (
                    <p>
                      Options:{" "}
                      {request.options.map(({ label }) => label).join(" · ")},
                      or an answer in your own words.
                    </p>
                  ) : null}
                  {request.blocking && blockingSince && (
                    <p>Blocking since {blockingSince}</p>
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
                      {needsAnswer ? "Answer in Lorebay" : "Open in Lorebay"}
                    </Link>
                  )}
                  <footer className={styles.mailFoot}>
                    <p>
                      Sent because this{" "}
                      {asksQuestion ? "question waits" : "request waits"} on you
                      in {organization}.
                    </p>
                    <p>
                      Answer on the page
                      {hasAgentChat ? " or in your own agent’s chat" : ""}.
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
                ? "Request emails are off"
                : "The digest is off"}
            </h2>
          </div>
        )}
      </div>
    </figure>
  );
}
