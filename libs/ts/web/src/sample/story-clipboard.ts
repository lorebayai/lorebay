export function refuseClipboard() {
  return installRefusal();
}

export function trackClipboardRefusal() {
  const writes: string[] = [];
  return {
    writes,
    beforeEach: () => {
      writes.length = 0;
      return installRefusal(writes);
    },
  };
}

function installRefusal(writes?: string[]) {
  const previous = Object.getOwnPropertyDescriptor(navigator, "clipboard");
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: {
      writeText(value: string) {
        writes?.push(value);
        return Promise.reject(
          new DOMException("Clipboard access refused", "NotAllowedError"),
        );
      },
    },
  });
  return () => {
    if (previous) Object.defineProperty(navigator, "clipboard", previous);
    else Reflect.deleteProperty(navigator, "clipboard");
  };
}
