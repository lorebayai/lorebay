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
  const scheduleSummary = digestScheduleSummary(preferences);
  const label = "Example · Sample wording only (no live links)";
  return (
    <figure
      className={styles.preview}
      aria-label={caption ? undefined : "Example email preview"}
    >
      {caption && (
        <figcaption>
          <Icon icon={sends ? Mail : MailX} /> Email preview · Example
        </figcaption>
      )}
      <div className={styles.mail}>
        {sends ? (
          <>
            <div className={styles.sender}>
              <Tile letter="L" size="sm" />
              <div>
                <strong>Lorebay</strong>
                <p>To {recipient || "you"}</p>
              </div>
            </div>
            <div className={styles.message}>
              {mode === "request" ? (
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
                <>
                  <h2>
                    {preferences.digest.frequency === "weekly"
                      ? "Your weekly Lorebay digest"
                      : "Your daily Lorebay digest"}
                  </h2>
                  <div className={styles.digestItem}>
                    <span className={styles.digestBlocking}>Blocking</span>{" "}
                    <strong>Open review request</strong>
                    <span className={styles.digestWait}> · waiting</span>
                    <p className={styles.digestDetail}>
                      Summary of items waiting on you since your last digest.
                    </p>
                  </div>
                </>
              )}
              <footer className={styles.mailFoot}>
                <p>{scheduleSummary}</p>
                <p>{label}</p>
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
              <p>{label}</p>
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
          <Icon icon={sends ? Mail : MailX} /> Email preview
        </figcaption>
      )}
      <div className={styles.mail}>
        {sends ? (
          <>
            <div className={styles.sender}>
              <Tile letter="L" size="sm" />
              <div>
                <strong>Lorebay</strong>
                <p>To {exampleRecipient}</p>
              </div>
            </div>
            <div className={styles.message}>
              {mode === "request" ? (
                <>
                  <p className={styles.provenance}>
                    {agent.name} ({agent.vendor}) for {agent.sponsor} ·{" "}
                    {space ?? organization} ·{" "}
                    {[request.target.objectKey, request.target.title]
                      .filter(Boolean)
                      .join(" ")}
                  </p>
                  <blockquote className={styles.quote}>
                    “{request.question}”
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
                <>
                  <h2>{digest.titles[preferences.digest.frequency]}</h2>
                  <div className={styles.digestItem}>
                    {digest.row.blocking && (
                      <span className={styles.digestBlocking}>Blocking</span>
                    )}{" "}
                    <strong>
                      {digestLink ? (
                        <Link
                          href={digestLink}
                          variant="prose"
                          onClick={(event) => {
                            followRouteLink(
                              event,
                              digestLink,
                              navigation.onNavigate,
                            );
                          }}
                        >
                          {digest.row.title}
                        </Link>
                      ) : (
                        digest.row.title
                      )}
                    </strong>
                    <span className={styles.digestWait}>
                      {" "}
                      · {digest.row.wait}
                    </span>
                    <p className={styles.digestDetail}>{digest.row.detail}</p>
                  </div>
                </>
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
