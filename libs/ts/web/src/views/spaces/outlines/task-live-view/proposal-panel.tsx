import { DecisionActions } from "../../requests/waiting-on-you/decision-view";
import { targetOf } from "./question-panel";
import type { TaskPanelContext } from "./panel-context";
import { PanelFrame } from "./panel-frame";
import { PersonLine } from "../goal-live-view/request-panel";
import css from "./task-panel.module.css";

export function ProposalPanel({ view }: { view: TaskPanelContext }) {
  const { scene, proposalOutcome } = view;
  const proposal = scene.proposal;
  if (!proposal) return null;
  const decision = scene.chapters
    .find(({ id }) => id === proposal.chapter)
    ?.records.find(({ kind }) => kind === "proposal");
  return (
    <PanelFrame
      view={view}
      title={proposal.title}
      context={
        <PersonLine name={scene.agent} actor={view.actor(scene.agent)}>
          {" "}
          proposed
        </PersonLine>
      }
      actions={
        view.canDecideProposal &&
        !proposalOutcome && (
          <DecisionActions
            navigation={view.navigation}
            request={{
              id: proposal.id,
              kind: "Approval",
              asker: scene.agent,
              age: "",
              minutes: 0,
              question: proposal.title,
              target: { ...targetOf(scene), title: proposal.target },
            }}
            phone={view.phone}
            stacked
            presentation="proposal"
            decide={(verb) => {
              view.onProposal(
                verb === "Approved" ? "approved" : "declined",
                proposal.id,
                proposal.version,
              );
            }}
          />
        )
      }
    >
      <dl className={css.facts}>
        <div>
          <dt>Where</dt>
          <dd>{proposal.target}</dd>
        </div>
        <div>
          <dt>What changes</dt>
          <dd>{proposal.effect}</dd>
        </div>
        {!proposalOutcome && (
          <div>
            <dt>Who may decide</dt>
            <dd>
              <PersonLine
                name={proposal.approver}
                actor={view.actor(proposal.approver)}
              />
            </dd>
          </div>
        )}
      </dl>
      {proposalOutcome && (
        <div className={css.receipt} role="status">
          <strong>
            {proposalOutcome === "approved" ? "Approved" : "Declined"}
          </strong>
          <PersonLine
            name={decision?.actor ?? proposal.approver}
            actor={view.actor(decision?.actor ?? proposal.approver)}
          >
            {decision?.when && ` · ${decision.when}`}
          </PersonLine>
        </div>
      )}
    </PanelFrame>
  );
}
