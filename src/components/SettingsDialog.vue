<script setup lang="ts">
import {
  computed,
  nextTick,
  onMounted,
  onUnmounted,
  reactive,
  ref,
  watch,
} from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open as openDialog, save } from "@tauri-apps/plugin-dialog";
import {
  ArrowRight,
  Check,
  ChevronLeft,
  ChevronRight,
  Copy,
  Download,
  Eye,
  EyeOff,
  KeyRound,
  LifeBuoy,
  LoaderCircle,
  LogIn,
  Monitor,
  Moon,
  PackageOpen,
  RefreshCw,
  Save,
  ScrollText,
  Server,
  ShieldCheck,
  Sun,
  Terminal,
  Upload,
  X,
} from "lucide-vue-next";
import { useAppearance } from "../composables/useAppearance";

interface GeekConfig {
  relayBaseUrl: string;
  relayApiKey: string;
  relayModel: string;
  itContact: string;
}

interface EncryptedConfigPackage {
  format: "scibento-rpkg";
  version: 1;
  kdf: "PBKDF2-SHA256";
  iterations: number;
  salt: string;
  cipher: "AES-256-GCM";
  iv: string;
  data: string;
}

interface ConfigPayload {
  relayBaseUrl: string;
  relayApiKey: string;
  relayModel: string;
  itContact: string;
  appearance: "dark" | "light" | "system";
}

const GEEK_CONFIG_KEY = "scibento.geekConfig";
const SUPPORT_ID_KEY = "scibento.supportId";
const PACKAGE_ITERATIONS = 150_000;

const props = defineProps<{ open: boolean }>();
const emit = defineEmits<{ close: [] }>();
const { appearance, setAppearance } = useAppearance();

interface RuntimeSettings {
  selected: string;
  options: { id: string; label: string; available: boolean }[];
}

const runtimes = ref<RuntimeSettings | null>(null);
const runtimeBusy = ref(false);
const runtimeError = ref("");

async function updateRuntime(id?: string) {
  if (runtimeBusy.value) return;
  runtimeBusy.value = true;
  runtimeError.value = "";
  try {
    runtimes.value = id
      ? await invoke<RuntimeSettings>("set_agent_runtime", { id })
      : await invoke<RuntimeSettings>("agent_runtimes");
  } catch (error) {
    runtimeError.value = errorMessage(error);
  } finally {
    runtimeBusy.value = false;
  }
}

const panelElement = ref<HTMLDivElement | null>(null);
const closeButton = ref<HTMLButtonElement | null>(null);
const layer = ref<"normal" | "geek">("normal");
const expanded = ref<"import" | "login" | "support" | "export" | "logs" | null>(null);
const geekConfig = reactive<GeekConfig>({
  relayBaseUrl: "",
  relayApiKey: "",
  relayModel: "",
  itContact: "",
});
const showApiKey = ref(false);
const geekSaved = ref(false);
const geekSaving = ref(false);
const packagePassphrase = ref("");
const packagePath = ref("");
const configBusy = ref(false);
const configMessage = ref("");
const configError = ref("");
const loginRunning = ref(false);
const loginMessage = ref("");
const loginLines = ref<string[]>([]);
const supportCopied = ref<"id" | "diagnostics" | null>(null);
const logs = ref<string[]>([]);
const logsLoading = ref(false);
const logsCopied = ref(false);
const supportId = ref(readSupportId());
const unlisteners: UnlistenFn[] = [];

const appearanceOptions = [
  { value: "dark" as const, label: "深色", icon: Moon },
  { value: "light" as const, label: "浅色", icon: Sun },
  { value: "system" as const, label: "跟随系统", icon: Monitor },
];

const supportContact = computed(
  () => geekConfig.itContact.trim() || "请联系您的组织管理员或 IT 服务台",
);

function readSupportId(): string {
  const saved = window.localStorage.getItem(SUPPORT_ID_KEY);
  if (saved) {
    return saved;
  }
  const generated =
    typeof crypto.randomUUID === "function"
      ? crypto.randomUUID()
      : `SB-${Date.now().toString(36).toUpperCase()}`;
  window.localStorage.setItem(SUPPORT_ID_KEY, generated);
  return generated;
}

function loadGeekConfig() {
  try {
    const saved = window.localStorage.getItem(GEEK_CONFIG_KEY);
    if (!saved) {
      return;
    }
    const parsed = JSON.parse(saved) as Partial<GeekConfig>;
    geekConfig.relayBaseUrl = parsed.relayBaseUrl ?? "";
    geekConfig.relayApiKey = parsed.relayApiKey ?? "";
    geekConfig.relayModel = parsed.relayModel ?? "";
    geekConfig.itContact = parsed.itContact ?? "";
  } catch {
    geekSaved.value = false;
  }
}

function persistGeekConfig() {
  window.localStorage.setItem(GEEK_CONFIG_KEY, JSON.stringify(geekConfig));
}

async function syncRuntimeConfig() {
  if (!("__TAURI_INTERNALS__" in window)) {
    return;
  }
  await invoke("save_codex_runtime_config", {
    config: {
      relayBaseUrl: geekConfig.relayBaseUrl.trim(),
      relayApiKey: geekConfig.relayApiKey.trim(),
      relayModel: geekConfig.relayModel.trim(),
    },
  });
}

