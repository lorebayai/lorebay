"use client";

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
import { useState } from "react";
import { Cancel, DecisionShell } from "../decision-shell/decision-shell";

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
  const [picked, setPicked] = useState<string | null>(null);
  const next = members.find(({ id }) => id === picked);
  return (
    <DecisionShell
      title="Offer to a new owner"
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
            Send offer
          </Button>
          <Cancel phone={phone} onClick={onClose} />
        </>
      }
    >
      {phone ? (
        <Select presentation="sheet" value={picked} onValueChange={setPicked}>
          <SelectLabel>New owner</SelectLabel>
          <SelectTrigger size="lg">
            <SelectValue>{next?.name ?? "Pick an owner"}</SelectValue>
          </SelectTrigger>
          <SelectContent sheetTitle="New owner">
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
        {next && `${next.name} gets a request. `}
        {viewerOwns ? "You stay" : `${currentOwner} stays`} the owner until{" "}
        {next?.name ?? "the new owner"} accepts.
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
  const [copy, setCopy] = useState<"copied" | "manual">();
  const [manualAttempt, setManualAttempt] = useState(0);
  return (
    <DecisionShell
      title={`How to stop ${agent}`}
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
            {canStop ? "Copy a stop prompt" : `Ask ${sponsor} to stop ${agent}`}
          </Button>
          <Cancel phone={phone} onClick={onClose} />
        </>
      }
    >
      <p>Each agent’s own tool enforces its limits.</p>
      <p>
        {canStop
          ? `Stopping happens in ${agent}’s own chat`
          : `${sponsor} stops ${agent} in its own chat`}
        , in {vendor}.
      </p>
      {copy === "copied" && <p role="status">Stop prompt copied.</p>}
      {copy === "manual" && (
        <ManualCopy
          key={manualAttempt}
          label="Stop prompt to copy by hand"
          value={prompt}
        />
      )}
    </DecisionShell>
  );
}
