import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { useRef } from "react";
import { followRouteLink } from "../../../../shell/route-navigation";
import {
  canDecideKnowledge,
  knowledgeDecisionKey,
  matchedKnowledgeProposal,
} from "../../requests/step-up/model";
import type { DecisionDetails } from "../../requests/request";
import { KnowledgeProposal } from "../../requests/waiting-on-you/review-evidence";
import type { TaskPanelContext } from "./panel-context";
import { PanelFrame } from "./panel-frame";
import { PersonLine } from "../goal-live-view/request-panel";
import css from "./task-panel.module.css";

export function ProposalPanel({ view }: { view: TaskPanelContext }) {
  const subject = view.scene.proposal?.knowledge;
  return (
    <ScopedProposal
      key={subject ? knowledgeDecisionKey(subject) : view.scene.proposal?.id}
      view={view}
    />
  );
}

function ScopedProposal({ view }: { view: TaskPanelContext }) {
  const t = useTranslations();
  const { scene, proposalOutcome } = view;
  const proposal = scene.proposal;
  const accepted = useRef(false);
  if (!proposal) return null;
  const subject = proposal.knowledge;
  const review = subject && matchedKnowledgeProposal(subject);
  const writable = !!subject && view.canDecideProposal && !proposalOutcome;
  const approve =
    writable && canDecideKnowledge(subject, "approve_knowledge", false);
  const decline =
    writable && canDecideKnowledge(subject, "decline_knowledge", false);
  // Without the proposal itself, the request is where it is decided.
  const handoff =
    (!subject ||
      (writable &&
        ((!approve && canDecideKnowledge(subject, "approve_knowledge", true)) ||
          (!decline &&
            canDecideKnowledge(subject, "decline_knowledge", true))))) &&
    proposal.handoffHref;

  function decide(
    operation: "approve_knowledge" | "decline_knowledge",
    details?: DecisionDetails,
  ) {
    if (
      !subject ||
      !writable ||
      accepted.current ||
      !canDecideKnowledge(subject, operation, false)
    )
      return;
    accepted.current = true;
    view.onProposal({ operation, binding: { ...subject.binding }, details });
  }

  return (
    <PanelFrame
      view={view}
      title={proposal.title}
      context={t.rich("web.outlines.proposal.proposed", {
        person: () => (
          <PersonLine
            name={scene.agent}
            actor={view.actor(scene.agent, scene.harness)}
          />
        ),
      })}
      actions={
        handoff && (
          <Button
            size="page-action"
            render={<a href={handoff} />}
            onClick={(event) => {
              followRouteLink(event, handoff, view.navigation.onNavigate);
            }}
          >
            {t(
              subject
                ? "web.outlines.proposal.continueToApproval"
                : "web.outlines.proposal.reviewRequest",
            )}
          </Button>
        )
      }
    >
      {review ? (
        <KnowledgeProposal
          proposal={review}
          entries={subject.review.entries}
          navigation={view.navigation}
          spaceId={scene.spaceId}
          spaceName={
            view.navigation.spaces?.find((item) => item.id === scene.spaceId)
              ?.name
          }
          phone={view.phone}
          approve={
            approve
              ? () => {
                  decide("approve_knowledge");
                }
              : undefined
          }
          decline={
            decline
              ? (reason, fields) => {
                  decide("decline_knowledge", { ...fields, reason });
                }
              : undefined
          }
        />
      ) : (
        <dl className={css.facts}>
          <div>
            <dt>{t("web.outlines.proposal.where")}</dt>
            <dd>{proposal.target}</dd>
          </div>
          <div>
            <dt>{t("web.outlines.proposal.whatChanges")}</dt>
            <dd>{proposal.effect}</dd>
          </div>
          <div>
            <dt>{t("web.outlines.proposal.whoMayDecide")}</dt>
            <dd>
              <PersonLine
                name={proposal.approver}
                actor={view.actor(proposal.approver)}
              />
            </dd>
          </div>
        </dl>
      )}
      {proposalOutcome && (
        <div className={css.receipt} role="status">
          <strong>
            {t(
              proposalOutcome.outcome === "approved"
                ? "web.outlines.proposal.approved"
                : "web.outlines.proposal.declined",
            )}
          </strong>
          {proposalOutcome.actor && (
            <PersonLine
              name={proposalOutcome.actor}
              actor={view.actor(proposalOutcome.actor)}
            >
              {proposalOutcome.when && ` · ${proposalOutcome.when}`}
            </PersonLine>
          )}
        </div>
      )}
    </PanelFrame>
  );
}