async function saveGeekConfig() {
  configError.value = "";
  const baseUrl = geekConfig.relayBaseUrl.trim();
  const apiKey = geekConfig.relayApiKey.trim();
  if (Boolean(baseUrl) !== Boolean(apiKey)) {
    configError.value = "Base URL 与 API Key 需要同时填写；两者留空则使用 ChatGPT 登录";
    return;
  }
  if (baseUrl) {
    try {
      const parsed = new URL(baseUrl);
      if (!["http:", "https:"].includes(parsed.protocol)) {
        throw new Error("仅支持 HTTP 或 HTTPS 地址");
      }
      if (parsed.username || parsed.password) {
        throw new Error("地址不能包含账号信息");
      }
    } catch (error) {
      configError.value =
        error instanceof Error &&
        (error.message.includes("仅支持") || error.message.includes("账号信息"))
          ? error.message
          : "请输入有效的中转站 API 地址";
      return;
    }
  }
  geekConfig.relayBaseUrl = baseUrl;
  geekConfig.relayApiKey = apiKey;
  geekConfig.relayModel = geekConfig.relayModel.trim();
  geekSaving.value = true;
  try {
    await syncRuntimeConfig();
    persistGeekConfig();
    geekSaved.value = true;
    window.setTimeout(() => {
      geekSaved.value = false;
    }, 1800);
  } catch (error) {
    configError.value = errorMessage(error);
  } finally {
    geekSaving.value = false;
  }
}

function switchLayer(nextLayer: "normal" | "geek") {
  layer.value = nextLayer;
  expanded.value = null;
  configMessage.value = "";
  configError.value = "";
  packagePassphrase.value = "";
  packagePath.value = "";
  void nextTick(() => panelElement.value?.focus());
}

function closeDialog() {
  emit("close");
}

function handleWindowKeydown(event: KeyboardEvent) {
  if (!props.open) {
    return;
  }
  if (event.key === "Escape") {
    event.preventDefault();
    if (layer.value === "geek") {
      switchLayer("normal");
    } else {
      closeDialog();
    }
    return;
  }
  if (event.key !== "Tab") {
    return;
  }
  const panel = panelElement.value;
  if (!panel) {
    return;
  }
  const focusable = Array.from(
    panel.querySelectorAll<HTMLElement>(
      'button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])',
    ),
  ).filter((element) => element.offsetParent !== null);
  if (!focusable.length) {
    return;
  }
  const first = focusable[0];
  const last = focusable[focusable.length - 1];
  if (event.shiftKey && document.activeElement === first) {
    event.preventDefault();
    last.focus();
  } else if (!event.shiftKey && document.activeElement === last) {
    event.preventDefault();
    first.focus();
  }
}

function toggleSection(section: typeof expanded.value) {
  const opening = expanded.value !== section;
  expanded.value = opening ? section : null;
  configMessage.value = "";
  configError.value = "";
  if (opening && section === "login") {
    void startLogin();
  }
}

async function startLogin() {
  if (loginRunning.value) {
    return;
  }
  expanded.value = "login";
  loginRunning.value = true;
  loginLines.value = [];
  loginMessage.value = "正在启动 ChatGPT 登录…";
  try {
    await invoke("start_chatgpt_login");
  } catch (error) {
    loginRunning.value = false;
    loginMessage.value = errorMessage(error);
  }
}

async function chooseImportPackage() {
  configError.value = "";
  configMessage.value = "";
  try {
    const selected = await openDialog({
      multiple: false,
      directory: false,
      filters: [{ name: "SciBento 配置包", extensions: ["rpkg"] }],
    });
    const path = Array.isArray(selected) ? selected[0] : selected;
    if (path) {
      packagePath.value = path;
    }
  } catch (error) {
    configError.value = errorMessage(error);
  }
}

async function importConfigPackage() {
  if (!packagePath.value || !packagePassphrase.value) {
    configError.value = "请选择配置包并输入密码";
    return;
  }
  if (packagePassphrase.value.length < 6) {
    configError.value = "配置包密码至少需要 6 位";
    return;
  }
  configBusy.value = true;
  configError.value = "";
  configMessage.value = "";
  try {
    const bytes = await invoke<number[]>("read_config_package", {
      path: packagePath.value,
    });
    const encrypted = JSON.parse(
      new TextDecoder().decode(new Uint8Array(bytes)),
    ) as EncryptedConfigPackage;
    const payload = await decryptPackage(encrypted, packagePassphrase.value);
    await applyConfigPayload(payload);
    configMessage.value = "配置包已导入";
    packagePath.value = "";
    packagePassphrase.value = "";
  } catch (error) {
    configError.value = errorMessage(error);
  } finally {
    configBusy.value = false;
  }
}

async function exportConfigPackage() {
  if (packagePassphrase.value.length < 6) {
    configError.value = "请先设置至少 6 位的配置包密码";
    return;
  }
  configBusy.value = true;
  configError.value = "";
  configMessage.value = "";
  try {
    const destination = await save({
      defaultPath: "scibento-config.rpkg",
      filters: [{ name: "SciBento 配置包", extensions: ["rpkg"] }],
    });
    if (!destination) {
      return;
    }
    const payload: ConfigPayload = {
      relayBaseUrl: geekConfig.relayBaseUrl.trim(),
      relayApiKey: geekConfig.relayApiKey.trim(),
      relayModel: geekConfig.relayModel.trim(),
      itContact: geekConfig.itContact.trim(),
      appearance: appearance.value,
    };
    const encrypted = await encryptPackage(payload, packagePassphrase.value);
    const bytes = new TextEncoder().encode(JSON.stringify(encrypted));
    await invoke("write_config_package", {
      path: destination,
      data: Array.from(bytes),
    });
    configMessage.value = "加密配置包已导出";
    packagePassphrase.value = "";
  } catch (error) {
    configError.value = errorMessage(error);
  } finally {
    configBusy.value = false;
  }
}

async function applyConfigPayload(payload: ConfigPayload) {
  geekConfig.relayBaseUrl =
    typeof payload.relayBaseUrl === "string" ? payload.relayBaseUrl : "";
  geekConfig.relayApiKey =
    typeof payload.relayApiKey === "string" ? payload.relayApiKey : "";
  geekConfig.relayModel =
    typeof payload.relayModel === "string" ? payload.relayModel : "";
  geekConfig.itContact =
    typeof payload.itContact === "string" ? payload.itContact : "";
  if (["dark", "light", "system"].includes(payload.appearance)) {
    setAppearance(payload.appearance);
  }
  await syncRuntimeConfig();
  persistGeekConfig();
}

