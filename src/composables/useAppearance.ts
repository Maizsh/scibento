import { computed, ref } from "vue";

export type AppearanceMode = "dark" | "light" | "system";

const STORAGE_KEY = "scibento.appearance";
const appearance = ref<AppearanceMode>(readInitialAppearance());
const systemPrefersDark = ref(true);
let initialized = false;

function readInitialAppearance(): AppearanceMode {
  if (typeof window === "undefined") {
    return "dark";
  }
  const saved = window.localStorage.getItem(STORAGE_KEY);
  return saved === "light" || saved === "system" || saved === "dark" ? saved : "dark";
}

function resolveAppearance(mode: AppearanceMode): "dark" | "light" {
  if (mode === "system") {
    return systemPrefersDark.value ? "dark" : "light";
  }
  return mode;
}

function applyAppearance() {
  if (typeof document === "undefined") {
    return;
  }
  const resolved = resolveAppearance(appearance.value);
  document.documentElement.dataset.theme = resolved;
  document.documentElement.classList.toggle("dark", resolved === "dark");
  document.documentElement.style.colorScheme = resolved;
}

export function initAppearance() {
  if (initialized || typeof window === "undefined") {
    applyAppearance();
    return;
  }
  initialized = true;
  const media = window.matchMedia("(prefers-color-scheme: dark)");
  systemPrefersDark.value = media.matches;
  media.addEventListener("change", (event) => {
    systemPrefersDark.value = event.matches;
    applyAppearance();
  });
  applyAppearance();
}

export function useAppearance() {
  initAppearance();
  const resolvedTheme = computed(() => resolveAppearance(appearance.value));
  const setAppearance = (mode: AppearanceMode) => {
    appearance.value = mode;
    window.localStorage.setItem(STORAGE_KEY, mode);
    applyAppearance();
  };
  return {
    appearance,
    resolvedTheme,
    setAppearance,
  };
}
