"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { EntityPicker } from "@lorebay/ui/entity-picker";
import { useFormats } from "@lorebay/ui/format";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectLabel,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import { useId, useState, type ReactNode } from "react";
import { Cancel, DecisionShell } from "../decision-shell/decision-shell";
import css from "../decision-shell/decision-shell.module.css";
import { firstPeriodEnd, type Period } from "../new-goal/period-preview";

const isolate = (value: string) => `\u2068${value}\u2069`;
const bdi = (chunks: ReactNode) => <bdi>{chunks}</bdi>;

interface OfferOwnershipProps {
  context: string;
  space: string;
  currentOwner: string;
  viewerOwns: boolean;
  members: readonly { id: string; name: string }[];
  phone: boolean;
  onClose: () => void;
  onOffer: (id: string) => void;
}

export function OfferOwnership({
  context,
  space,
  currentOwner,
  viewerOwns,
  members,
  phone,
  onClose,
  onOffer,
}: OfferOwnershipProps) {
  const t = useTranslations();
  const [picked, setPicked] = useState<string | null>(null);
  const next = members.find(({ id }) => id === picked);
  return (
    <DecisionShell
      title={t("web.goalPages.actions.offerTitle")}
      context={context}
      phone={phone}
      onClose={onClose}
      actions={
        <>
          <Button
            size={phone ? "touch" : "lg"}
            variant="primary"
            disabled={!next}
            onClick={() => {
              if (next) onOffer(next.id);
            }}
          >
            {t("web.goalPages.actions.sendOffer")}
          </Button>
          <Cancel phone={phone} onClick={onClose} />
        </>
      }
    >
      {phone ? (
        <Select presentation="sheet" value={picked} onValueChange={setPicked}>
          <SelectLabel>{t("web.goalPages.actions.newOwner")}</SelectLabel>
          <SelectTrigger size="lg">
            <SelectValue>
              {next?.name ?? t("web.goalPages.actions.pickOwner")}
            </SelectValue>
          </SelectTrigger>
          <SelectContent sheetTitle={t("web.goalPages.actions.newOwner")}>
            <SelectList>
              {members.map(({ id, name }) => (
                <SelectItem key={id} value={id}>
                  {name}
                </SelectItem>
              ))}
            </SelectList>
          </SelectContent>
        </Select>
      ) : (
        <EntityPicker
          space={space}
          variant="owner"
          value={picked}
          onValueChange={setPicked}
          options={members.map((member) => ({ ...member, kind: "person" }))}
        />
      )}
      <p>
        {t.rich("web.goalPages.actions.offerNote", {
          picked: next ? "yes" : "no",
          viewer: viewerOwns ? "yes" : "no",
          name: next?.name ?? "",
          owner: currentOwner,
          v: bdi,
        })}
      </p>
    </DecisionShell>
  );
}

const periodLabels = {
  day: "web.goalPages.actions.everyDay",
  week: "web.goalPages.actions.everyWeek",
  two_weeks: "web.goalPages.actions.everyTwoWeeks",
  month: "web.goalPages.actions.everyMonth",
} as const;

interface MakeRepeatProps {
  context: string;
  /** The reader's civil day, YYYY-MM-DD. */
  today: string;
  budget?: string;
  confirmationWaits: boolean;
  phone: boolean;
  busy?: boolean;
  outcome?: WriteOutcome;
  onClose: () => void;
  onPeriodChange?: () => void;
  onConfirm: (period: Period) => void;
}