async function encryptPackage(payload: ConfigPayload, passphrase: string) {
  const encoder = new TextEncoder();
  const salt = crypto.getRandomValues(new Uint8Array(16));
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const key = await deriveKey(passphrase, salt);
  const encrypted = await crypto.subtle.encrypt(
    { name: "AES-GCM", iv: bufferSource(iv) },
    key,
    encoder.encode(JSON.stringify(payload)),
  );
  return {
    format: "scibento-rpkg",
    version: 1,
    kdf: "PBKDF2-SHA256",
    iterations: PACKAGE_ITERATIONS,
    salt: toBase64(salt),
    cipher: "AES-256-GCM",
    iv: toBase64(iv),
    data: toBase64(new Uint8Array(encrypted)),
  } satisfies EncryptedConfigPackage;
}

async function decryptPackage(
  encrypted: EncryptedConfigPackage,
  passphrase: string,
): Promise<ConfigPayload> {
  if (
    encrypted.format !== "scibento-rpkg" ||
    encrypted.version !== 1 ||
    encrypted.kdf !== "PBKDF2-SHA256" ||
    encrypted.cipher !== "AES-256-GCM"
  ) {
    throw new Error("配置包格式不受支持");
  }
  const salt = fromBase64(encrypted.salt);
  const iv = fromBase64(encrypted.iv);
  const data = fromBase64(encrypted.data);
  const key = await deriveKey(passphrase, salt, encrypted.iterations);
  try {
    const decrypted = await crypto.subtle.decrypt(
      { name: "AES-GCM", iv: bufferSource(iv) },
      key,
      bufferSource(data),
    );
    return JSON.parse(new TextDecoder().decode(decrypted)) as ConfigPayload;
  } catch {
    throw new Error("配置包密码错误或文件已损坏");
  }
}

async function deriveKey(passphrase: string, salt: Uint8Array, iterations = PACKAGE_ITERATIONS) {
  const baseKey = await crypto.subtle.importKey(
    "raw",
    new TextEncoder().encode(passphrase),
    "PBKDF2",
    false,
    ["deriveKey"],
  );
  return crypto.subtle.deriveKey(
    {
      name: "PBKDF2",
      salt: bufferSource(salt),
      iterations,
      hash: "SHA-256",
    },
    baseKey,
    { name: "AES-GCM", length: 256 },
    false,
    ["encrypt", "decrypt"],
  );
}

function bufferSource(bytes: Uint8Array): ArrayBuffer {
  return bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) as ArrayBuffer;
}

function toBase64(bytes: Uint8Array): string {
  let binary = "";
  for (const byte of bytes) {
    binary += String.fromCharCode(byte);
  }
  return window.btoa(binary);
}

function fromBase64(value: string): Uint8Array {
  const binary = window.atob(value);
  return Uint8Array.from(binary, (character) => character.charCodeAt(0));
}

async function copySupportInfo(kind: "id" | "diagnostics") {
  const diagnostics = await loadDiagnostics();
  const content =
    kind === "id"
      ? supportId.value
      : [
          `SciBento Support ID: ${supportId.value}`,
          `App: ${navigator.userAgent}`,
          `Relay configured: ${geekConfig.relayBaseUrl ? "yes" : "no"}`,
          "Diagnostics:",
          diagnostics.length ? diagnostics.join("\n") : "(none)",
        ].join("\n");
  try {
    await navigator.clipboard.writeText(content);
    supportCopied.value = kind;
    window.setTimeout(() => {
      supportCopied.value = null;
    }, 1600);
  } catch (error) {
    configError.value = errorMessage(error);
  }
}

async function loadDiagnostics() {
  if (!("__TAURI_INTERNALS__" in window)) {
    return logs.value;
  }
  logsLoading.value = true;
  try {
    logs.value = await invoke<string[]>("get_diagnostics");
    return logs.value;
  } catch (error) {
    configError.value = errorMessage(error);
    return logs.value;
  } finally {
    logsLoading.value = false;
  }
}

async function toggleLogs() {
  if (expanded.value === "logs") {
    expanded.value = null;
    return;
  }
  expanded.value = "logs";
  await loadDiagnostics();
}

async function copyLogs() {
  await loadDiagnostics();
  try {
    await navigator.clipboard.writeText(logs.value.join("\n") || "(none)");
    logsCopied.value = true;
    window.setTimeout(() => {
      logsCopied.value = false;
    }, 1600);
  } catch (error) {
    configError.value = errorMessage(error);
  }
}

function errorMessage(error: unknown): string {
  if (typeof error === "string") {
    return error;
  }
  if (
    typeof error === "object" &&
    error !== null &&
    "message" in error &&
    typeof error.message === "string"
  ) {
    return error.message;
  }
  return "操作未能完成";
}

watch(
  () => props.open,
  (open) => {
    if (!open) {
      return;
    }
    void updateRuntime();
    layer.value = "normal";
    expanded.value = null;
    configError.value = "";
    configMessage.value = "";
    loadGeekConfig();
    void nextTick(() => closeButton.value?.focus());
  },
);

onMounted(() => {
  window.addEventListener("keydown", handleWindowKeydown);
  loadGeekConfig();
  if (geekConfig.relayBaseUrl || geekConfig.relayApiKey || geekConfig.relayModel) {
    void syncRuntimeConfig().catch((error) => {
      configError.value = errorMessage(error);
    });
  }
  if ("__TAURI_INTERNALS__" in window) {
    void listen<string>("auth:progress", (event) => {
      loginMessage.value = event.payload;
      loginLines.value = [...loginLines.value.slice(-5), event.payload];
    }).then((unlisten) => unlisteners.push(unlisten));
    void listen<{ success: boolean; message: string }>("auth:completed", (event) => {
      loginRunning.value = false;
      loginMessage.value = event.payload.message;
      if (event.payload.success) {
        loginLines.value = [...loginLines.value.slice(-4), "登录完成"];
      }
    }).then((unlisten) => unlisteners.push(unlisten));
  }
});

