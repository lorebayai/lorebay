import { requiredFixture } from "./required-fixture";
import { listTaskFixtures } from "./space-tasks";
import { taskAddress } from "./task-address";
import { scenes } from "./task-rows";

const tasks = listTaskFixtures("default");
const failed = requiredFixture(
  tasks.find(({ key }) => key === scenes.failed.key),
  scenes.failed.key,
);
const blocked = requiredFixture(
  tasks.find(({ key }) => key === scenes.review.key),
  scenes.review.key,
);

export const failedAgentTask = {
  id: failed.recordId ?? failed.id,
  key: failed.key,
  spaceId: failed.spaceId,
  title: failed.title,
  reason: requiredFixture(failed.reason, failed.key),
  href: taskAddress({ key: failed.key, space: failed.spaceId }),
};

export const blockingAgentTask = {
  id: blocked.recordId ?? blocked.id,
  key: blocked.key,
  spaceId: blocked.spaceId,
  href: taskAddress({ key: blocked.key, space: blocked.spaceId }),
};

export const retryAgentPrompt = `Start a new task linked to ${failed.title}: ${failedAgentTask.href}.`;
