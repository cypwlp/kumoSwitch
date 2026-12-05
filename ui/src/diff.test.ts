import { expect, it } from "vitest";
import { parseDiff, tokenizeLine } from "./diff";

it("colours TOML keys, strings and booleans", () => {
  const tokens = tokenizeLine('name = "KumoSwitch"', "TOML");
  const byClass = (cls: string) => tokens.filter((token) => token.cls === cls).map((token) => token.text);

  expect(byClass("key")).toContain("name");
  expect(byClass("str")).toContain('"KumoSwitch"');
  // The "=" is punctuation, not a key.
  expect(byClass("punct")).toContain("=");
});

it("treats YAML separators as punctuation and keeps numbers", () => {
  const tokens = tokenizeLine("port: 7890", "YAML");
  expect(tokens.some((token) => token.cls === "key" && token.text === "port")).toBe(true);
  expect(tokens.some((token) => token.cls === "num" && token.text === "7890")).toBe(true);
});

it("marks comments and section headers", () => {
  const comment = tokenizeLine("# proxy settings", "TOML");
  expect(comment).toHaveLength(1);
  expect(comment[0].cls).toBe("comment");

  const section = tokenizeLine("[proxy]", "TOML");
  expect(section.some((token) => token.cls === "section")).toBe(true);
});

it("recognises booleans and nulls", () => {
  for (const word of ["true", "false", "null", "on", "off"]) {
    const tokens = tokenizeLine(`enabled = ${word}`, "TOML");
    expect(tokens.some((token) => token.cls === "bool" && token.text === word)).toBe(true);
  }
});

it("splits a diff into typed lines and keeps the newline count honest", () => {
  const diff = [
    "--- a/config.yaml",
    "+++ b/config.yaml",
    "@@ -1,2 +1,2 @@",
    "-port: 7890",
    "+port: 7891",
    " log-level: info",
  ].join("\n");

  const lines = parseDiff(diff, "YAML");
  expect(lines.map((line) => line.kind)).toEqual(["meta", "meta", "hunk", "del", "add", "ctx"]);
  // The +/- column stays in the text so copy/paste keeps the diff intact.
  expect(lines[4].text).toBe("+port: 7891");
  expect(lines[4].tokens[0]).toEqual({ text: "+", cls: "plain" });
  expect(lines[5].text).toBe(" log-level: info");
  expect(lines[4].tokens.some((token) => token.cls === "num" && token.text === "7891")).toBe(true);
});

it("never throws on junk lines", () => {
  const junk = ['"unterminated', "key:::: value", "====", "\t\t", "🙂 = 1"].join("\n");
  expect(() => parseDiff(junk, "TOML")).not.toThrow();
  expect(parseDiff(junk, "TOML").length).toBe(5);
});