export function MakeRepeat({
  context,
  today,
  budget,
  confirmationWaits,
  phone,
  busy,
  outcome,
  onClose,
  onPeriodChange,
  onConfirm,
}: MakeRepeatProps) {
  const t = useTranslations();
  const format = useFormats();
  const id = useId();
  const [period, setPeriod] = useState<Period>("week");
  return (
    <ConfirmDialog
      open
      presentation={phone ? "sheet" : "dialog"}
      title={t("web.goalPages.actions.makeRepeatTitle", {
        name: isolate(context),
      })}
      description={
        <>
          <span className={css.sentence}>
            {t("web.goalPages.actions.makeRepeatLoses")}
          </span>
          {budget && (
            <span className={css.sentence}>
              {t.rich("web.goalPages.actions.makeRepeatBudget", {
                // The message ends the sentence; budget words may too.
                budget: budget.replace(/\.$/u, ""),
                v: bdi,
              })}
            </span>
          )}
          {confirmationWaits && (
            <span className={css.sentence}>
              {t("web.goalPages.actions.makeRepeatRequest")}
            </span>
          )}
        </>
      }
      cancelLabel={t("web.goalPages.actions.cancel")}
      confirmLabel={t("web.goalPages.actions.makeRepeat")}
      confirmLoading={busy}
      onOpenChange={(next, details) => {
        if (next) return;
        if (busy) {
          details.cancel();
        } else if (details.returnValue === "confirm") {
          // The box stays until the server answers.
          details.cancel();
          onConfirm(period);
        } else onClose();
      }}
    >
      <div className={css.field}>
        <Select
          presentation={phone ? "sheet" : undefined}
          value={period}
          onValueChange={(next) => {
            if (!next) return;
            setPeriod(next);
            onPeriodChange?.();
          }}
        >
          <SelectLabel>{t("web.goalPages.actions.repeats")}</SelectLabel>
          <SelectTrigger size="lg" aria-describedby={`${id}-end`}>
            <SelectValue>{t(periodLabels[period])}</SelectValue>
          </SelectTrigger>
          <SelectContent sheetTitle={t("web.goalPages.actions.repeats")}>
            <SelectList>
              {Object.entries(periodLabels).map(([value, label]) => (
                <SelectItem key={value} value={value}>
                  {t(label)}
                </SelectItem>
              ))}
            </SelectList>
          </SelectContent>
        </Select>
        <span id={`${id}-end`} className={css.periodEnd}>
          {t("web.goalPages.actions.firstPeriodEnds", {
            date: format.dateTime(firstPeriodEnd(today, period), {
              month: "long",
              day: "numeric",
            }),
          })}
        </span>
      </div>
      <OutcomeLine outcome={outcome} />
    </ConfirmDialog>
  );
}

interface StopGoalWorkProps {
  context: string;
  agent: string;
  sponsor: string;
  vendor: string;
  canStop: boolean;
  prompt: string;
  phone: boolean;
  onClose: () => void;
  onAskSponsor: () => void;
  onCopy: (text: string) => Promise<void>;
}

export function StopGoalWork({
  context,
  agent,
  sponsor,
  vendor,
  canStop,
  prompt,
  phone,
  onClose,
  onAskSponsor,
  onCopy,
}: StopGoalWorkProps) {
  const t = useTranslations();
  const [copy, setCopy] = useState<"copied" | "manual">();
  const [manualAttempt, setManualAttempt] = useState(0);
  return (
    <DecisionShell
      title={t("web.goalPages.actions.stopTitle", { agent: isolate(agent) })}
      context={context}
      phone={phone}
      onClose={onClose}
      actions={
        <>
          <Button
            size={phone ? "touch" : "lg"}
            variant="primary"
            onClick={() => {
              if (!canStop) {
                onAskSponsor();
                return;
              }
              void onCopy(prompt).then(
                () => {
                  setCopy("copied");
                },
                () => {
                  setManualAttempt((attempt) => attempt + 1);
                  setCopy("manual");
                },
              );
            }}
          >
            {canStop
              ? t("web.goalPages.actions.copyStopPrompt")
              : t.rich("web.goalPages.actions.askSponsorToStop", {
                  sponsor,
                  agent,
                  v: bdi,
                })}
          </Button>
          <Cancel phone={phone} onClick={onClose} />
        </>
      }
    >
      <p>{t("web.goalPages.actions.enforcesLimits")}</p>
      <p>
        {t.rich("web.goalPages.actions.stopWhere", {
          canStop: canStop ? "yes" : "no",
          agent,
          sponsor,
          vendor,
          v: bdi,
        })}
      </p>
      {copy === "copied" && (
        <p role="status">{t("web.goalPages.actions.stopPromptCopied")}</p>
      )}
      {copy === "manual" && (
        <ManualCopy
          key={manualAttempt}
          label={t("web.goalPages.actions.stopPromptManual")}
          value={prompt}
        />
      )}
    </DecisionShell>
  );
}
