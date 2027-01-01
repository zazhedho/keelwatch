import { createContext, useContext, useEffect, useMemo, useState, type ReactNode } from "react";

import { createFormat } from "../format";
import { en, type Text } from "./en";
import { id } from "./id";

export type { Text };
export type Language = "en" | "id";

const texts: Record<Language, Text> = { en, id };
const storageKey = "keelwatch.language";
const pickedKey = "keelwatch.language.picked";

// A language picked on the login page, kept until it is saved to the account.
export const pickedLanguage = {
  get: () => {
    const picked = localStorage.getItem(pickedKey);
    return isLanguage(picked) ? picked : null;
  },
  set: (language: Language) => localStorage.setItem(pickedKey, language),
  clear: () => localStorage.removeItem(pickedKey),
};

export const isLanguage = (value: unknown): value is Language => value === "en" || value === "id";

const build = (language: Language, setLanguage: (language: Language) => void) => ({
  language,
  setLanguage,
  t: texts[language],
  format: createFormat(texts[language]),
});
const LanguageContext = createContext(build("en", () => undefined));

export function LanguageProvider({ children }: { children: ReactNode }) {
  const [language, setLanguage] = useState<Language>(() => {
    const saved = localStorage.getItem(storageKey);
    return isLanguage(saved) ? saved : "en";
  });
  useEffect(() => {
    document.documentElement.lang = language;
    localStorage.setItem(storageKey, language);
  }, [language]);
  const value = useMemo(() => build(language, setLanguage), [language]);
  return <LanguageContext value={value}>{children}</LanguageContext>;
}

export const useText = () => useContext(LanguageContext);
