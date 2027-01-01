import { personFirstName } from "@lorebay/ui/person-initials";
import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { Button } from "@lorebay/ui/button";
import {
  ChapterSpine,
  type ChapterSpineChapter,
} from "@lorebay/ui/chapter-spine";
import { CopyButton } from "@lorebay/ui/copy-button";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { FileTile } from "@lorebay/ui/file-tile";
import type {
  FileKind,
  FileThumbnailPreview,
} from "@lorebay/ui/file-thumbnail";
import { Icon } from "@lorebay/ui/icon";
import { MarkdownView } from "@lorebay/ui/markdown-view";
import { PhoneSheet, PhoneSheetContent } from "@lorebay/ui/phone-sheet";
import { showScrollEdges } from "@lorebay/ui/scroll-edges";
import { TaskLink as Link } from "./frame";
import { Textarea } from "@lorebay/ui/textarea";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import type { WaitingAction } from "@lorebay/ui/waiting-card";
import {
  ArrowRight,
  BookOpen,
  ChevronRight,
  FileText,
  FileX,
  Layers,
  Mail,
  RotateCcw,
  Waypoints,
  type LucideIcon,
} from "lucide-react";
import {
  useEffect,
  useId,
  useRef,
  useState,
  type ComponentProps,
  type ReactNode,
} from "react";
import { Paper, type Doc } from "@lorebay/ui/result-reader";
import { useFormats } from "@lorebay/ui/format";
import { useScalarLimit } from "@lorebay/ui/input";
import { Mark, Name, StepsLine, Who } from "./frame";
import { isReleased } from "../../../../capabilities";
import {
  followRouteLink,
  sceneRouteHref,
} from "../../../../shell/route-navigation";
import { fileKindName } from "./files-model";
import { HostText } from "./host-text";
import { CommentsPanel } from "../../comments/comments-panel";
import { AskSponsor } from "./task-waiting";
import { PhoneTaskScreen } from "./phone-task-screen";
import { PromptCopyAction } from "../../prompt-copy-action";
import type { Scene } from "./model";
import { QuestionDetails } from "./request-details";
import { SeeDetailsLine } from "./task-sheet";
import { TaskFold } from "../tasks-list/task-fold";
import type { TaskView } from "./use-task";
import css from "./views.module.css";

type Reference = {
  label: string;
  href: string;
};

type Draft = {
  id: string;
  label: string;
  kind?: FileKind;
  thumbnailPreview?: FileThumbnailPreview;
  /** Bytes. */
  size?: number;
  unscanned?: boolean;
  cantOpenNotice?: string;
  host?: string;
} & (
  | { href?: string; url?: never }
  | {
      href?: never;
      /** A recorded link's address, opened in a new tab. */
      url?: string;
    }
);

export type TaskReference = Reference & {
  /** Absent while nobody has the task. */
  agent?: string;
  harness?: string;
  state: string;
};

export type Suggestion = {
  id: string;
  words: string;
  sent: string;
  pickedUp?: string;
  addressed?: Reference & { when: string; chapter?: number };
  declined?: { words: string; when: string };
  wait?: string;
  withdrawn?: boolean;
};

export type NowContent = {
  headline?: string;
  /** Who recorded the headline and steps: the task's agent when left out, nobody named when null. */
  headlineBy?: string | null;
  headlineByHarness?: string;
  brief?: string;
  /** Markdown. */
  result?: string;
  /** Plain-text notices rendered outside Markdown. */
  notices?: readonly string[];
  elapsed?: string;
  waitingFor?: string;
  looking?: readonly string[];
  emails?: { sent: number; total: number };
  steps?: { current: number; total: number };
  chapters?: readonly ChapterSpineChapter[];
  drafts?: readonly Draft[];
  quietPrompt?: string;
  suggestions?: readonly Suggestion[];
};

export type FailedContent = {
  brief?: string;
  failure?: string;
  /** Who reported the failure: the task's agent when left out, nobody when null. */
  failureBy?: string | null;
  failureByHarness?: string;
  expired?: boolean;
  tried?: string;
  needs?: string;
  next?: string;
  retrySummary?: string;
  /** Markdown. */
  result?: string;
  /** Plain-text notices rendered outside Markdown. */
  notices?: readonly string[];
};

export type PlannedContent = {
  brief?: string;
  status?: string;
  blockedBy?: readonly TaskReference[];
  blocks?: readonly TaskReference[];
  knowledge?: readonly (Reference & { removed?: boolean })[];
};

export type DeliveredContent = {
  brief?: string;
  document?: Doc;
  /** Markdown. */
  markdown?: string;
  /** Plain-text notices rendered outside Markdown. */
  notices?: readonly string[];
};

export type CanceledContent = {
  /** Who canceled the task, or null for the server. */
  actor: string | null;
  actorHarness?: string;
  why?: string;
  /** Markdown. */
  result?: string;
  /** Plain-text notices rendered outside Markdown. */
  notices?: readonly string[];
  at?: number;
  replacement?: TaskReference & { agent: string };
  partial?: string;
  sideEffect?: string;
  followUpPrompt?: string;
};

/** The heading level under the task's title, which the side panel draws as an `h2`. */
function underTitle({ layout, phone }: TaskView) {
  return layout === "panel" && !phone ? 3 : 2;
}

/** State-specific details rendered inside the closed Details disclosure. */
export function TaskStateDetails({ view }: { view: TaskView }) {
  const t = useTranslations();
  const { scene, content } = view;
  const askedFor =
    content.now?.brief ?? content.failed?.brief ?? content.planned?.brief;
  const hasAny =
    Boolean(askedFor) ||
    Boolean(scene.claimLapsed) ||
    Boolean(scene.relatedTask) ||
    Boolean(view.sponsorQuestions.length);
  if (!hasAny) return null;
  return (
    <dl className={css.details}>
      {askedFor && (
        <Detail label={t("web.tasks.taskPage.askedForLabel")}>
          {askedFor}
        </Detail>
      )}
      {scene.claimLapsed && (
        <Detail label={t("web.tasks.claimLapsedLabel")}>
          {scene.claimLapsedSince
            ? t("web.tasks.claimLapsedSince", {
                when: scene.claimLapsedSince,
              })
            : t("web.tasks.claimLapsed")}
        </Detail>
      )}
      <RelatedTask view={view} />
      <SponsorQuestions view={view} />
    </dl>
  );
}

function Detail({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div>
      <dt>{label}</dt>
      <dd>{children}</dd>
    </div>
  );
}

function SponsorQuestions({ view }: { view: TaskView }) {
  const t = useTranslations();
  if (!view.sponsorQuestions.length) return null;
  return (
    <Detail label={t("web.tasks.taskPage.questionsYouSent")}>
      <ul className={css.sponsorQuestions}>
        {view.sponsorQuestions.map(({ words, status }, index) => (
          <li key={index}>
            <q>{words}</q>
            <small>
              {status ??
                t("web.tasks.taskReview.waitingOnPerson", {
                  name: view.scene.sponsor,
                })}
            </small>
          </li>
        ))}
      </ul>
    </Detail>
  );
}

