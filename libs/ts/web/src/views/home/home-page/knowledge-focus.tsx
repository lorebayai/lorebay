"use client";

import { FocusedReview } from "../../spaces/knowledge/review/focused-review";
import {
  changeRevision,
  decisionFor,
  type Decisions,
  type ReviewContext,
  type ReviewOpening,
  type ReviewProposal,
} from "../../spaces/knowledge/review/review-model";
import {
  Drawer,
  DrawerBackdrop,
  DrawerContent,
  DrawerTitle,
} from "@lorebay/ui/drawer";
import { IconButton } from "@lorebay/ui/icon-button";
import { X } from "lucide-react";
import type { RuleConfirmationSnapshot } from "../../spaces/knowledge/review/rule-confirmation";
import css from "./home-page-view.module.css";

export interface HomeKnowledgeReview {
  proposal: ReviewProposal;
  context: ReviewContext;
  opening: ReviewOpening;
  decisions?: Decisions;
  ruleSnapshot?: RuleConfirmationSnapshot;
  onDecisions: (decisions: Decisions) => void;
}

export function KnowledgeFocus({
  review: {
    proposal,
    context,
    opening,
    decisions = {},
    onDecisions,
    ruleSnapshot,
  },
  phone,
  onClose,
  onEntry,
  onComplete,
}: {
  review: HomeKnowledgeReview;
  phone: boolean;
  onClose: () => void;
  onEntry: (id: string) => void;
  onComplete: (title: string, decisions: Decisions) => void;
}) {
  function settle(updates: Decisions) {
    if (
      Object.entries(updates).some(([id, decision]) => {
        const current = proposal.changes.find(
          (change) => change.id === id && !change.stale,
        );
        return !current || decision?.revision !== changeRevision(current);
      })
    )
      return;
    const next = { ...decisions, ...updates };
    onDecisions(next);
    if (
      proposal.changes.every(
        (change) => change.stale || decisionFor(change, next),
      )
    )
      onComplete(proposal.title, next);
  }

  const focus = (
    <FocusedReview
      key={proposal.id}
      proposal={proposal}
      decisions={decisions}
      opening={opening}
      context={context}
      phone={phone}
      focusOnOpen
      arrangeConfirmation
      ruleSnapshot={ruleSnapshot}
      onBack={onClose}
      onEntry={onEntry}
      onDecision={(id, decision) => {
        settle({ [id]: decision });
      }}
      onApproveAll={settle}
    />
  );

  if (phone) return focus;
  return (
    <Drawer
      side="end"
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <DrawerBackdrop />
      <DrawerContent className={css.panel} initialFocus="[data-review-heading]">
        <header>
          <DrawerTitle>Review Knowledge</DrawerTitle>
          <IconButton icon={X} label="Close" onClick={onClose} />
        </header>
        <div className={css.knowledgePanel}>{focus}</div>
      </DrawerContent>
    </Drawer>
  );
}
