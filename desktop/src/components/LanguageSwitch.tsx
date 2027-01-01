import type { Language } from "../lib/i18n";
import { useText } from "../lib/i18n";

const choices: [Language, string][] = [["en", "English"], ["id", "Indonesia"]];

export function LanguageSwitch({ onChange, disabled = false }: { onChange: (language: Language) => void; disabled?: boolean }) {
  const { t, language } = useText();
  return <div className="language-switch" role="group" aria-label={t.language.label}>
    {choices.map(([value, name]) => <button key={value} type="button" lang={value} disabled={disabled} aria-pressed={language === value} onClick={() => { if (language !== value) onChange(value); }}>{name}</button>)}
  </div>;
}
