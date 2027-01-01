const LENGTH = 24;
const ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!@#$%^&*()-_=+[]{}:,.?";
const SAMPLE_LIMIT = Math.floor(256 / ALPHABET.length) * ALPHABET.length;

export function generatePassword(name: string, email: string): string {
  const local = email.trim().toLowerCase().split("@", 1)[0] ?? "";
  const forbidden = [name.trim(), ...name.split(/[^\p{L}0-9]+/u), local]
    .filter((part) => [...part].length >= 3)
    .map((part) => part.toLowerCase());
  for (;;) {
    const random = crypto.getRandomValues(new Uint8Array(LENGTH * 2));
    let candidate = "";
    for (const sample of random) {
      if (sample < SAMPLE_LIMIT) candidate += ALPHABET[sample % ALPHABET.length];
      if (candidate.length === LENGTH) break;
    }
    if (candidate.length !== LENGTH || !/[A-Z]/.test(candidate) || !/[a-z]/.test(candidate) || !/[0-9]/.test(candidate) || /^[a-z0-9]+$/i.test(candidate)) continue;
    const folded = candidate.toLowerCase();
    if (forbidden.some((part) => folded.includes(part)) || hasForbiddenTriple(folded)) continue;
    return candidate;
  }
}

function hasForbiddenTriple(value: string): boolean {
  for (let index = 0; index <= value.length - 3; index += 1) {
    const [a, b, c] = value.slice(index, index + 3);
    const step = b!.charCodeAt(0) - a!.charCodeAt(0);
    if (/^[0-9]{3}$/.test(a! + b! + c!) && a === b && b === c) return true;
    if (/^[a-z]{3}$/.test(a! + b! + c!) || /^[0-9]{3}$/.test(a! + b! + c!)) {
      if (Math.abs(step) === 1 && c!.charCodeAt(0) - b!.charCodeAt(0) === step) return true;
    }
  }
  return false;
}
