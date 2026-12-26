"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { EntityPicker } from "@lorebay/ui/entity-picker";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectLabel,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import { useState, type ReactNode } from "react";
import { Cancel, DecisionShell } from "../decision-shell/decision-shell";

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
