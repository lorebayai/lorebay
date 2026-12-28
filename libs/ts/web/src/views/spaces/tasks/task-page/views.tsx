import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import {
  ChapterSpine,
  type ChapterSpineChapter,
} from "@lorebay/ui/chapter-spine";
import { CopyButton } from "@lorebay/ui/copy-button";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { FileTile } from "@lorebay/ui/file-tile";
import type { FileKind } from "@lorebay/ui/file-thumbnail";
import { Icon } from "@lorebay/ui/icon";
import { MarkdownView } from "@lorebay/ui/markdown-view";
import { showScrollEdges } from "@lorebay/ui/scroll-edges";
import { TaskLink as Link } from "./frame";
import {
  Tabs,
  TabsIndicator,
  TabsList,
  TabsPanel,
  TabsTab,
} from "@lorebay/ui/tabs";
import { Textarea } from "@lorebay/ui/textarea";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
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
import { Mark, Name, StepsLine, Who } from "./frame";
import { TaskRecordFacts } from "./task-record";
import { isReleased } from "../../../../capabilities";
import {
  followRouteLink,
  sceneRouteHref,
} from "../../../../shell/route-navigation";
import { fileKindName } from "./files-model";
import { HostText } from "./host-text";
import { AskSponsor } from "./task-waiting";
import { AskQuietSponsor } from "./decision-dialogs";
import type { Scene } from "./model";
import { QuestionDetails } from "./request-details";
import { TaskFilesTab } from "./task-files-tab";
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
  /** Bytes. */
  size?: number;
  unscanned?: boolean;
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