onUnmounted(() => {
  window.removeEventListener("keydown", handleWindowKeydown);
  for (const unlisten of unlisteners) {
    unlisten();
  }
});
</script>

<template>
  <Teleport to="body">
    <div v-if="open" class="settings-overlay" @mousedown.self="closeDialog">
      <section
        ref="panelElement"
        class="settings-panel"
        :class="{ geek: layer === 'geek' }"
        role="dialog"
        aria-modal="true"
        :aria-label="layer === 'normal' ? '设置' : '模型与 API 配置'"
        tabindex="-1"
      >
        <template v-if="layer === 'normal'">
          <header class="settings-header">
            <div>
              <h2>设置</h2>
            </div>
            <button
              ref="closeButton"
              class="icon-button"
              type="button"
              aria-label="关闭设置"
              title="关闭"
              @click="closeDialog"
            >
              <X :size="20" />
            </button>
          </header>

          <div class="settings-body normal-body">
            <div class="settings-list">
              <button
                class="settings-entry"
                type="button"
                :aria-expanded="expanded === 'import'"
                @click="toggleSection('import')"
              >
                <span class="entry-icon"><PackageOpen :size="21" aria-hidden="true" /></span>
                <span class="entry-label">导入配置包</span>
                <ChevronRight
                  :size="18"
                  class="entry-chevron"
                  :class="{ expanded: expanded === 'import' }"
                  aria-hidden="true"
                />
              </button>
              <div v-if="expanded === 'import'" class="entry-detail">
                <div class="package-pick-row">
                  <button class="secondary-button" type="button" @click="chooseImportPackage">
                    <Upload :size="16" aria-hidden="true" />
                    选择配置包
                  </button>
                  <span class="selected-file" :title="packagePath">
                    {{ packagePath ? packagePath.split(/[\\/]/).pop() : "尚未选择 .rpkg 文件" }}
                  </span>
                </div>
                <label class="field-label" for="import-passphrase">配置包密码</label>
                <div class="field-with-action">
                  <input
                    id="import-passphrase"
                    v-model="packagePassphrase"
                    class="text-input"
                    type="password"
                    autocomplete="current-password"
                    placeholder="输入至少 6 位密码"
                  />
                  <button
                    class="primary-button"
                    type="button"
                    :disabled="configBusy"
                    @click="importConfigPackage"
                  >
                    <LoaderCircle v-if="configBusy" :size="16" class="spin" />
                    <Download v-else :size="16" aria-hidden="true" />
                    导入
                  </button>
                </div>
              </div>

              <button
                class="settings-entry"
                type="button"
                :aria-expanded="expanded === 'login'"
                @click="toggleSection('login')"
              >
                <span class="entry-icon"><LogIn :size="21" aria-hidden="true" /></span>
                <span class="entry-label">登录 ChatGPT</span>
                <LoaderCircle
                  v-if="loginRunning"
                  :size="17"
                  class="spin entry-spinner"
                  aria-label="登录进行中"
                />
                <ChevronRight
                  v-else
                  :size="18"
                  class="entry-chevron"
                  :class="{ expanded: expanded === 'login' }"
                  aria-hidden="true"
                />
              </button>
              <div v-if="expanded === 'login'" class="entry-detail login-detail">
                <p>{{ loginMessage || "正在准备登录" }}</p>
                <pre v-if="loginLines.length">{{ loginLines.join("\n") }}</pre>
                <button
                  class="secondary-button"
                  type="button"
                  :disabled="loginRunning"
                  @click="startLogin"
                >
                  <RefreshCw :size="15" aria-hidden="true" />
                  重新发起登录
                </button>
              </div>

              <div class="settings-entry appearance-entry">
                <span class="entry-icon"><Server :size="21" aria-hidden="true" /></span>
                <div>
                  <span class="entry-label">Agent 引擎</span>
                  <p class="runtime-hint">用于新会话和独立任务</p>
                </div>
                <div v-if="runtimes && runtimes.options.filter(o => o.available).length > 1" class="runtime-options" role="group" aria-label="默认 Agent 引擎">
                  <button
                    v-for="option in runtimes.options.filter(o => o.available)"
                    :key="option.id"
                    type="button"
                    :disabled="runtimeBusy || !option.available"
                    :aria-pressed="option.id === runtimes.selected"
                    :title="option.label"
                    @click="updateRuntime(option.id)"
                  >
                    {{ option.id === "dsh" ? "DSH" : option.label }}{{ option.available ? "" : " · 未接入" }}
                  </button>
                </div>
                <span v-else-if="runtimes">{{ runtimes.options.find(o => o.id === runtimes?.selected)?.label }}</span>
                <span v-else-if="runtimeBusy">读取中…</span>
              </div>
              <p v-if="runtimeError" class="entry-detail" role="alert">{{ runtimeError }}</p>

              <div class="settings-entry appearance-entry">
                <span class="entry-icon"><Sun :size="21" aria-hidden="true" /></span>
                <span class="entry-label">外观切换</span>
                <div class="appearance-switch" role="group" aria-label="外观切换">
                  <button
                    v-for="option in appearanceOptions"
                    :key="option.value"
                    type="button"
                    :class="{ active: appearance === option.value }"
                    :aria-pressed="appearance === option.value"
                    :title="option.label"
                    @click="setAppearance(option.value)"
                  >
                    <component :is="option.icon" :size="15" aria-hidden="true" />
                    <span class="sr-only">{{ option.label }}</span>
                  </button>
                </div>
              </div>

              <button
                class="settings-entry"
                type="button"
                :aria-expanded="expanded === 'support'"
                @click="toggleSection('support')"
              >
                <span class="entry-icon"><LifeBuoy :size="21" aria-hidden="true" /></span>
                <span class="entry-label">联系技术支持</span>
                <ChevronRight
                  :size="18"
                  class="entry-chevron"
                  :class="{ expanded: expanded === 'support' }"
                  aria-hidden="true"
                />
              </button>
              <div v-if="expanded === 'support'" class="entry-detail support-detail">
                <p class="support-contact">{{ supportContact }}</p>
                <div class="support-id-row">
                  <span>支持编号</span>
                  <code>{{ supportId }}</code>
                </div>
                <div class="support-actions">
                  <button
                    class="secondary-button"
                    type="button"
                    @click="copySupportInfo('id')"
                  >
                    <Check v-if="supportCopied === 'id'" :size="15" aria-hidden="true" />
                    <Copy v-else :size="15" aria-hidden="true" />
                    {{ supportCopied === "id" ? "已复制" : "复制编号" }}
                  </button>
                  <button
                    class="secondary-button"
                    type="button"
                    @click="copySupportInfo('diagnostics')"
                  >
                    <Check
                      v-if="supportCopied === 'diagnostics'"
                      :size="15"
                      aria-hidden="true"
                    />
                    <Copy v-else :size="15" aria-hidden="true" />
                    {{ supportCopied === "diagnostics" ? "已复制" : "复制诊断摘要" }}
                  </button>
                </div>
              </div>
            </div>

            <p v-if="configMessage" class="settings-message success" role="status">
              <Check :size="15" aria-hidden="true" />
              {{ configMessage }}
            </p>
            <p v-if="configError" class="settings-message error" role="alert">
              {{ configError }}
            </p>

            <footer class="normal-footer">
              <button class="geek-entry" type="button" @click="switchLayer('geek')">
                <Terminal :size="15" aria-hidden="true" />
                <span>模型与 API 配置</span>
                <ArrowRight :size="14" aria-hidden="true" />
              </button>
            </footer>
          </div>
        </template>

        <template v-else>
          <header class="settings-header geek-header">
            <button
              class="icon-button back-button"
              type="button"
              aria-label="返回普通设置"
              title="返回"
              @click="switchLayer('normal')"
            >
              <ChevronLeft :size="21" />
            </button>
            <div class="geek-title">
              <h2>模型与 API 配置</h2>
              <span><ShieldCheck :size="12" aria-hidden="true" />管理员</span>
            </div>
            <button
              class="icon-button"
              type="button"
              aria-label="关闭设置"
              title="关闭"
              @click="closeDialog"
            >
              <X :size="20" />
            </button>
          </header>

          <div class="settings-body geek-body">
            <section class="geek-section">
              <div class="geek-section-heading">
                <Server :size="18" aria-hidden="true" />
                <h3>中转站 API</h3>
              </div>
              <div class="geek-form">
                <label class="field-label" for="relay-base-url">Base URL</label>
                <input
                  id="relay-base-url"
                  v-model="geekConfig.relayBaseUrl"
                  class="text-input"
                  type="url"
                  spellcheck="false"
                  placeholder="https://api.example.com/v1"
                />
                <label class="field-label" for="relay-api-key">API Key</label>
                <div class="secret-input">
                  <KeyRound :size="15" aria-hidden="true" />
                  <input
                    id="relay-api-key"
                    v-model="geekConfig.relayApiKey"
                    autocomplete="off"
                    spellcheck="false"
                    placeholder="sk-..."
                    :type="showApiKey ? 'text' : 'password'"
                  />
                  <button
                    type="button"
                    :aria-label="showApiKey ? '隐藏 API Key' : '显示 API Key'"
                    :title="showApiKey ? '隐藏' : '显示'"
                    @click="showApiKey = !showApiKey"
                  >
                    <EyeOff v-if="showApiKey" :size="16" />
                    <Eye v-else :size="16" />
                  </button>
                </div>
                <label class="field-label" for="relay-model">默认模型（可选）</label>
                <input
                  id="relay-model"
                  v-model="geekConfig.relayModel"
                  class="text-input"
                  type="text"
                  spellcheck="false"
                  placeholder="gpt-5-codex"
                />
                <label class="field-label" for="it-contact">IT 客服联系方式（可选）</label>
                <input
                  id="it-contact"
                  v-model="geekConfig.itContact"
                  class="text-input"
                  type="text"
                  autocomplete="off"
                  placeholder="企业微信、邮箱或服务台电话"
                />
                <div class="geek-form-actions">
                  <span v-if="geekSaved" class="saved-state">
                    <Check :size="14" aria-hidden="true" />
                    已保存
                  </span>
                  <button
                    class="primary-button"
                    type="button"
                    :disabled="geekSaving"
                    @click="saveGeekConfig"
                  >
                    <LoaderCircle v-if="geekSaving" :size="16" class="spin" />
                    <Save v-else :size="16" aria-hidden="true" />
                    保存配置
                  </button>
                </div>
              </div>
            </section>

            <section class="geek-section">
              <button
                class="geek-action-row"
                type="button"
                :aria-expanded="expanded === 'export'"
                @click="toggleSection('export')"
              >
                <span class="entry-icon"><PackageOpen :size="20" aria-hidden="true" /></span>
                <span>
                  <strong>导出加密配置包</strong>
                  <small>AES-256-GCM · .rpkg</small>
                </span>
                <ChevronRight
                  :size="18"
                  class="entry-chevron"
                  :class="{ expanded: expanded === 'export' }"
                  aria-hidden="true"
                />
              </button>
              <div v-if="expanded === 'export'" class="geek-detail">
                <label class="field-label" for="export-passphrase">配置包密码</label>
                <div class="field-with-action">
                  <input
                    id="export-passphrase"
                    v-model="packagePassphrase"
                    class="text-input"
                    type="password"
                    autocomplete="new-password"
                    placeholder="至少 6 位"
                  />
                  <button
                    class="primary-button"
                    type="button"
                    :disabled="configBusy"
                    @click="exportConfigPackage"
                  >
                    <LoaderCircle v-if="configBusy" :size="16" class="spin" />
                    <Download v-else :size="16" aria-hidden="true" />
                    选择位置并导出
                  </button>
                </div>
              </div>
            </section>

            <section class="geek-section">
              <button
                class="geek-action-row"
                type="button"
                :aria-expanded="expanded === 'logs'"
                @click="toggleLogs"
              >
                <span class="entry-icon"><ScrollText :size="20" aria-hidden="true" /></span>
                <span>
                  <strong>看日志</strong>
                  <small>Codex 隔离进程诊断</small>
                </span>
                <ChevronRight
                  :size="18"
                  class="entry-chevron"
                  :class="{ expanded: expanded === 'logs' }"
                  aria-hidden="true"
                />
              </button>
              <div v-if="expanded === 'logs'" class="geek-detail logs-detail">
                <div class="logs-toolbar">
                  <span>{{ logs.length }} 条记录</span>
                  <div>
                    <button
                      type="button"
                      :disabled="logsLoading"
                      title="刷新日志"
                      aria-label="刷新日志"
                      @click="loadDiagnostics"
                    >
                      <RefreshCw :size="15" :class="{ spin: logsLoading }" />
                    </button>
                    <button
                      type="button"
                      title="复制日志"
                      aria-label="复制日志"
                      @click="copyLogs"
                    >
                      <Check v-if="logsCopied" :size="15" />
                      <Copy v-else :size="15" />
                    </button>
                  </div>
                </div>
                <pre class="logs-console">{{ logs.length ? logs.join("\n") : "暂无运行日志" }}</pre>
              </div>
            </section>

            <p v-if="configMessage" class="settings-message success" role="status">
              <Check :size="15" aria-hidden="true" />
              {{ configMessage }}
            </p>
            <p v-if="configError" class="settings-message error" role="alert">
              {{ configError }}
            </p>

            <footer class="geek-footer">
              <button type="button" @click="switchLayer('normal')">
                <ChevronLeft :size="14" aria-hidden="true" />
                返回普通设置
              </button>
              <span
                class="font-credit"
                title="HarmonyOS Sans Fonts © Huawei Device Co., Ltd. · Inter Project Authors"
              >
                字体：Inter · HarmonyOS Sans
              </span>
            </footer>
          </div>
        </template>
      </section>
    </div>
  </Teleport>
