import { useState, useEffect } from "react";
import { vi, TranslationKey } from "./vi";
import { en } from "./en";

export type Language = "vi" | "en";

let currentLang: Language = "vi";
const listeners = new Set<(lang: Language) => void>();

export const getLanguage = (): Language => currentLang;

export const setLanguage = (lang: Language) => {
  currentLang = lang;
  try {
    localStorage.setItem("myoffice_lang", lang);
  } catch {}
  listeners.forEach((fn) => fn(lang));
};

// Initialize from storage or system preference
try {
  const saved = localStorage.getItem("myoffice_lang");
  if (saved === "en" || saved === "vi") {
    currentLang = saved;
  }
} catch {}

export const t = (key: TranslationKey): string => {
  const dict = currentLang === "en" ? en : vi;
  return dict[key] || vi[key] || key;
};

export const useI18n = () => {
  const [lang, setLangState] = useState<Language>(currentLang);

  useEffect(() => {
    const handler = (newLang: Language) => setLangState(newLang);
    listeners.add(handler);
    return () => {
      listeners.delete(handler);
    };
  }, []);

  return {
    lang,
    setLanguage,
    t,
  };
};

export type { TranslationKey };
