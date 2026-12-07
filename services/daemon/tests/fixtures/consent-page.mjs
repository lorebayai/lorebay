import assert from "node:assert/strict";
import vm from "node:vm";

// TODO(#353): remove this non-browser VM with the embedded-page scenarios.
let input = "";
for await (const chunk of process.stdin) input += chunk;
const { script, documentUrl, username, password } = JSON.parse(input);
const location = new URL(documentUrl);

class HTMLElement {
  listeners = new Map();
  value = "";
  addEventListener(event, callback) {
    this.listeners.set(event, callback);
  }
  focus() {}
  select() {}
  reset() {}
}
class HTMLFormElement extends HTMLElement {}
class HTMLParagraphElement extends HTMLElement {}
class HTMLButtonElement extends HTMLElement {}
class HTMLInputElement extends HTMLElement {}
class HTMLDivElement extends HTMLElement {}
const elements = new Map([
  ["#login", new HTMLFormElement()],
  ["#code", new HTMLFormElement()],
  ["#consent", new HTMLFormElement()],
  ["#message", new HTMLParagraphElement()],
  ["#cancel", new HTMLButtonElement()],
  ["#finish", new HTMLButtonElement()],
  ["#agent input", new HTMLInputElement()],
  ["#name-conflict", new HTMLDivElement()],
  ["#choose-name", new HTMLButtonElement()],
  ["[name=user_code]", new HTMLInputElement()],
]);
const submitted = new Promise((resolve, reject) => {
  vm.runInNewContext(script, {
    HTMLElement,
    HTMLFormElement,
    HTMLParagraphElement,
    HTMLButtonElement,
    HTMLInputElement,
    HTMLDivElement,
    URLSearchParams,
    document: {
      querySelector: (selector) => elements.get(selector) ?? new HTMLElement(),
    },
    window: { location: { search: location.search, assign() {} } },
    FormData: class {
      get(key) {
        return key === "username" ? username : password;
      }
    },
    fetch: async (path, options) => {
      try {
        const url = new URL(path, location);
        assert.equal(url.origin, location.origin);
        const response = await fetch(url, options);
        resolve({
          url: url.href,
          method: options.method,
          status: response.status,
          credentials: options.credentials,
        });
        return response;
      } catch (error) {
        reject(error);
        throw error;
      }
    },
  });
});
elements.get("#login").listeners.get("submit")({ preventDefault() {} });
console.log(JSON.stringify(await submitted));
process.exit(0);