function Suggest({
  view,
  suggestions,
}: {
  view: TaskView;
  suggestions?: readonly Suggestion[];
}) {
  const t = useTranslations();
  const [text, setText] = useState("");
  const { composition, limitChange } = useScalarLimit(text, 2_000, setText);
  const sent = suggestions ?? [];
  const [announcement, setAnnouncement] = useState("");
  const { agent } = view.scene;
  const hintId = useId();
  const label = t("web.tasks.taskPage.suggestPlaceholder", { agent });

  return (
    <section
      className={css.suggest}
      aria-label={t("web.tasks.taskPage.suggestAria", { agent })}
    >
      {view.onSuggest && (
        <form
          noValidate
          className={css.field}
          onSubmit={(event) => {
            event.preventDefault();
            const words = text.trim();
            if (!words || !view.onSuggest) return;
            view.onSuggest(words);
            setText("");
            setAnnouncement(
              t("web.tasks.taskPage.suggestionSentAnnouncement", { agent }),
            );
          }}
        >
          <div className={css.fieldRow}>
            <Textarea
              className={css.fieldInput}
              data-phone={view.phone || undefined}
              aria-label={label}
              aria-describedby={hintId}
              placeholder={label}
              rows={1}
              maxRows={4}
              {...composition}
              value={text}
              onChange={(event) => {
                setText(limitChange(event.currentTarget.value));
              }}
            />
            <Button
              type="submit"
              size={view.buttonSize}
              disabled={!text.trim() || !view.onSuggest}
            >
              {t("web.tasks.taskPage.sendAction")}
            </Button>
          </div>
          <p id={hintId} className={css.hint}>
            {t.rich("web.tasks.taskPage.getsItAtNextCall", {
              agent,
              bdi: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </p>
        </form>
      )}
      <VisuallyHidden role="status">{announcement}</VisuallyHidden>
      {sent.length > 0 && (
        <ul className={css.sent}>
          {sent.map(
            ({
              id,
              words,
              sent: when,
              pickedUp,
              addressed,
              declined,
              wait,
              withdrawn,
            }) => (
              <li key={id}>
                <Mark name={view.scene.viewer} />
                <span>
                  <q>{words}</q>
                  <small>
                    {withdrawn
                      ? t("web.tasks.taskPage.withdrawnJustNow")
                      : t("web.tasks.taskPage.sentWhen", { when })}
                  </small>
                  {pickedUp && (
                    <small>
                      {t("web.tasks.taskPage.pickedUpWhen", { when: pickedUp })}
                    </small>
                  )}
                  {addressed && (
                    <small>
                      {t.rich("web.tasks.taskPage.addressedWhen", {
                        when: addressed.when,
                        link: () => (
                          <Link
                            href={addressed.href}
                            onClick={(event) => {
                              if (addressed.chapter) {
                                event.preventDefault();
                                view.openHistory(addressed.chapter);
                              }
                            }}
                          >
                            {addressed.label}
                          </Link>
                        ),
                      })}
                    </small>
                  )}
                  {declined && (
                    <small>
                      {t.rich("web.tasks.taskPage.notTakenUpWhen", {
                        when: declined.when,
                        q: () => <q>{declined.words}</q>,
                      })}
                    </small>
                  )}
                  {wait && !withdrawn && <small>{wait}</small>}
                  {wait && !withdrawn && !view.isSponsor && (
                    <AskSponsor
                      view={view}
                      topic="suggestion"
                      label={t("web.tasks.taskPage.askSponsorAboutAgent", {
                        sponsor: personFirstName(view.scene.sponsor),
                        agent,
                      })}
                    />
                  )}
                </span>
                {!withdrawn && !pickedUp && view.onWithdrawSuggestion && (
                  <Button
                    size={view.buttonSize}
                    variant="ghost"
                    onClick={() => {
                      view.onWithdrawSuggestion?.(id);
                      setAnnouncement(
                        t("web.tasks.taskPage.suggestionWithdrawnAnnouncement"),
                      );
                    }}
                  >
                    {t("web.tasks.taskPage.withdrawAction")}
                  </Button>
                )}
              </li>
            ),
          )}
        </ul>
      )}
    </section>
  );
}

function Letters({ sent, total }: NonNullable<NowContent["emails"]>) {
  return (
    <ol className={css.letters} aria-hidden="true">
      {Array.from({ length: total }, (_, index) => (
        <li key={index} data-sent={index < sent || undefined}>
          <Icon icon={Mail} />
        </li>
      ))}
    </ol>
  );
}

// A task's steps have no upper limit, and past 20 the marks are narrower than tall on a 320px screen.
const maxStepMarks = 20;

function Steps({
  current,
  total,
  agent,
}: NonNullable<NowContent["steps"]> & { agent: string }) {
  return (
    <div className={css.steps}>
      <StepsLine agent={agent} done={current} total={total} />
      {total <= maxStepMarks && (
        <div className={css.stepMarks} aria-hidden="true">
          {Array.from({ length: total }, (_, index) => (
            <span
              key={index}
              data-step={
                index + 1 < current || current === total
                  ? "complete"
                  : index + 1 === current
                    ? "current"
                    : "later"
              }
            />
          ))}
        </div>
      )}
    </div>
  );
}

function TaskMarkdown(props: ComponentProps<typeof MarkdownView>) {
  const container = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const root = container.current;
    if (!root) return;
    const boxes = Array.from(
      new Set([
        ...Array.from(
          root.querySelectorAll("table"),
          (table) => table.parentElement,
        ),
        ...root.querySelectorAll("pre"),
      ]),
    ).filter((box): box is HTMLElement => box instanceof HTMLElement);
    if (!boxes.length) return;
    let active = true;
    const syncAll = () => {
      for (const box of boxes) showScrollEdges(box);
    };
    const cleanups = boxes.map((box) => {
      box.dataset.markdownScroll = "";
      const sync = () => {
        showScrollEdges(box);
      };
      sync();
      box.addEventListener("scroll", sync, { passive: true });
      const observer = new ResizeObserver(sync);
      observer.observe(box);
      if (box.firstElementChild) observer.observe(box.firstElementChild);
      return () => {
        box.removeEventListener("scroll", sync);
        observer.disconnect();
        delete box.dataset.markdownScroll;
        box.removeAttribute("data-fade-start");
        box.removeAttribute("data-fade-end");
      };
    });
    void document.fonts.ready.then(() => {
      if (active) syncAll();
    });
    return () => {
      active = false;
      for (const cleanup of cleanups) cleanup();
    };
  }, [props.markdown, props.variant]);

  return (
    <div ref={container} className={css.markdownWrap}>
      <MarkdownView {...props} />
    </div>
  );
}

function PlainNotices({ notices }: { notices?: readonly string[] }) {
  if (!notices?.length) return null;
  return (
    <>
      {notices.map((line, index) => (
        <p key={`${String(index)}-${line}`} dir="auto">
          {line}
        </p>
      ))}
    </>
  );
}

function Drafts({
  result,
  notices,
  items,
  navigate,
}: {
  result?: string;
  notices?: readonly string[];
  items: readonly Draft[];
  navigate: (href: string) => void;
}) {
  const t = useTranslations();
  const format = useFormats();
  const headingId = useId();
  return (
    <section className={css.drafts} aria-labelledby={headingId}>
      <h2 id={headingId}>{t("web.tasks.taskPage.resultSoFar")}</h2>
      {result && (
        <TaskMarkdown
          markdown={result}
          variant="compact"
          headingLevel={3}
          topDepth="first"
        />
      )}
      <PlainNotices notices={notices} />
      {items.length > 0 && (
        <ul>
          {items.map(
            ({
              id,
              label,
              href,
              kind,
              thumbnailPreview,
              size,
              unscanned,
              cantOpenNotice,
              host,
              url,
            }) => {
              const draft = kind !== "link";
              return (
                <li key={id}>
                  <FileTile
                    draft={draft}
                    variant="row"
                    wrapName={kind === "link"}
                    name={label}
                    kind={
                      kind && host ? (
                        <>
                          {fileKindName(t, kind)} · <HostText host={host} />
                        </>
                      ) : (
                        kind && fileKindName(t, kind)
                      )
                    }
                    size={size === undefined ? undefined : format.size(size)}
                    unscanned={unscanned}
                    cantOpenNotice={cantOpenNotice}
                    href={href ?? url}
                    target={url ? "_blank" : undefined}
                    rel={url ? "noopener noreferrer" : undefined}
                    plain={!href && !url}
                    onClick={
                      href
                        ? (event) => {
                            followRouteLink(event, href, navigate);
                          }
                        : undefined
                    }
                    preview={
                      thumbnailPreview ??
                      (kind
                        ? { kind: "cover", file: { kind, draft } }
                        : { kind: "pdf", draw: "doc", title: "", sub: "" })
                    }
                  />
                </li>
              );
            },
          )}
        </ul>
      )}
    </section>
  );
}

export function outlineChapter(view: TaskView) {
  const chapters = view.content.history;
  // Panels keep their outline button: only the full page links to the live view.
  const linked =
    view.layout === "page" &&
    !view.embedded &&
    isReleased("live_view", view.navigation.released);
  if (!chapters?.length || linked) return undefined;
  return Math.max(...chapters.map(({ number }) => number));
}

export function NowView({
  view,
  content,
  compact = false,
  phoneFull = false,
}: {
  view: TaskView;
  content?: NowContent;
  compact?: boolean;
  phoneFull?: boolean;
}) {
  const t = useTranslations();
  const [live, setLive] = useState(compact);
  const outlineId = useId();
  const statusHeadingId = useId();
  if (!content && !phoneFull) return null;
  const { scene } = view;
  const isQuiet =
    scene.tone === "quiet" ||
    Boolean(view.quietPrompt || view.quietSponsor || content?.quietPrompt);
  const canCopy =
    Boolean(view.quietPrompt) &&
    (!view.phone || phoneFull || Boolean(scene.ask));
  const askQuiet =
    Boolean(content?.quietPrompt) &&
    view.canAct &&
    !view.isSponsor &&
    view.onAskSponsor;
  const historyChapter = outlineChapter(view);
  const hasOutline =
    historyChapter !== undefined || Boolean(content?.chapters?.length);
  const displayOutline = view.phone || compact || historyChapter !== undefined;
  const outlineOpen = historyChapter === undefined && live;
  // The full page follows a run on its own page; panels keep the embedded outline.
  const liveHref =
    !compact && view.layout === "page" && !view.embedded
      ? sceneRouteHref(view.webBase ?? "", view, "task_live", view.taskKey)
      : undefined;
  const toggleOutline = () => {
    if (historyChapter === undefined) setLive(!live);
    else view.openHistory(historyChapter);
  };
  const outlineState =
    historyChapter === undefined
      ? { "aria-expanded": live, "aria-controls": live ? outlineId : undefined }
      : { "data-history-strip": "" };
  const asked = content?.waitingFor && scene.ask;
  const sentence = asked || content?.headline;
  const speaker =
    content?.headlineBy === undefined ? scene.agent : content.headlineBy;
  const speakerHarness =
    content?.headlineBy === undefined
      ? scene.harness
      : content.headlineByHarness;
  const canSuggest =
    view.canAct &&
    (Boolean(view.onSuggest) || Boolean(content?.suggestions?.length));
  const drafts = content?.drafts ?? [];
  const hasFigure = Boolean(
    content?.emails || content?.steps || content?.looking?.length,
  );
  if (phoneFull) {
    const emailTotal = content?.emails?.total ?? 0;
    const stepTotal = content?.steps?.total ?? 0;
    const progressCurrent = content?.emails
      ? content.emails.sent
      : content?.steps?.current;
    const progressTotal = content?.emails ? emailTotal : stepTotal;
    const progressText = content?.emails
      ? t("web.tasks.taskPage.phoneProgressChecked", {
          done: content.emails.sent,
          total: emailTotal,
        })
      : content?.steps
        ? t("web.tasks.taskPage.phoneProgressSteps", {
            done: content.steps.current,
            total: stepTotal,
          })
        : undefined;
    const percent =
      progressTotal > 0 && progressCurrent !== undefined
        ? Math.min(100, Math.max(0, (progressCurrent / progressTotal) * 100))
        : 0;
    const liveButton = liveHref ? (
      <Button
        render={<a href={liveHref} />}
        variant="secondary"
        size="touch"
        onClick={(event) => {
          followRouteLink(event, liveHref, view.navigate);
        }}
      >
        {t("web.tasks.taskPage.openLiveView")}
      </Button>
    ) : hasOutline ? (
      <Button
        variant="secondary"
        size="touch"
        {...outlineState}
        onClick={toggleOutline}
      >
        {t("web.tasks.taskPage.openLiveView")}
      </Button>
    ) : null;
    const quietPrimary = isQuiet ? (
      view.quietPrompt ? (
        <PromptCopyAction
          variant="primary"
          size="touch"
          text={view.quietPrompt}
          label={t("web.tasks.taskReview.copyPromptShort")}
          fallbackLabel={t("web.tasks.taskPage.continuePromptCopyFallback")}
        />
      ) : (
        (view.quietSponsor ??
        (askQuiet && (
          <AskSponsor
            view={view}
            topic="quiet"
            label={t("web.tasks.taskPage.askSponsorAboutAgent", {
              sponsor: personFirstName(scene.sponsor),
              agent: scene.agent,
            })}
          />
        )))
      )
    ) : null;
    const statusHeading = progressText ?? content?.headline ?? scene.word;
    const statusSub = scene.why || content?.elapsed;
    const quietHeading = content?.headline ?? scene.word;
    return (
      <>
        <PhoneTaskScreen
          center={
            <>
              <Mark
                name={speaker ?? scene.agent}
                harness={speakerHarness}
                size="xl"
              />
              {isQuiet ? (
                <>
                  <h2 className={css.phoneStatusHeading}>
                    {content?.headline ? (
                      <q dir="auto">{content.headline}</q>
                    ) : (
                      scene.word
                    )}
                  </h2>
                  {scene.word !== quietHeading && (
                    <p className={css.phoneMuted}>{scene.word}</p>
                  )}
                </>
              ) : (
                <>
                  <h2 id={statusHeadingId} className={css.phoneStatusHeading}>
                    {statusHeading}
                  </h2>
                  {statusSub && statusSub !== statusHeading && (
                    <p className={css.phoneMuted}>{statusSub}</p>
                  )}
                  {progressTotal > 0 && (
                    <div
                      className={css.phoneProgress}
                      role="progressbar"
                      aria-labelledby={statusHeadingId}
                      aria-valuenow={progressCurrent}
                      aria-valuemin={0}
                      aria-valuemax={progressTotal}
                    >
                      <i style={{ inlineSize: `${String(percent)}%` }} />
                    </div>
                  )}
                </>
              )}
            </>
          }
          foot={
            <>
              {quietPrimary}
              {liveButton}
              <SeeDetailsLine view={view} />
            </>
          }
        />
        {historyChapter === undefined && content?.chapters && (
          <PhoneSheet open={outlineOpen} onOpenChange={setLive}>
            <PhoneSheetContent
              variant="question"
              size="tall"
              title={t("web.tasks.taskPage.outlineLabel")}
              context={scene.title}
              detail={
                <ChapterSpine chapters={content.chapters} variant="down" />
              }
            >
              {null}
            </PhoneSheetContent>
          </PhoneSheet>
        )}
      </>
    );
  }
  if (!content) return null;
  const body = Boolean(
    sentence ||
    hasFigure ||
    hasOutline ||
    liveHref ||
    canCopy ||
    view.quietSponsor ||
    askQuiet ||
    canSuggest ||
    content.result ||
    drafts.length > 0,
  );
  if (!body) return null;
  return (
    <div
      className={css.now}
      data-working=""
      data-phone={view.phone || undefined}
    >
      {sentence && (
        <div className={css.sentence}>
          {speaker && (
            <span className={css.pair} aria-hidden="true">
              <Mark name={speaker} size="lg" />
              {content.waitingFor && !view.phone && (
                <>
                  <Icon icon={ArrowRight} />
                  <Mark name={content.waitingFor} size="lg" />
                </>
              )}
            </span>
          )}
          <p>
            {speaker ? (
              <small>
                {content.waitingFor
                  ? t.rich("web.tasks.taskPage.agentAskedPerson", {
                      agent: () => (
                        <Name name={speaker} harness={speakerHarness} />
                      ),
                      who: () => (
                        <Who name={content.waitingFor ?? ""} size="xs" />
                      ),
                    })
                  : t.rich("web.tasks.taskPage.agentSays", {
                      agent: () => (
                        <Name name={speaker} harness={speakerHarness} />
                      ),
                    })}
              </small>
            ) : (
              <small>{t("web.tasks.taskPage.latestCheckpoint")}</small>
            )}
            <strong>
              {content.waitingFor && scene.ask ? (
                <QuestionDetails ask={scene.ask}>
                  <q dir="auto">{scene.ask.title}</q>
                </QuestionDetails>
              ) : (
                <bdi>{content.headline}</bdi>
              )}
            </strong>
          </p>
        </div>
      )}
      {hasFigure && (
        <div className={css.workingFigure}>
          {content.emails && <Letters {...content.emails} />}
          {content.steps && (
            <Steps {...content.steps} agent={speaker ?? scene.agent} />
          )}
          {!!content.looking?.length && (
            <div className={css.presence}>
              {content.looking.map((name) => (
                <span key={name}>
                  {t.rich("web.tasks.taskPage.personIsLooking", {
                    who: () => <Who name={name} size="xs" />,
                  })}
                </span>
              ))}
            </div>
          )}
        </div>
      )}
      <div className={css.workControls}>
        {(liveHref ||
          hasOutline ||
          canCopy ||
          view.quietSponsor ||
          askQuiet) && (
          <div className={css.way}>
            {liveHref ? (
              <Button
                render={<a href={liveHref} />}
                size={view.buttonSize}
                leadingIcon={Waypoints}
                onClick={(event) => {
                  followRouteLink(event, liveHref, view.navigate);
                }}
              >
                {t("web.tasks.taskPage.openLiveView")}
              </Button>
            ) : (
              hasOutline &&
              (view.phone ? (
                <button
                  type="button"
                  className={css.outlineRow}
                  {...outlineState}
                  onClick={toggleOutline}
                >
                  <span>
                    {t(
                      outlineOpen
                        ? "web.tasks.taskPage.hideOutline"
                        : "web.tasks.taskPage.openOutline",
                    )}
                  </span>
                  <Icon icon={ChevronRight} />
                </button>
              ) : (
                <Button
                  size={view.buttonSize}
                  leadingIcon={Waypoints}
                  {...outlineState}
                  onClick={toggleOutline}
                >
                  {t(
                    outlineOpen
                      ? displayOutline
                        ? "web.tasks.taskPage.hideOutline"
                        : "web.tasks.taskPage.closeLiveView"
                      : displayOutline
                        ? "web.tasks.taskPage.openOutline"
                        : "web.tasks.taskPage.openLiveView",
                  )}
                </Button>
              ))
            )}
            {view.quietSponsor ??
              (askQuiet && (
                <AskSponsor
                  view={view}
                  topic="quiet"
                  label={t("web.tasks.taskPage.askSponsorAboutAgent", {
                    sponsor: personFirstName(scene.sponsor),
                    agent: scene.agent,
                  })}
                />
              ))}
            {canCopy && (
              <PromptCopyAction
                size={view.buttonSize}
                text={view.quietPrompt}
                label={t("web.tasks.taskReview.copyPromptForAgent", {
                  agent: scene.agent,
                })}
                fallbackLabel={t(
                  "web.tasks.taskPage.continuePromptCopyFallback",
                )}
              />
            )}
          </div>
        )}
        {outlineOpen && content.chapters && (
          <section
            id={outlineId}
            className={css.outline}
            aria-label={t(
              displayOutline
                ? "web.tasks.taskPage.outlineLabel"
                : "web.tasks.taskPage.liveViewLabel",
            )}
          >
            <ChapterSpine
              chapters={content.chapters}
              variant={displayOutline ? "down" : "across"}
            />
          </section>
        )}
        {canSuggest && (
          <Suggest view={view} suggestions={content.suggestions} />
        )}
        {(content.result ||
          Boolean(content.notices?.length) ||
          drafts.length > 0) && (
          <TaskFold
            label={t("web.tasks.taskPage.resultSoFar")}
            count={drafts.length || undefined}
          >
            <Drafts
              result={content.result}
              notices={content.notices}
              items={drafts}
              navigate={view.navigate}
            />
          </TaskFold>
        )}
      </div>
    </div>
  );
}

function RelatedTask({ view }: { view: TaskView }) {
  const related = view.scene.relatedTask;
  if (!related) return null;
  return (
    <Detail label={related.relation}>
      <Link
        href={related.href}
        onClick={(event) => {
          if (
            event.button !== 0 ||
            event.ctrlKey ||
            event.metaKey ||
            event.shiftKey ||
            event.altKey
          )
            return;
          event.preventDefault();
          view.navigate(related.href);
        }}
      >
        {related.title}
      </Link>
    </Detail>
  );
}

/** Who reported the failure, or null when the server ended the task. */
export function failureReporter(
  { agent }: Scene,
  { expired, failureBy }: FailedContent = {},
) {
  if (expired) return null;
  return failureBy === undefined ? agent : failureBy;
}

function ReportedReason({
  actor,
  words,
  failure,
  harness,
}: {
  actor: string | null;
  harness?: string;
  words: string;
  failure?: boolean;
}) {
  const t = useTranslations();
  if (!actor)
    return (
      <div className={css.sentence}>
        <p dir="auto">{words}</p>
      </div>
    );
  return (
    <div className={css.sentence}>
      <Mark name={actor} size="lg" />
      <p>
        <small>
          {t.rich(
            failure
              ? "web.tasks.taskPage.agentReportsFailed"
              : "web.tasks.taskPage.agentSays",
            {
              agent: () => <Name name={actor} harness={harness} />,
            },
          )}
        </small>
        <strong>
          <q>{words}</q>
        </strong>
      </p>
    </div>
  );
}

type Reason = { icon: LucideIcon; label: string; detail: ReactNode };

function ReasonRows({ rows }: { rows: readonly Reason[] }) {
  return (
    <dl className={css.reasons}>
      {rows.map(({ icon, label, detail }) => (
        <div key={label}>
          <dt>
            <Icon icon={icon} /> {label}
          </dt>
          <dd>{detail}</dd>
        </div>
      ))}
    </dl>
  );
}

function failedReasonRows(
  t: Translate,
  content: FailedContent,
  headingLevel: 2 | 3,
): Reason[] {
  const rows: Reason[] = [];
  if (content.result || content.notices?.length)
    rows.push({
      icon: FileText,
      label: t("web.tasks.taskPage.partialResultLabel"),
      detail: (
        <>
          {content.result && (
            <TaskMarkdown
              markdown={content.result}
              variant="compact"
              headingLevel={headingLevel}
              topDepth="first"
              className={css.reasonBody}
            />
          )}
          <PlainNotices notices={content.notices} />
        </>
      ),
    });
  for (const [icon, label, words] of [
    [RotateCcw, t("web.tasks.taskPage.triedLabel"), content.tried],
    [FileX, t("web.tasks.taskPage.needsLabel"), content.needs],
    [ArrowRight, t("web.tasks.taskPage.sectionNext"), content.next],
  ] as const)
    if (words) rows.push({ icon, label, detail: words });
  return rows;
}

function canceledReasonRows(
  t: Translate,
  content: CanceledContent,
  headingLevel: 2 | 3,
): Reason[] {
  const rows: Reason[] = [];
  if (content.result || content.notices?.length)
    rows.push({
      icon: FileText,
      label: t("web.tasks.taskPage.partialResultLabel"),
      detail: (
        <>
          {content.result && (
            <TaskMarkdown
              markdown={content.result}
              variant="compact"
              headingLevel={headingLevel}
              topDepth="first"
              className={css.reasonBody}
            />
          )}
          <PlainNotices notices={content.notices} />
        </>
      ),
    });
  else if (content.partial)
    rows.push({
      icon: FileText,
      label: t("web.tasks.taskPage.partialResultLabel"),
      detail: content.partial,
    });
  if (content.replacement) {
    const { href, label, agent, harness, state } = content.replacement;
    rows.unshift({
      icon: ArrowRight,
      label: t("web.tasks.taskPage.supersededByLabel"),
      detail: (
        <span className={css.replacement}>
          <Link href={href}>{label}</Link>
          <small>
            <Who name={agent} size="xs" harness={harness} /> · {state}
          </small>
        </span>
      ),
    });
  }
  return rows;
}

export function failedActivityCount(
  t: Translate,
  content?: FailedContent,
  headingLevel: 2 | 3 = 2,
): number {
  return content ? failedReasonRows(t, content, headingLevel).length : 0;
}

/** Failure details rendered inside the single closed Activity fold on desktop. */
export function FailedActivityDetails({
  view,
  content,
}: {
  view: TaskView;
  content?: FailedContent;
}) {
  const t = useTranslations();
  if (!content) return null;
  const rows = failedReasonRows(t, content, underTitle(view));
  if (!rows.length) return null;
  return <ReasonRows rows={rows} />;
}

function nowBodyFlags(view: TaskView, content?: NowContent) {
  if (!content) return null;
  const { scene } = view;
  const canCopy =
    Boolean(view.quietPrompt) && (!view.phone || Boolean(scene.ask));
  const askQuiet =
    Boolean(content.quietPrompt) &&
    view.canAct &&
    !view.isSponsor &&
    Boolean(view.onAskSponsor);
  const historyChapter = outlineChapter(view);
  const hasOutline =
    historyChapter !== undefined || Boolean(content.chapters?.length);
  const liveHref =
    view.layout === "page" && !view.embedded
      ? sceneRouteHref(view.webBase ?? "", view, "task_live", view.taskKey)
      : undefined;
  const asked = content.waitingFor && scene.ask;
  const sentence = Boolean(asked || content.headline);
  const canSuggest =
    view.canAct &&
    (Boolean(view.onSuggest) || Boolean(content.suggestions?.length));
  const drafts = content.drafts ?? [];
  const hasFigure = Boolean(
    content.emails || content.steps || content.looking?.length,
  );
  const hasResultSoFar = Boolean(
    content.result || content.notices?.length || drafts.length > 0,
  );
  const hasAny =
    sentence ||
    hasFigure ||
    hasOutline ||
    Boolean(liveHref) ||
    canCopy ||
    Boolean(view.quietSponsor) ||
    askQuiet ||
    canSuggest ||
    hasResultSoFar;
  return {
    hasAny,
    sentence,
    hasFigure,
    hasOutline,
    liveHref: Boolean(liveHref),
    canCopy,
    quietSponsor: Boolean(view.quietSponsor),
    askQuiet,
    canSuggest,
    draftsCount: drafts.length,
    hasResultSoFar,
    suggestionsCount: content.suggestions?.length ?? 0,
  };
}

export function hasNowBody(view: TaskView, content?: NowContent): boolean {
  return Boolean(nowBodyFlags(view, content)?.hasAny);
}

/** Counts visible items rendered inside Activity when there are no checkpoints yet. */
export function nowActivityCount(view: TaskView, content?: NowContent): number {
  const flags = nowBodyFlags(view, content);
  if (!flags?.hasAny) return 0;
  return (
    Number(flags.sentence) +
    Number(flags.hasFigure) +
    Number(flags.hasOutline || flags.liveHref) +
    Number(flags.canCopy || flags.quietSponsor || flags.askQuiet) +
    (flags.suggestionsCount > 0
      ? flags.suggestionsCount
      : Number(flags.canSuggest)) +
    (flags.draftsCount > 0 ? flags.draftsCount : Number(flags.hasResultSoFar))
  );
}

/** Working status, live view action, suggestion box, and drafts tucked into Activity while a question waits. */
export function NowActivityDetails({
  view,
  content,
}: {
  view: TaskView;
  content?: NowContent;
}) {
  if (!hasNowBody(view, content)) return null;
  return <NowView view={view} content={content} />;
}

export function FailedView({
  view,
  content,
  phoneFull = false,
  retry,
}: {
  view: TaskView;
  content?: FailedContent;
  phoneFull?: boolean;
  retry?: ReactNode;
}) {
  const t = useTranslations();
  const [manual, setManual] = useState<string>();
  const [manualAttempt, setManualAttempt] = useState(0);
  if (!content && !phoneFull) return null;
  const failure = content?.expired ? undefined : content?.failure;
  const prompt =
    view.decisionAsk?.kind === "prompt" ? view.decisionAsk.prompt : undefined;
  const reporter = content ? failureReporter(view.scene, content) : undefined;
  const reporterHarness =
    content?.failureBy === undefined
      ? view.scene.harness
      : content.failureByHarness;
  if (phoneFull) {
    const failedHeading = failure ?? view.scene.word;
    const failedSub = view.scene.settledAge
      ? t("web.tasks.taskPage.failedAgo", {
          age: view.scene.settledAge,
        })
      : view.scene.word;
    return (
      <PhoneTaskScreen
        center={
          <>
            <Mark
              name={reporter ?? view.scene.agent}
              harness={reporterHarness}
              size="xl"
            />
            <h2 className={css.phoneStatusHeading}>
              {failure ? <q dir="auto">{failure}</q> : view.scene.word}
            </h2>
            {failedSub !== failedHeading && (
              <p className={css.phoneMuted}>{failedSub}</p>
            )}
          </>
        }
        foot={
          <>
            {prompt ? (
              <PromptCopyAction
                variant="primary"
                size="touch"
                text={prompt.text}
                label={t("web.tasks.taskReview.copyPromptShort")}
                fallbackLabel={t("web.tasks.taskPage.taskPromptCopyFallback")}
              />
            ) : (
              retry
            )}
            <SeeDetailsLine view={view} />
          </>
        }
      />
    );
  }
  if (!content || !failure) return null;
  const showFailedCard = !view.phone && Boolean(failure) && Boolean(prompt);
  const hint =
    prompt?.hint ||
    (view.scene.agent
      ? t("web.tasks.taskPage.pasteInNamedAgentChat", {
          agent: view.scene.agent,
        })
      : t("web.tasks.taskPage.pasteInAgentChat"));
  return (
    <div className={css.now} data-phone={view.phone || undefined}>
      {showFailedCard && failure && prompt ? (
        <section className={css.failedCard} data-failed-card="">
          {reporter && (
            <div className={css.failedCardHead}>
              <Mark name={reporter} harness={reporterHarness} size="lg" />
              <span>
                {t.rich("web.tasks.taskPage.agentSays", {
                  agent: () => <Name name={reporter} />,
                })}
              </span>
            </div>
          )}
          <strong className={css.failedCardTitle}>
            <q dir="auto">{failure}</q>
          </strong>
          <p className={css.failedCardHint}>{hint}</p>
          <div className={css.failedCardActions}>
            <CopyButton
              variant="primary"
              size="lg"
              text={prompt.text}
              label={t("web.tasks.taskReview.copyPromptShort")}
              copiedLabel={t("web.tasks.taskPage.copied")}
              persistFailure
              failureAnnouncement=""
              onResult={(result) => {
                setManual(result === "failed" ? prompt.text : undefined);
                if (result === "failed") {
                  setManualAttempt((attempt) => attempt + 1);
                }
              }}
            />
          </div>
          {manual === prompt.text && (
            <ManualCopy
              key={manualAttempt}
              label={t("web.tasks.taskPage.taskPromptCopyFallback")}
              value={prompt.text}
              hideFailurePrefix
            />
          )}
        </section>
      ) : (
        failure && (
          <ReportedReason
            actor={reporter ?? null}
            harness={reporterHarness}
            words={failure}
            failure
          />
        )
      )}
    </div>
  );
}

export function DeliveredWork({
  view,
  content,
}: {
  view: TaskView;
  content?: DeliveredContent;
}) {
  if (!content) return null;
  const notices = content.notices?.length ? (
    <PlainNotices notices={content.notices} />
  ) : null;
  if (content.markdown)
    return (
      <div className={css.delivered}>
        <TaskMarkdown
          markdown={content.markdown}
          headingLevel={underTitle(view)}
          topDepth="first"
        />
        {notices}
      </div>
    );
  if (!content.document) {
    return notices ? <div className={css.delivered}>{notices}</div> : null;
  }
  return (
    <div className={css.delivered}>
      <Paper doc={content.document} continuous />
      {notices}
    </div>
  );
}

function TaskReferenceRow({ item }: { item: TaskReference }) {
  return (
    <Link href={item.href} className={css.dependency}>
      {item.agent ? (
        <Mark name={item.agent} size="md" />
      ) : (
        <span className={css.noAgent} aria-hidden="true" />
      )}
      <span>
        <strong>{item.label}</strong>
        <small>
          {item.state}
          {item.agent && (
            <>
              {" · "}
              <Name name={item.agent} harness={item.harness} />
            </>
          )}
        </small>
      </span>
    </Link>
  );
}

export function Subtasks({ view }: { view: TaskView }) {
  const t = useTranslations();
  const { subtasks } = view.content;
  if (!subtasks) return null;
  return (
    <section
      className={css.subtasks}
      data-phone={view.phone || undefined}
      aria-label={t("web.tasks.taskPage.subtasksLabel")}
    >
      <p>{t("web.tasks.taskPage.subtasksLabel")}</p>
      {subtasks.items.map((item) => (
        <TaskReferenceRow key={item.href + item.label} item={item} />
      ))}
      {subtasks.more && <small>{subtasks.more}</small>}
    </section>
  );
}

export function PlannedView({
  view,
  content,
  phoneFull = false,
  claimOffer,
  offerConnect,
}: {
  view: TaskView;
  content?: PlannedContent;
  phoneFull?: boolean;
  claimOffer?: WaitingAction;
  offerConnect?: ReactNode;
}) {
  const t = useTranslations();
  const { scene } = view;
  const { blockedBy = [], blocks = [], knowledge = [] } = content ?? {};
  if (phoneFull) {
    return (
      <PhoneTaskScreen
        center={
          <>
            <Mark name={scene.agent} harness={scene.harness} size="xl" />
            <h2 className={css.phoneQuestionHeading}>
              {content?.status || scene.word}
            </h2>
            {scene.why && scene.why !== (content?.status || scene.word) && (
              <p className={css.phoneMuted}>{scene.why}</p>
            )}
            {blockedBy.length > 0 && (
              <div className={css.phoneBlockers}>
                {blockedBy.map((item) => (
                  <TaskReferenceRow
                    key={`${item.href} ${item.label}`}
                    item={item}
                  />
                ))}
              </div>
            )}
            {offerConnect}
          </>
        }
        foot={
          <>
            {claimOffer?.copyText ? (
              <PromptCopyAction
                variant="primary"
                size="touch"
                text={claimOffer.copyText}
                label={
                  claimOffer.openLabel ||
                  t("web.tasks.taskReview.copyPromptShort")
                }
                fallbackLabel={t("web.tasks.taskPage.taskPromptCopyFallback")}
              />
            ) : null}
            <SeeDetailsLine view={view} />
          </>
        }
      />
    );
  }
  if (!content) return null;
  const body =
    blockedBy.length > 0 || blocks.length > 0 || knowledge.length > 0;
  if (!body) return null;
  return (
    <div className={css.now} data-phone={view.phone || undefined}>
      {blockedBy.length > 0 && (
        <ol
          className={css.path}
          aria-label={t("web.tasks.taskPage.whatComesFirst")}
        >
          <li>
            {blockedBy.map((item) => (
              <TaskReferenceRow
                key={`${item.href} ${item.label}`}
                item={item}
              />
            ))}
          </li>
          <li aria-hidden="true">
            <Icon icon={ArrowRight} />
          </li>
          <li data-here="">
            <span className={css.dependency}>
              <Mark name={scene.agent} size="md" />
              <span>
                <strong>{scene.title}</strong>
                {content.status && <small>{content.status}</small>}
              </span>
            </span>
          </li>
        </ol>
      )}
      {blocks.length > 0 && (
        <TaskFold
          label={t("web.tasks.taskPage.blockedTasksLabel")}
          count={blocks.length}
        >
          <section
            className={css.taskRefs}
            aria-label={t("web.tasks.taskPage.blockedTasksLabel")}
          >
            <p>{t("web.tasks.taskPage.blockedByThisTask")}</p>
            {blocks.map((item) => (
              <TaskReferenceRow
                key={`${item.href} ${item.label}`}
                item={item}
              />
            ))}
          </section>
        </TaskFold>
      )}
      {knowledge.length > 0 && (
        <TaskFold
          label={t("web.tasks.taskPage.knowledgeLabel")}
          count={knowledge.length}
        >
          <ul className={css.references}>
            {knowledge.map((entry) => (
              <li key={entry.label}>
                <Link href={entry.href} className={css.reference}>
                  <Icon icon={BookOpen} className={css.rowMark} />
                  <span>
                    <strong>{entry.label}</strong>
                    <small>
                      {entry.removed
                        ? t("web.tasks.taskPage.removed")
                        : t.rich("web.tasks.taskPage.knowledgeAgentFollows", {
                            agent: scene.agent,
                            bdi: (chunks) => <bdi>{chunks}</bdi>,
                          })}
                    </small>
                  </span>
                </Link>
              </li>
            ))}
          </ul>
        </TaskFold>
      )}
    </div>
  );
}

export function CanceledView({
  view,
  content,
  phoneFull = false,
}: {
  view: TaskView;
  content?: CanceledContent;
  phoneFull?: boolean;
}) {
  const t = useTranslations();
  const [manualFollowUp, setManualFollowUp] = useState<string>();
  const [manualFollowUpAttempt, setManualFollowUpAttempt] = useState(0);
  if (!content && !phoneFull) return null;
  const why = view.cancelReason || content?.why;
  const actor = view.cancelReason ? view.scene.viewer : content?.actor;
  const followUp =
    view.availability === "ready" ? content?.followUpPrompt : undefined;
  const sideEffect = content?.sideEffect;
  if (phoneFull) {
    const canceledHeading = why ?? view.scene.word;
    const canceledSub = view.scene.settledAge
      ? t("web.tasks.taskPage.canceledAgo", {
          age: view.scene.settledAge,
        })
      : view.scene.word;
    return (
      <PhoneTaskScreen
        center={
          <>
            <Mark
              name={actor ?? view.scene.agent}
              harness={view.cancelReason ? undefined : content?.actorHarness}
              size="xl"
            />
            <h2 className={css.phoneQuestionHeading}>
              {why ? <q dir="auto">{why}</q> : view.scene.word}
            </h2>
            {canceledSub !== canceledHeading && (
              <p className={css.phoneMuted}>{canceledSub}</p>
            )}
            {sideEffect && (
              <p className={css.phoneSideEffect}>
                <strong>{t("web.tasks.taskPage.sideEffectsLabel")}:</strong>{" "}
                {sideEffect}
              </p>
            )}
          </>
        }
        foot={
          <>
            {followUp && (
              <PromptCopyAction
                variant="primary"
                size="touch"
                text={followUp}
                label={t("web.tasks.taskReview.copyPromptShort")}
                fallbackLabel={t(
                  "web.tasks.taskPage.followUpPromptCopyFallback",
                )}
              />
            )}
            <SeeDetailsLine view={view} />
          </>
        }
      />
    );
  }
  if (!content) return null;
  const rows = canceledReasonRows(t, content, underTitle(view));
  if (!why && !sideEffect && rows.length === 0 && !followUp) return null;
  return (
    <div className={css.now} data-phone={view.phone || undefined}>
      {why && (
        <ReportedReason
          actor={actor ?? null}
          harness={view.cancelReason ? undefined : content.actorHarness}
          words={why}
        />
      )}
      {sideEffect && (
        <ReasonRows
          rows={[
            {
              icon: Layers,
              label: t("web.tasks.taskPage.sideEffectsLabel"),
              detail: sideEffect,
            },
          ]}
        />
      )}
      {followUp && (
        <>
          <CopyButton
            size={view.buttonSize}
            className={css.followUp}
            text={followUp}
            label={t("web.tasks.taskPage.copyFollowUpPrompt")}
            copiedLabel={t("web.tasks.taskPage.copied")}
            persistFailure
            failureAnnouncement=""
            onResult={(result) => {
              if (result === "failed")
                setManualFollowUpAttempt((attempt) => attempt + 1);
              setManualFollowUp(result === "failed" ? followUp : undefined);
            }}
          />
          {manualFollowUp === followUp && (
            <ManualCopy
              key={manualFollowUpAttempt}
              label={t("web.tasks.taskPage.followUpPromptCopyFallback")}
              value={manualFollowUp}
              hideFailurePrefix
            />
          )}
        </>
      )}
      {rows.length > 0 && (
        <TaskFold
          label={t("web.tasks.taskPage.whatHappenedTab")}
          count={rows.length}
        >
          <ReasonRows rows={rows} />
        </TaskFold>
      )}
    </div>
  );
}

/** Secondary controls moved into phone Details so the first phone screen stays minimal. */
export function PhoneTaskExtraDetails({ view }: { view: TaskView }) {
  const t = useTranslations();
  const [promptShown, setPromptShown] = useState(false);
  const [outlineShown, setOutlineShown] = useState(false);
  const { scene, content } = view;
  const now = content.now;
  const failed = content.failed;
  const canceled = content.canceled;
  const planned = content.planned;
  const historyChapter = outlineChapter(view);
  const liveHref =
    scene.kind === "now" && view.layout === "page" && !view.embedded
      ? sceneRouteHref(view.webBase ?? "", view, "task_live", view.taskKey)
      : undefined;
  const hasOutline =
    scene.kind === "now" &&
    (historyChapter !== undefined || Boolean(now?.chapters?.length));
  const showLiveControl =
    scene.kind === "now" &&
    Boolean(scene.ask) &&
    (Boolean(liveHref) || hasOutline);
  const hasNowHeadline = scene.kind === "now" && Boolean(now?.headline);
  const canSuggest =
    scene.kind === "now" &&
    view.canAct &&
    (Boolean(view.onSuggest) || Boolean(now?.suggestions?.length));
  const drafts = now?.drafts ?? [];
  const hasDrafts =
    scene.kind === "now" &&
    Boolean(now?.result || now?.notices?.length || drafts.length > 0);
  const whatHappenedRows =
    scene.kind === "failed" && failed
      ? failedReasonRows(t, failed, 3)
      : scene.kind === "canceled" && canceled
        ? canceledReasonRows(t, canceled, 3)
        : [];
  const checkedPrompt =
    view.decisionAsk?.kind === "prompt"
      ? view.decisionAsk.prompt
      : view.quietPrompt
        ? {
            text: view.quietPrompt,
            hint: scene.agent
              ? t("web.tasks.taskPage.pasteInNamedAgentChat", {
                  agent: scene.agent,
                })
              : t("web.tasks.taskPage.pasteInAgentChat"),
          }
        : scene.kind === "canceled" &&
            view.availability === "ready" &&
            canceled?.followUpPrompt
          ? {
              text: canceled.followUpPrompt,
              hint: scene.agent
                ? t("web.tasks.taskPage.pasteInNamedAgentChat", {
                    agent: scene.agent,
                  })
                : t("web.tasks.taskPage.pasteInAgentChat"),
            }
          : undefined;
  const hasPlannedExtra =
    scene.kind === "planned" &&
    Boolean(planned?.blocks?.length || planned?.knowledge?.length);
  const showCanceledComments =
    scene.kind === "canceled" && Boolean(view.resultComments);
  if (
    !canSuggest &&
    !hasDrafts &&
    whatHappenedRows.length === 0 &&
    !checkedPrompt &&
    !hasPlannedExtra &&
    !showCanceledComments &&
    !hasNowHeadline &&
    !showLiveControl
  ) {
    return null;
  }
  return (
    <div className={css.phoneExtra}>
      {showLiveControl &&
        (liveHref ? (
          <Button
            render={<a href={liveHref} />}
            variant="secondary"
            size="touch"
            onClick={(event) => {
              view.setDetailsOpen(false);
              followRouteLink(event, liveHref, view.navigate);
            }}
          >
            {t("web.tasks.taskPage.openLiveView")}
          </Button>
        ) : historyChapter !== undefined ? (
          <Button
            variant="secondary"
            size="touch"
            data-history-strip=""
            onClick={() => {
              view.setDetailsOpen(false);
              view.openHistory(historyChapter);
            }}
          >
            {t("web.tasks.taskPage.openLiveView")}
          </Button>
        ) : now?.chapters ? (
          <TaskFold
            label={t("web.tasks.taskPage.openLiveView")}
            count={now.chapters.length}
            open={outlineShown}
            onOpenChange={setOutlineShown}
          >
            <ChapterSpine chapters={now.chapters} variant="down" />
          </TaskFold>
        ) : null)}
      {checkedPrompt && (
        <div className={css.phonePromptReveal}>
          <Button
            variant="ghost"
            size="touch"
            aria-expanded={promptShown}
            onClick={() => {
              setPromptShown(!promptShown);
            }}
          >
            {t(
              promptShown
                ? "web.tasks.taskPage.hidePrompt"
                : "web.tasks.taskPage.showPrompt",
            )}
          </Button>
          {promptShown && (
            <>
              <p className={css.failedCardPrompt}>{checkedPrompt.text}</p>
              <p className={css.hint}>{checkedPrompt.hint}</p>
            </>
          )}
        </div>
      )}
      {scene.kind === "now" && now?.headline && (
        <p className={css.hint}>
          <bdi>{now.headline}</bdi>
        </p>
      )}
      {canSuggest && <Suggest view={view} suggestions={now?.suggestions} />}
      {hasDrafts && now && (
        <TaskFold
          label={t("web.tasks.taskPage.resultSoFar")}
          count={drafts.length || undefined}
        >
          <Drafts
            result={now.result}
            notices={now.notices}
            items={drafts}
            navigate={view.navigate}
          />
        </TaskFold>
      )}
      {whatHappenedRows.length > 0 && (
        <TaskFold
          label={t("web.tasks.taskPage.whatHappenedTab")}
          count={whatHappenedRows.length}
        >
          <ReasonRows rows={whatHappenedRows} />
        </TaskFold>
      )}
      {hasPlannedExtra && planned && (
        <>
          {planned.blocks && planned.blocks.length > 0 && (
            <TaskFold
              label={t("web.tasks.taskPage.blockedTasksLabel")}
              count={planned.blocks.length}
            >
              <section
                className={css.taskRefs}
                aria-label={t("web.tasks.taskPage.blockedTasksLabel")}
              >
                <p>{t("web.tasks.taskPage.blockedByThisTask")}</p>
                {planned.blocks.map((item) => (
                  <TaskReferenceRow
                    key={`${item.href} ${item.label}`}
                    item={item}
                  />
                ))}
              </section>
            </TaskFold>
          )}
          {planned.knowledge && planned.knowledge.length > 0 && (
            <TaskFold
              label={t("web.tasks.taskPage.knowledgeLabel")}
              count={planned.knowledge.length}
            >
              <ul className={css.references}>
                {planned.knowledge.map((entry) => (
                  <li key={entry.label}>
                    <Link href={entry.href} className={css.reference}>
                      <Icon icon={BookOpen} className={css.rowMark} />
                      <span>
                        <strong>{entry.label}</strong>
                        <small>
                          {entry.removed
                            ? t("web.tasks.taskPage.removed")
                            : t.rich(
                                "web.tasks.taskPage.knowledgeAgentFollows",
                                {
                                  agent: scene.agent,
                                  bdi: (chunks) => <bdi>{chunks}</bdi>,
                                },
                              )}
                        </small>
                      </span>
                    </Link>
                  </li>
                ))}
              </ul>
            </TaskFold>
          )}
        </>
      )}
      {showCanceledComments && view.resultComments && (
        <CommentsPanel
          record={view.resultComments}
          layout="result"
          phone
          labelId={view.resultCommentsHeading}
        />
      )}
    </div>
  );
}