</template>

<style scoped>
.settings-overlay {
  position: fixed;
  z-index: 1300;
  inset: 0;
  display: grid;
  padding: 28px;
  place-items: center;
  background: rgb(0 0 0 / 58%);
  backdrop-filter: blur(8px);
}

.settings-panel {
  display: grid;
  grid-template-rows: 68px minmax(0, 1fr);
  width: min(580px, 100%);
  max-height: min(720px, calc(100vh - 56px));
  overflow: hidden;
  border: 1px solid #454545;
  border-radius: 18px;
  outline: none;
  background: #252525;
  color: #ededed;
  box-shadow: 0 28px 80px rgb(0 0 0 / 48%);
}

.settings-panel.geek {
  width: min(680px, 100%);
}

.settings-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 0 16px 0 24px;
  border-bottom: 1px solid #383838;
  background: #292929;
}

.settings-header h2 {
  margin: 0;
  font-size: 20px;
  font-weight: 670;
  line-height: 1.2;
}

.icon-button {
  display: grid;
  flex: none;
  width: 38px;
  height: 38px;
  padding: 0;
  place-items: center;
  border: 0;
  border-radius: 9px;
  background: transparent;
  color: #a5a5a5;
  cursor: pointer;
  transition:
    background-color 150ms ease,
    color 150ms ease;
}

