import { createHash, randomBytes } from "node:crypto";
import { writeFile } from "node:fs/promises";

import { expect, test } from "../fixtures";
import {
  agentNeeds,
  joinSpace,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
  toolRecord,
  toolWrite,
} from "../flows";

const fileSize = 100_000_000;
const partSize = 8 * 1024 * 1024;
const stateFile = "/work/state.json";

test("core/deploy/install: Upload and download a 100 MB file", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  test.setTimeout(300_000);
  const org = await target.makeOrg(1);
  if (
    !(await needsWithRefusals(
      { discovery, page, org },
      ...signInNeeds,
      "surface.web_api",
      ...agentNeeds,
    ))
  ) {
    return;
  }

  const person = personAt(org, 0);
  const session = await signIn(org, person);
  const space = await spaceWith(session, `Install ${person.username}`);
  const agent = await connect(org, person, "Deployment probe");
  await joinSpace(session, agent, space, "Deployment probe");
  const task = toolRecord<{ task_id: string }>(
    await toolWrite(agent, "start_task", {
      space_id: space.id,
      title: "Large file persistence",
    }),
  );

  const registered = toolRecord<{ id: string; upload: string }>(
    await toolWrite(agent, "upload_file", {
      task_id: task.task_id,
      name: "large.bin",
      description: "Streaming probe",
      size: fileSize,
    }),
  );

  const header = randomBytes(65_536);
  const uploadHash = createHash("sha256");
  for (let offset = 0; offset < fileSize; offset += partSize) {
    const chunk = Buffer.alloc(Math.min(partSize, fileSize - offset));
    if (offset === 0) header.copy(chunk, 0);
    uploadHash.update(chunk);
    const url = new URL(registered.upload);
    url.searchParams.set("offset", String(offset));
    const response = await fetch(url, {
      method: "POST",
      headers: {
        authorization: `Bearer ${agent.token}`,
        "content-type": "application/octet-stream",
      },
      body: chunk,
    });
    expect(response.status).toBe(200);
    await response.body?.cancel();
  }
  const sha256 = uploadHash.digest("hex");

  const file = toolRecord<{ id: string; size: number }>(
    await toolWrite(agent, "upload_file", {
      store_id: registered.id,
      sent: fileSize,
    }),
  );
  expect(file.size).toBe(fileSize);

  const { download } = toolRecord<{ download: string }>(
    await agent.call("get_file_url", { file_id: file.id }),
  );
  const downloaded = await fetch(download, {
    headers: { authorization: `Bearer ${agent.token}` },
  });
  expect(downloaded.status).toBe(200);
  if (!downloaded.body) throw new Error("Download returned no body");
  const downloadHash = createHash("sha256");
  let received = 0;
  for await (const chunk of downloaded.body) {
    downloadHash.update(chunk);
    received += chunk.byteLength;
  }
  expect(received).toBe(fileSize);
  expect(downloadHash.digest("hex")).toBe(sha256);

  await writeFile(
    stateFile,
    JSON.stringify({ token: agent.token, download, size: fileSize, sha256 }),
    { mode: 0o600 },
  );
});