function TwoTabs({
  view,
  first,
  children,
  details,
  withFiles = false,
}: {
  view: TaskView;
  first: string;
  children?: ReactNode;
  details: ReactNode;
  withFiles?: boolean;
}) {
  const t = useTranslations();
  const sections = [
    ...(children ? (["result"] as const) : []),
    ...(withFiles && (view.files.length || view.adding !== undefined)
      ? (["files"] as const)
      : []),
    "details" as const,
  ];
  const [fallback = "details"] = sections;
  const current = sections.find((section) => section === view.tab) ?? fallback;
  const list = <dl className={css.details}>{details}</dl>;
  if (sections.length === 1) return list;
  const tabClass = view.phone ? css.phoneTab : undefined;
  return (
    <Tabs
      value={current}
      onValueChange={(tab) => {
        if (tab === "result" || tab === "files" || tab === "details")
          view.setTab(tab);
      }}
    >
      <TabsList
        className={css.tabs}
        aria-label={t("web.tasks.taskPage.taskViewsLabel")}
      >
        {children && (
          <TabsTab className={tabClass} value="result">
            {first}
          </TabsTab>
        )}
        {sections.includes("files") && (
          <TabsTab className={tabClass} value="files">
            {t("web.tasks.taskPage.filesTab")}
          </TabsTab>
        )}
        <TabsTab className={tabClass} value="details">
          {t("web.tasks.taskPage.detailsTab")}
        </TabsTab>
        <TabsIndicator />
      </TabsList>
      {children && (
        <TabsPanel value="result" className={css.panel}>
          {children}
        </TabsPanel>
      )}
      {sections.includes("files") && (
        <TabsPanel value="files" className={css.panel} keepMounted>
          <TaskFilesTab
            view={view}
            active={current === "files"}
            adding={view.adding}
          />
        </TabsPanel>
      )}
      <TabsPanel value="details" className={css.panel}>
        {list}
      </TabsPanel>
    </Tabs>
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

function Agent({ view }: { view: TaskView }) {
  return <TaskRecordFacts view={view} />;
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
              maxLength={2000}
              value={text}
              onChange={(event) => {
                setText(event.target.value);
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
                        sponsor:
                          view.scene.sponsor.split(" ")[0] ??
                          view.scene.sponsor,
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
            ({ id, label, href, kind, size, unscanned, host, url }) => {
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
                      kind
                        ? { kind: "cover", file: { kind, draft } }
                        : { kind: "pdf", draw: "doc", title: "", sub: "" }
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
}: {
  view: TaskView;
  content?: NowContent;
  compact?: boolean;
}) {
  const t = useTranslations();
  const [live, setLive] = useState(compact);
  const [manualQuiet, setManualQuiet] = useState<string>();
  const [manualQuietAttempt, setManualQuietAttempt] = useState(0);
  const outlineId = useId();
  if (!content) return null;
  const { scene } = view;
  const canCopy = Boolean(view.quietPrompt) && !view.phone;
  const askQuiet =
    view.quietSponsor ??
    (content.quietPrompt && view.canAct && !view.isSponsor && view.onAskSponsor
      ? {
          agent: scene.agent,
          send(words: string) {
            view.askSponsor("quiet", words);
            return Promise.resolve({ ok: true as const, value: scene.sponsor });
          },
        }
      : undefined);
  const historyChapter = outlineChapter(view);
  const hasOutline = historyChapter !== undefined || !!content.chapters?.length;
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
  const asked = content.waitingFor && scene.ask;
  const sentence = asked || content.headline;
  const speaker =
    content.headlineBy === undefined ? scene.agent : content.headlineBy;
  const speakerHarness =
    content.headlineBy === undefined
      ? scene.harness
      : content.headlineByHarness;
  const canSuggest =
    view.canAct && (Boolean(view.onSuggest) || !!content.suggestions?.length);
  const drafts = content.drafts ?? [];
  const hasFigure = Boolean(
    content.emails || content.steps || content.looking?.length,
  );
  const body = Boolean(
    sentence ||
    hasFigure ||
    hasOutline ||
    liveHref ||
    canCopy ||
    askQuiet ||
    canSuggest ||
    content.result ||
    drafts.length > 0,
  );
  return (
    <TwoTabs
      view={view}
      first={t("web.tasks.taskPage.nowTab")}
      withFiles={
        view.adding !== undefined ||
        view.files.some(({ addedBy }) => addedBy !== undefined)
      }
      details={
        <>
          {content.brief && (
            <Detail label={t("web.tasks.taskPage.askedForLabel")}>
              {content.brief}
            </Detail>
          )}
          <Agent view={view} />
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
        </>
      }
    >
      {body && (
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
            {(liveHref || hasOutline || canCopy || askQuiet) && (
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
                {askQuiet && (
                  <AskQuietSponsor
                    phone={view.phone}
                    sponsor={scene.sponsor}
                    {...askQuiet}
                  />
                )}
                {canCopy && view.quietPrompt && (
                  <>
                    <CopyButton
                      size={view.buttonSize}
                      text={view.quietPrompt}
                      label={t("web.tasks.taskReview.copyPromptForAgent", {
                        agent: scene.agent,
                      })}
                      copiedLabel={t("web.tasks.taskPage.copied")}
                      failureAnnouncement=""
                      onResult={(result) => {
                        if (result === "failed")
                          setManualQuietAttempt((attempt) => attempt + 1);
                        setManualQuiet(
                          result === "failed" ? view.quietPrompt : undefined,
                        );
                      }}
                    />
                    {manualQuiet === view.quietPrompt && (
                      <ManualCopy
                        key={manualQuietAttempt}
                        label={t(
                          "web.tasks.taskPage.continuePromptCopyFallback",
                        )}
                        value={manualQuiet}
                      />
                    )}
                  </>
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
              <Drafts
                result={content.result}
                notices={content.notices}
                items={drafts}
                navigate={view.navigate}
              />
            )}
          </div>
        </div>
      )}
    </TwoTabs>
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

export function FailedView({
  view,
  content,
}: {
  view: TaskView;
  content?: FailedContent;
}) {
  const t = useTranslations();
  if (!content) return null;
  const failure = content.expired ? undefined : content.failure;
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
              headingLevel={underTitle(view)}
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
  return (
    <TwoTabs
      view={view}
      first={t("web.tasks.taskPage.whatHappenedTab")}
      withFiles
      details={
        <>
          {content.brief && (
            <Detail label={t("web.tasks.taskPage.askedForLabel")}>
              {content.brief}
            </Detail>
          )}
          <Agent view={view} />
          <RelatedTask view={view} />
          <SponsorQuestions view={view} />
        </>
      }
    >
      {(failure || rows.length > 0) && (
        <div className={css.now} data-phone={view.phone || undefined}>
          {failure && (
            <ReportedReason
              actor={failureReporter(view.scene, content)}
              harness={
                content.failureBy === undefined
                  ? view.scene.harness
                  : content.failureByHarness
              }
              words={failure}
              failure
            />
          )}
          {rows.length > 0 && <ReasonRows rows={rows} />}
        </div>
      )}
    </TwoTabs>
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
}: {
  view: TaskView;
  content?: PlannedContent;
}) {
  const t = useTranslations();
  if (!content) return null;
  const { scene } = view;
  const { blockedBy = [], blocks = [], knowledge = [] } = content;
  const body =
    content.brief ||
    blockedBy.length > 0 ||
    blocks.length > 0 ||
    knowledge.length > 0;
  return (
    <TwoTabs
      view={view}
      first={t("web.tasks.taskPage.briefLabel")}
      withFiles
      details={<Agent view={view} />}
    >
      {body && (
        <div className={css.now} data-phone={view.phone || undefined}>
          {content.brief && (
            <div
              className={css.sentence}
              data-long={content.brief.length > 200 || undefined}
            >
              <Mark name={scene.agent} size="lg" />
              <p>
                <small>
                  {t.rich("web.tasks.taskPage.agentPlanned", {
                    agent: () => (
                      <Name name={scene.agent} harness={scene.harness} />
                    ),
                  })}
                </small>
                <strong>
                  <q>{content.brief}</q>
                </strong>
              </p>
            </div>
          )}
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
          )}
          {knowledge.length > 0 && (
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
          )}
        </div>
      )}
    </TwoTabs>
  );
}

export function CanceledView({
  view,
  content,
}: {
  view: TaskView;
  content?: CanceledContent;
}) {
  const t = useTranslations();
  const [manualFollowUp, setManualFollowUp] = useState<string>();
  const [manualFollowUpAttempt, setManualFollowUpAttempt] = useState(0);
  if (!content) return null;
  const why = view.cancelReason || content.why;
  const actor = view.cancelReason ? view.scene.viewer : content.actor;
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
              headingLevel={underTitle(view)}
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
  if (content.sideEffect) {
    rows.push({
      icon: Layers,
      label: t("web.tasks.taskPage.sideEffectsLabel"),
      detail: content.sideEffect,
    });
  }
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
  const followUp =
    view.availability === "ready" ? content.followUpPrompt : undefined;
  return (
    <TwoTabs
      view={view}
      first={t("web.tasks.taskPage.whatHappenedTab")}
      withFiles
      details={
        <>
          <Agent view={view} />
          <RelatedTask view={view} />
        </>
      }
    >
      {(why || rows.length > 0 || followUp) && (
        <div className={css.now} data-phone={view.phone || undefined}>
          {why && (
            <ReportedReason
              actor={actor}
              harness={view.cancelReason ? undefined : content.actorHarness}
              words={why}
            />
          )}
          {rows.length > 0 && <ReasonRows rows={rows} />}
          {followUp && (
            <>
              <CopyButton
                size={view.buttonSize}
                className={css.followUp}
                text={followUp}
                label={t("web.tasks.taskPage.copyFollowUpPrompt")}
                copiedLabel={t("web.tasks.taskPage.copied")}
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
                />
              )}
            </>
          )}
        </div>
      )}
    </TwoTabs>
  );
}
