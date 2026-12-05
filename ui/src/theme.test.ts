import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { readStoredAccent, readStoredTheme, resolveTheme } from "./theme";

// theme.ts only touches window.localStorage and window.matchMedia, so a tiny
// stub is enough — and it keeps the suite free of a DOM implementation.
let store: Record<string, string>;
let systemDark: boolean;

beforeEach(() => {
  store = {};
  systemDark = true;
  vi.stubGlobal("window", {
    localStorage: {
      getItem: (key: string) => (key in store ? store[key] : null),
      setItem: (key: string, value: string) => {
        store[key] = value;
      },
      clear: () => {
        store = {};
      },
    },
    matchMedia: () => ({
      matches: systemDark,
      addEventListener: () => {},
      removeEventListener: () => {},
    }),
  });
});

afterEach(() => {
  vi.unstubAllGlobals();
});

it("falls back to the default theme and accent", () => {
  expect(readStoredTheme()).toBe("system");
  expect(readStoredAccent()).toBe("ocean");
});

it("rejects unknown stored values", () => {
  store["kumoswitch.theme"] = "neon";
  store["kumoswitch.accent"] = "beige";
  expect(readStoredTheme()).toBe("system");
  expect(readStoredAccent()).toBe("ocean");
});

it("accepts the supported values", () => {
  store["kumoswitch.theme"] = "light";
  store["kumoswitch.accent"] = "rose";
  expect(readStoredTheme()).toBe("light");
  expect(readStoredAccent()).toBe("rose");
});

it("migrates the legacy theme keys", () => {
  store["switchtower.theme"] = "light";
  expect(readStoredTheme()).toBe("light");
  expect(store["kumoswitch.theme"]).toBe("light");
});

it("resolves system by asking the media query", () => {
  expect(resolveTheme("system")).toBe("dark");
  systemDark = false;
  expect(resolveTheme("system")).toBe("light");
  expect(resolveTheme("dark")).toBe("dark");
  expect(resolveTheme("light")).toBe("light");
});
