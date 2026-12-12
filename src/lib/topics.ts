// Konu modelinin etiketleri (src-tauri/src/topic.rs LABELS) ve görünen İngilizce adları;
// çeviriler locales içindedir.
export const TOPICS = [
  "prompt",
  "work",
  "shopping",
  "finance",
  "travel",
  "health",
  "education",
  "tech",
  "food",
  "news",
  "personal",
] as const;

export const TOPIC_NAMES: Record<string, string> = {
  prompt: "Prompt",
  work: "Work & meetings",
  shopping: "Shopping",
  finance: "Money & finance",
  travel: "Travel",
  health: "Health",
  education: "Education",
  tech: "Software & tech",
  food: "Food",
  news: "News",
  personal: "Personal messages",
};
