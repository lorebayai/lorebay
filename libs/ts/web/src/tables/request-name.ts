/** Names a Knowledge Proposal request by its readable target's path, or a batch by its source task or, with none, its asker. */
export function knowledgeProposalName(request: {
  requested_by: string;
  requester_agent_name: string | null;
  target: { path: string } | null;
  proposals: readonly unknown[];
  task: { key: string } | null;
}): string {
  if (request.target) return `The change to ${request.target.path}`;
  const changes = `${String(request.proposals.length)} Knowledge changes`;
  if (request.task) return `${changes} from ${request.task.key}`;
  return `${request.requester_agent_name ?? request.requested_by} proposes ${changes}`;
}
