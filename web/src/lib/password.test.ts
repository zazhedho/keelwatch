import { describe, expect, it } from "vitest";

import { generatePassword } from "./password";

describe("generated invitation passwords", () => {
  it("meets the server password rules for 1,000 generated values", () => {
    for (let i = 0; i < 1_000; i += 1) {
      const value = generatePassword("Abc Xyz", "q1w@example.test");
      expect(value).toHaveLength(24);
      expect(value).toMatch(/[A-Z]/);
      expect(value).toMatch(/[a-z]/);
      expect(value).toMatch(/[0-9]/);
      expect(value).toMatch(/[!@#$%^&*()\-_=+\[\]{}:,.?]/);
      expect(value.toLowerCase()).not.toMatch(/abc|xyz|q1w/);
      expect(hasForbiddenTriple(value)).toBe(false);
      expect(value).not.toMatch(/([0-9])\1\1/);
    }
  });

  it("uses Web Crypto rejection sampling", () => {
    const source = crypto.getRandomValues;
    let calls = 0;
    crypto.getRandomValues = ((array: Uint8Array) => {
      calls += 1;
      if (calls === 1) array.fill(255);
      else array.forEach((_value, index) => { array[index] = [0, 27, 52, 62, 1, 28, 53, 63][index % 8]!; });
      return array;
    }) as typeof crypto.getRandomValues;
    try {
      expect(generatePassword("", "user@example.test")).toHaveLength(24);
      expect(calls).toBeGreaterThan(1);
    } finally {
      crypto.getRandomValues = source;
    }
  });
});

function hasForbiddenTriple(value: string): boolean {
  const folded = value.toLowerCase();
  for (let index = 0; index <= folded.length - 3; index += 1) {
    const [a, b, c] = folded.slice(index, index + 3);
    const step = b!.charCodeAt(0) - a!.charCodeAt(0);
    const numeric = /^[0-9]{3}$/.test(a! + b! + c!);
    const letters = /^[a-z]{3}$/.test(a! + b! + c!);
    if ((numeric && a === b && b === c) || ((numeric || letters) && Math.abs(step) === 1 && c!.charCodeAt(0) - b!.charCodeAt(0) === step)) return true;
  }
  return false;
}