.icon-button:hover {
  background: #393939;
  color: #fff;
}

.geek-header {
  justify-content: flex-start;
  padding-left: 12px;
}

.geek-title {
  display: flex;
  align-items: center;
  gap: 9px;
  margin-right: auto;
}

.geek-title span {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 3px 7px;
  border: 1px solid #4d5f54;
  border-radius: 7px;
  background: #29332d;
  color: #8fc7b2;
  font-size: 10px;
  font-weight: 620;
}

.settings-body {
  min-height: 0;
  overflow: auto;
  padding: 14px 18px 12px;
}

.normal-body {
  display: flex;
  flex-direction: column;
  padding: 20px 22px 12px;
}

.settings-list {
  display: grid;
  overflow: hidden;
  border: 1px solid #3b3b3b;
  border-radius: 12px;
  background: #2b2b2b;
}

.settings-entry {
  display: grid;
  grid-template-columns: 38px minmax(0, 1fr) 28px;
  align-items: center;
  gap: 12px;
  width: 100%;
  min-height: 64px;
  padding: 0 15px;
  border: 0;
  border-bottom: 1px solid #3a3a3a;
  background: transparent;
  color: #e1e1e1;
  cursor: pointer;
  text-align: left;
  transition: background-color 150ms ease;
}

.settings-entry:last-child {
  border-bottom: 0;
}

.settings-entry:hover {
  background: #343434;
}

.entry-icon {
  display: grid;
  width: 36px;
  height: 36px;
  place-items: center;
  border-radius: 9px;
  background: #363636;
  color: #b7c5f7;
}

