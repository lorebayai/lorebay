import { routePath } from "../routes";
import type { HistoryChapter } from "../views/spaces/tasks/task-page/history/history";
import { decisions, firstReturn, review, tested } from "./task-rows";

type RecordedChapter = HistoryChapter &
  Required<Pick<HistoryChapter, "path" | "records">>;

export const resultHistory: readonly RecordedChapter[] = [
  {
    number: 1,
    version: 1,
    headline: "Drafted the FAQ",
    when: "Nov 20, 09:17",
    dateTime: "2026-11-20T09:17:00+01:00",
    author: "Harbor",
    path:
      routePath("task_live", {
        namespace: "rowanfield",
        space: "crew",
        key: "T-19",
      }) + "?at=1",
    records: [
      {
        id: "faq",
        blockIds: ["title"],
        title: "Crew FAQ",
        words: "The first draft says Crew covers up to 20 users.",
        author: "Harbor",
      },
      {
        id: "verdict",
        blockIds: ["a4"],
        title: "Earlier verdict",
        words: firstReturn.words,
        author: firstReturn.who,
        after: "Nov 20, 13:02",
      },
    ],
  },
  {
    number: 2,
    version: 2,
    headline: "Revised the FAQ and asked Elena to review",
    when: "Nov 24, 10:12",
    dateTime: "2026-11-24T10:12:00+01:00",
    author: "Harbor",
    path:
      routePath("task_live", {
        namespace: "rowanfield",
        space: "crew",
        key: "T-19",
      }) + "?at=2",
    records: [
      {
        id: "faq",
        blockIds: ["a4", "a9"],
        title: "Crew FAQ",
        words:
          "Answer 4 says 25 users. Answer 9 says phone support comes with Fleet.",
        author: "Harbor",
      },
      {
        id: "question",
        blockIds: ["a9"],
        title: "Question for Elena",
        words: review.title,
        author: "Harbor",
      },
      ...tested.map((item) => ({
        id: item.id,
        title: item.title,
        words: item.title,
        author: "Harbor",
      })),
      ...decisions.map((words, index) => ({
        id: `decision-${String(index)}`,
        title: "Decision",
        words,
        author: "Harbor",
      })),
    ],
  },
];

export const failedHistory: readonly RecordedChapter[] = [
  {
    number: 1,
    headline: "Looked for the launch deck",
    when: "Nov 23, 14:26",
    dateTime: "2026-11-23T14:26:00+01:00",
    author: "Harbor",
    path:
      routePath("task_live", {
        namespace: "rowanfield",
        space: "crew",
        key: "T-29",
      }) + "?at=1",
    records: [
      {
        id: "deck",
        title: "Launch deck",
        words: "Opened the link twice, and looked in the launch folder.",
        author: "Harbor",
      },
    ],
  },
  {
    number: 2,
    headline: "Couldn’t open the deck",
    when: "Nov 24, 16:03",
    dateTime: "2026-11-24T16:03:00+01:00",
    author: "Harbor",
    path:
      routePath("task_live", {
        namespace: "rowanfield",
        space: "crew",
        key: "T-29",
      }) + "?at=2",
    records: [
      {
        id: "failure",
        title: "What stopped the preview",
        words: "Can’t open crew-launch-preview.key",
        author: "Harbor",
      },
    ],
  },
];

export const canceledHistory: readonly RecordedChapter[] = [
  {
    number: 1,
    headline: "Drafted the partner checklist",
    when: "Nov 21, 10:44",
    dateTime: "2026-11-21T10:44:00+01:00",
    author: "Quill",
    path:
      routePath("task_live", {
        namespace: "rowanfield",
        space: "crew",
        key: "T-33",
      }) + "?at=1",
    records: [
      {
        id: "draft",
        title: "Partial result",
        words: "Quill drafted the introduction and the partner checklist.",
        author: "Quill",
      },
    ],
  },
  {
    number: 2,
    headline: "Moved the work to the partner launch kit",
    when: "Nov 24, 09:07",
    dateTime: "2026-11-24T09:07:00+01:00",
    author: "Priya Nair",
    path:
      routePath("task_live", {
        namespace: "rowanfield",
        space: "crew",
        key: "T-33",
      }) + "?at=2",
    records: [
      {
        id: "cancel",
        title: "Cancellation",
        words: "The launch kit already has a partner brief.",
        author: "Priya Nair",
      },
    ],
  },
];

export const deliveredHistory: readonly RecordedChapter[] = [
  {
    number: 1,
    headline: "Collected notes for the launch summary",
    when: "Nov 21, 08:52",
    dateTime: "2026-11-21T08:52:00+01:00",
    author: "Lark",
    path:
      routePath("task_live", {
        namespace: "rowanfield",
        space: "crew",
        key: "T-51",
      }) + "?at=1",
    records: [
      {
        id: "draft",
        title: "Launch week summary",
        words:
          "Collected updates on the help center, launch emails and support.",
        author: "Lark",
      },
    ],
  },
  {
    number: 2,
    headline: "Sent the launch summary to Elena",
    when: "Nov 23, 13:08",
    dateTime: "2026-11-23T13:08:00+01:00",
    author: "Lark",
    path:
      routePath("task_live", {
        namespace: "rowanfield",
        space: "crew",
        key: "T-51",
      }) + "?at=2",
    records: [
      {
        id: "delivery",
        title: "Delivery",
        words: "Delivered to Elena without asking for a review.",
        author: "Lark",
      },
    ],
  },
];
