import { randomBytes } from "node:crypto";

import { addresses, builds, journeyTimers } from "../lorebayd/server";
import { webAdapters } from "../lorebayd/web-adapters";
import type { Target } from "../target";

async function post(address: string, body: unknown, token?: string) {
  const response = await fetch(address, {
    method: "POST",
    headers: {
      "content-type": "application/json",
      "Lorebay-Device": "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8",
      ...(token && { authorization: `Bearer ${token}` }),
    },
    body: JSON.stringify(body),
  });
  if (!response.ok)
    throw new Error(
      `Reference fixture answered HTTP ${String(response.status)} at ${new URL(address).pathname}`,
    );
  return response.json() as Promise<Record<string, unknown>>;
}

export const referenceHost: Target = {
  bases: addresses().web,
  cli: builds().lorebay,
  authority: {},
  expected: [
    "surface.web_api",
    "surface.sign_in",
    "surface.cli_sign_in",
    "surface.oauth",
    "surface.mcp",
    "surface.my_agents",
    "sign_in_methods.password",
    "sign_in_methods.device_code",
    "org_join_prompt",
  ],
  facts: { timers: journeyTimers },
  async makeOrg(count, options) {
    if (count !== 1 || options?.databaseAccounts)
      throw new Error(
        "This target supplies one fresh organization admin per account-join journey",
      );
    const provider = process.env.LOREBAY_E2E_REFERENCE_PROVIDER;
    if (!provider)
      throw new Error("Start the reference-host journey config first");
    const username = `person-${randomBytes(8).toString("hex")}`;
    const person = {
      username,
      login: `${username}@lorebay.example.com`,
      password: randomBytes(24).toString("base64url"),
    };
    await post(`${provider}/accounts/create`, {
      ...person,
      email: person.login,
    });
    const session = await post(
      `http://${addresses().internal}/v1/me/sessions`,
      { method: "password", login: person.login, password: person.password },
    );
    const slug = `team-${randomBytes(8).toString("hex")}`;
    const name = "Harbor Studio";
    await post(
      `http://${addresses().internal}/v1/ref/orgs`,
      { name, slug },
      String(session.access_token),
    );
    return { slug, name, people: [person] };
  },
  webAdapters: (org) => webAdapters(org, addresses()),
  renameOrg() {
    throw new Error("The account-join target does not rename organizations");
  },
};
