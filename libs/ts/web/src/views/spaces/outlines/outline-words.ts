import type { Translate } from "@lorebay/ui/messages";

export const outlineWords = {
  continueToApproval: (t: Translate) =>
    t("web.outlines.proposal.continueToApproval"),
  acceptVersion: (t: Translate, values: { version: string }) =>
    t("web.outlines.result.acceptVersion", values),
  actionsFor: (t: Translate, values: { title: string }) =>
    t("web.outlines.menu.actionsFor", values),
  backToSpaces: (t: Translate) => t("web.outlines.live.backToSpaces"),
  copyLink: (t: Translate) => t("web.outlines.menu.copyLink"),
  declineRefused: (t: Translate) => t("web.outlines.result.declineRefused"),
  evidence: (t: Translate) => t("web.outlines.result.evidence"),
  historyTitle: (t: Translate) => t("web.outlines.history.title"),
  ifNoAnswer: (t: Translate) => t("web.outlines.question.ifNoAnswer"),
  ifNoAnswerBy: (t: Translate, values: { when: string }) =>
    t("web.outlines.question.ifNoAnswerBy", values),
  keyEvents: (t: Translate) => t("web.outlines.chapter.keyEvents"),
  laneAsked: (t: Translate) => t("web.outlines.task.laneAsked"),
  laneChecked: (t: Translate) => t("web.outlines.task.laneChecked"),
  liveDone: (t: Translate) => t("web.outlines.live.done"),
  liveViewLinkManual: (t: Translate) =>
    t("web.outlines.task.liveViewLinkManual"),
  markAllSeen: (t: Translate) => t("web.outlines.live.markAllSeen"),
  meanwhile: (t: Translate) => t("web.outlines.question.meanwhile"),
  newWhilePaused: (t: Translate, values: { count: number }) =>
    t("web.outlines.live.newWhilePaused", values),
  next: (t: Translate) => t("web.outlines.live.next"),
  nextChapter: (t: Translate) => t("web.outlines.menu.nextChapter"),
  notes: (t: Translate, values: { count: number }) =>
    t("web.outlines.menu.notes", values),
  offlineDetail: (t: Translate) => t("web.outlines.live.offlineDetail"),
  openChapter: (t: Translate) => t("web.outlines.menu.openChapter"),
  openDetails: (t: Translate) => t("web.outlines.menu.openDetails"),
  openNamed: (t: Translate, values: { title: string }) =>
    t("web.outlines.menu.openNamed", values),
  openRequest: (t: Translate) => t("web.outlines.menu.openRequest"),
  previous: (t: Translate) => t("web.outlines.live.previous"),
  previousChapter: (t: Translate) => t("web.outlines.menu.previousChapter"),
  recordsIn: (t: Translate, values: { seconds: string }) =>
    t("web.outlines.question.recordsIn", values),
  review: (t: Translate) => t("web.outlines.bar.review"),
  sinceYouLooked: (t: Translate) => t("web.outlines.live.sinceYouLooked"),
  statusCanceled: (t: Translate) => t("web.outlines.task.statusCanceled"),
  statusDone: (t: Translate) => t("web.outlines.task.statusDone"),
  statusFailed: (t: Translate) => t("web.outlines.task.statusFailed"),
  statusPlanned: (t: Translate) => t("web.outlines.task.statusPlanned"),
  stepThrough: (t: Translate) => t("web.outlines.live.stepThrough"),
  suggestTo: (t: Translate, values: { agent: string }) =>
    t("web.outlines.menu.suggestTo", values),
  tallyDecisions: (t: Translate, values: { count: number }) =>
    t("web.outlines.task.tallyDecisions", values),
  titleQuoted: (t: Translate, values: { title: string }) =>
    t("web.outlines.question.titleQuoted", values),
  tooLong: (t: Translate, values: { limit: string }) =>
    t("web.outlines.suggest.tooLong", values),
  undo: (t: Translate) => t("web.outlines.task.undo"),
  waitingOnYou: (t: Translate) => t("web.outlines.task.waitingOnYou"),
  where: (t: Translate) => t("web.outlines.question.where"),
};
