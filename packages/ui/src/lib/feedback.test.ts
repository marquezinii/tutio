import { describe, expect, it } from "vitest";
import { CONTACT, feedbackMailto, osLabel } from "./feedback";

const body = (link: string) => decodeURIComponent(new URL(link).searchParams.get("body") ?? "");

describe("report a problem by email", () => {
  it("starts_with_our_address", () => {
    const link = feedbackMailto({ version: "1.2.2026", platform: "windows", os: "Windows NT 10.0" });
    expect(CONTACT).toBe("contact@tutio.online");
    expect(link.startsWith("mailto:contact@tutio.online?subject=")).toBe(true);
  });

  it("encodes_version_and_platform", () => {
    const link = feedbackMailto({ version: "1.2.2026", platform: "android", os: "Android 14 & co" });
    const text = new URL(link).searchParams.get("body") ?? "";
    expect(text).toContain("1.2.2026");
    expect(text).toContain("android");
    expect(text).toContain("Android 14 & co");
    // The raw link has the ampersand escaped, so the body is not cut into a new parameter.
    expect(link).not.toContain("14 & co");
    expect([...new URL(link).searchParams.keys()]).toEqual(["subject", "body"]);
  });

  it("carries_nothing_else", () => {
    const link = feedbackMailto({ version: "1.2.2026", platform: "web", os: "unknown" });
    expect(body(link)).not.toMatch(/https?:/);
    expect(body(link)).not.toContain("@");
  });
});

describe("operating system label", () => {
  it("keeps_only_the_system_and_its_version", () => {
    expect(osLabel("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Edg/131.0")).toBe("Windows NT 10.0");
    expect(osLabel("Mozilla/5.0 (Linux; Android 14; SM-S918B Build/UP1A) AppleWebKit/537.36")).toBe("Android 14");
    expect(osLabel("Mozilla/5.0 (X11; Linux x86_64)")).toBe("unknown");
  });
});