.entry-label {
  min-width: 0;
  overflow: hidden;
  font-size: 15px;
  font-weight: 560;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.entry-chevron {
  justify-self: center;
  color: #888;
  transition: transform 160ms ease;
}

.entry-chevron.expanded {
  transform: rotate(90deg);
}

.entry-spinner {
  justify-self: center;
  color: #91a9ff;
}

.appearance-entry {
  grid-template-columns: 38px minmax(0, 1fr) auto;
  cursor: default;
}

.appearance-entry:hover {
  background: transparent;
}

.runtime-hint {
  margin: 3px 0 0;
  font-size: 12px;
  opacity: 0.7;
}

.runtime-options {
  display: flex;
  gap: 4px;
}

.runtime-options button {
  padding: 6px 9px;
  border: 0;
  border-radius: 6px;
  color: inherit;
  background: transparent;
  font-size: 12px;
  cursor: pointer;
}

.runtime-options button[aria-pressed="true"] {
  background: #4667c7;
  color: white;
}

.runtime-options button:disabled {
  opacity: 0.55;
  cursor: default;
}

.appearance-switch {
  display: grid;
  grid-template-columns: repeat(3, 32px);
  gap: 3px;
  padding: 3px;
  border-radius: 9px;
  background: #1f1f1f;
}

.appearance-switch button {
  display: grid;
  width: 32px;
  height: 30px;
  padding: 0;
  place-items: center;
  border: 0;
  border-radius: 7px;
  background: transparent;
  color: #8e8e8e;
  cursor: pointer;
}

.appearance-switch button:hover {
  color: #ddd;
}

.appearance-switch button.active {
  background: #3d4f89;
  color: #fff;
}

.entry-detail,
.geek-detail {
  padding: 15px 16px 17px;
  border-bottom: 1px solid #3a3a3a;
  background: #252525;
}

.package-pick-row,
.field-with-action,
.support-actions,
.support-id-row,
.geek-form-actions {
  display: flex;
  align-items: center;
  gap: 9px;
}

.package-pick-row {
  margin-bottom: 12px;
}

.selected-file {
  min-width: 0;
  overflow: hidden;
  color: #969696;
  font-size: 12px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.field-label {
  display: block;
  margin: 10px 0 6px;
  color: #a8a8a8;
  font-size: 12px;
  font-weight: 560;
}

.text-input,
.secret-input {
  width: 100%;
  min-height: 40px;
  border: 1px solid #484848;
  border-radius: 9px;
  outline: 0;
  background: #1f1f1f;
  color: #ededed;
  font-size: 13px;
  transition:
    border-color 150ms ease,
    box-shadow 150ms ease;
}

.text-input {
  flex: 1;
  min-width: 0;
  padding: 0 11px;
}

.text-input:focus,
.secret-input:focus-within {
  border-color: #6681e5;
  box-shadow: 0 0 0 3px rgb(68 107 228 / 16%);
}

.secret-input {
  display: grid;
  grid-template-columns: 26px minmax(0, 1fr) 36px;
  align-items: center;
  padding: 0 3px 0 8px;
  color: #858585;
}

.secret-input input {
  min-width: 0;
  height: 38px;
  border: 0;
  outline: 0;
  background: transparent;
  color: #ededed;
  font-size: 13px;
}

.secret-input button {
  display: grid;
  width: 32px;
  height: 32px;
  padding: 0;
  place-items: center;
  border: 0;
  border-radius: 7px;
  background: transparent;
  color: #8e8e8e;
  cursor: pointer;
}

.secret-input button:hover {
  background: #333;
  color: #ddd;
}

.primary-button,
.secondary-button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  flex: none;
  min-height: 38px;
  padding: 0 13px;
  border-radius: 9px;
  cursor: pointer;
  font-size: 12px;
  font-weight: 620;
  transition:
    background-color 150ms ease,
    opacity 150ms ease;
}

.primary-button {
  border: 1px solid #4965cf;
  background: #3e5fc9;
  color: #fff;
}

.primary-button:hover:not(:disabled) {
  background: #4f6fd8;
}

.secondary-button {
  border: 1px solid #494949;
  background: #323232;
  color: #d4d4d4;
}

.secondary-button:hover:not(:disabled) {
  background: #3e3e3e;
}

.primary-button:disabled,
.secondary-button:disabled {
  cursor: wait;
  opacity: 0.55;
}

.login-detail p {
  margin: 0 0 8px;
  color: #c8d2f7;
  font-size: 13px;
}

.login-detail pre {
  max-height: 110px;
  margin: 0 0 11px;
  overflow: auto;
  padding: 9px;
  border: 1px solid #3c3c3c;
  border-radius: 8px;
  background: #191919;
  color: #a9b7e8;
  font-family: ui-monospace, "Cascadia Code", Consolas, monospace;
  font-size: 11px;
  line-height: 1.45;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  user-select: text;
}

.support-contact {
  margin: 0 0 11px;
  color: #d2d2d2;
  font-size: 13px;
  line-height: 1.5;
}

.support-id-row {
  justify-content: space-between;
  margin-bottom: 11px;
  color: #929292;
  font-size: 12px;
}

.support-id-row code {
  padding: 3px 7px;
  border: 1px solid #414141;
  border-radius: 6px;
  background: #1e1e1e;
  color: #b9c6f3;
  font-family: ui-monospace, "Cascadia Code", Consolas, monospace;
  font-size: 11px;
  user-select: text;
}

.support-actions {
  align-items: stretch;
}

.support-actions button {
  flex: 1;
}

.settings-message {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 12px 2px 0;
  font-size: 12px;
}

.settings-message.success {
  color: #8fd1b9;
}

.settings-message.error {
  color: #f0a39b;
}

.normal-footer {
  display: flex;
  justify-content: center;
  margin-top: auto;
  padding-top: 20px;
}

.geek-entry {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-height: 34px;
  padding: 0 9px;
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: #787878;
  cursor: pointer;
  font-size: 12px;
  transition:
    color 150ms ease,
    background-color 150ms ease;
}

.geek-entry:hover {
  background: #303030;
  color: #bdbdbd;
}

.geek-body {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 14px 18px 8px;
}

.geek-body > * {
  flex-shrink: 0;
}

.geek-section {
  overflow: hidden;
  border: 1px solid #3d3d3d;
  border-radius: 12px;
  background: #2b2b2b;
}

.geek-section-heading {
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 44px;
  padding: 0 15px;
  border-bottom: 1px solid #3c3c3c;
  color: #a8b9f7;
}

.geek-section-heading h3 {
  margin: 0;
  color: #e5e5e5;
  font-size: 14px;
  font-weight: 630;
}

.geek-form {
  padding: 2px 15px 10px;
}

.geek-form .field-label {
  margin: 8px 0 5px;
}

.geek-form-actions {
  justify-content: flex-end;
  margin-top: 10px;
}

.saved-state {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  margin-right: auto;
  color: #85cdb4;
  font-size: 12px;
}

.geek-action-row {
  display: grid;
  grid-template-columns: 38px minmax(0, 1fr) 28px;
  align-items: center;
  gap: 11px;
  width: 100%;
  min-height: 62px;
  padding: 0 14px;
  border: 0;
  background: transparent;
  color: #d7d7d7;
  cursor: pointer;
  text-align: left;
}

.geek-action-row:hover {
  background: #343434;
}

.geek-action-row > span:nth-child(2) {
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.geek-action-row strong {
  font-size: 13px;
  font-weight: 600;
}

.geek-action-row small {
  margin-top: 2px;
  color: #888;
  font-size: 10px;
}

.geek-detail {
  border-top: 1px solid #3b3b3b;
  border-bottom: 0;
  background: #242424;
}

.logs-detail {
  padding: 11px 13px 13px;
}

.logs-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 8px;
  color: #929292;
  font-size: 11px;
}

.logs-toolbar div {
  display: flex;
  gap: 3px;
}

.logs-toolbar button {
  display: grid;
  width: 30px;
  height: 30px;
  padding: 0;
  place-items: center;
  border: 0;
  border-radius: 7px;
  background: transparent;
  color: #aaa;
  cursor: pointer;
}

.logs-toolbar button:hover {
  background: #383838;
  color: #fff;
}

.logs-console {
  max-height: 190px;
  min-height: 82px;
  margin: 0;
  overflow: auto;
  padding: 10px;
  border: 1px solid #393939;
  border-radius: 8px;
  background: #181818;
  color: #9dadde;
  font-family: ui-monospace, "Cascadia Code", Consolas, monospace;
  font-size: 11px;
  line-height: 1.5;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  user-select: text;
}

.geek-footer {
  display: flex;
  justify-content: space-between;
  margin-top: auto;
  padding: 2px 8px 0;
}

.geek-footer button {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  min-height: 32px;
  padding: 0 8px;
  border: 0;
  border-radius: 7px;
  background: transparent;
  color: #7f7f7f;
  cursor: pointer;
  font-size: 12px;
}

.geek-footer button:hover {
  background: #303030;
  color: #bdbdbd;
}

.font-credit {
  color: #666;
  font-size: 10px;
  white-space: nowrap;
}

.spin {
  animation: spin 0.9s linear infinite;
}

@keyframes spin {
  to {
    transform: rotate(360deg);
  }
}

@media (max-height: 720px) {
  .settings-panel {
    max-height: calc(100vh - 32px);
  }

  .settings-entry {
    min-height: 56px;
  }

  .normal-body {
    padding-top: 14px;
  }
}

@media (max-width: 620px) {
  .settings-overlay {
    padding: 12px;
  }

  .settings-panel,
  .settings-panel.geek {
    max-height: calc(100vh - 24px);
  }

  .field-with-action {
    align-items: stretch;
    flex-direction: column;
  }

  .support-actions {
    flex-direction: column;
  }
}

@media (prefers-reduced-motion: reduce) {
  .spin {
    animation-duration: 0.01ms !important;
  }
}
</style>

<style>
:root[data-theme="light"] .settings-panel {
  border-color: #c5d1cb;
  background: #f8faf9;
  color: #1e2b28;
  box-shadow: 0 26px 68px rgb(35 52 47 / 24%);
}

:root[data-theme="light"] .settings-header,
:root[data-theme="light"] .geek-section,
:root[data-theme="light"] .settings-list {
  border-color: #d1dcd6;
  background: #eef3f0;
}

:root[data-theme="light"] .settings-entry,
:root[data-theme="light"] .geek-action-row,
:root[data-theme="light"] .geek-section-heading strong,
:root[data-theme="light"] .geek-section-heading h3 {
  color: #283a35;
}

:root[data-theme="light"] .settings-entry,
:root[data-theme="light"] .entry-detail,
:root[data-theme="light"] .geek-detail {
  border-color: #d3ddd8;
}

:root[data-theme="light"] .settings-entry:hover,
:root[data-theme="light"] .geek-action-row:hover {
  background: #dde6e2;
}

:root[data-theme="light"] .entry-detail,
:root[data-theme="light"] .geek-detail,
:root[data-theme="light"] .geek-form {
  background: #f8faf9;
}

:root[data-theme="light"] .entry-icon {
  background: #dce6e1;
  color: #355fb7;
}

:root[data-theme="light"] .appearance-switch {
  background: #d8e1dd;
}

:root[data-theme="light"] .text-input,
:root[data-theme="light"] .secret-input,
:root[data-theme="light"] .support-id-row code,
:root[data-theme="light"] .logs-console,
:root[data-theme="light"] .login-detail pre {
  border-color: #c6d3cc;
  background: #fff;
  color: #243531;
}

:root[data-theme="light"] .secret-input input {
  color: #243531;
}

:root[data-theme="light"] .field-label,
:root[data-theme="light"] .selected-file,
:root[data-theme="light"] .support-id-row,
:root[data-theme="light"] .geek-action-row small,
:root[data-theme="light"] .logs-toolbar {
  color: #64756f;
}

:root[data-theme="light"] .secondary-button {
  border-color: #c0cec7;
  background: #edf2ef;
  color: #344842;
}

:root[data-theme="light"] .geek-entry,
:root[data-theme="light"] .geek-footer button {
  color: #71827d;
}

:root[data-theme="light"] .font-credit {
  color: #7b8b86;
}
</style>
