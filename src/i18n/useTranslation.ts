import { translations } from './translations';
import { useWorkspaceStore } from '@/stores/useWorkspaceStore';

export function useTranslation() {
  const language = useWorkspaceStore((s) => s.language);
  const setLanguage = useWorkspaceStore((s) => s.setLanguage);
  return {
    lang: language,
    setLanguage,
    t: translations[language],
  };
}
