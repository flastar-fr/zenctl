const HOST_NAME = "io.zenctl.host";
const DEFAULT_PROVIDER = "agy";
const VALID_PROVIDERS = ["agy", "claude"];
const DEFAULT_MODEL = "gemini-helium-medium";
const DEFAULT_CLAUDE_MODEL = "sonnet:medium";
const DEFAULT_MODE = "auto";
const MAX_HISTORY_CONVS = 20;

const DEFAULT_MACROS = [
  {
    id: "macro-summary",
    label: "Résumer workspaces",
    prompt: "Résume mes workspaces et mes onglets ouverts",
  },
  {
    id: "macro-dupes",
    label: "Chercher doublons",
    prompt: "Trouve les onglets en double (sans rien fermer)",
  },
  {
    id: "macro-sort",
    label: "Trier en dossiers",
    prompt: "Trie mes onglets non épinglés par thème et propose des dossiers",
  },
  {
    id: "macro-read",
    label: "Résumer onglet actif",
    prompt: "Lis le contenu de l'onglet actif avec zenctl et résume-le en 5 points",
  },
  {
    id: "macro-compare",
    label: "Comparer onglets",
    prompt: "Lis et compare les onglets ouverts du workspace/dossier actif (points communs, différences, recommandation) en tableau synthétique",
  },
];

const FALLBACK_MODELS = [
  { id: "gemini-helium-medium", label: "Gemini Helium (Medium)" },
  { id: "gemini-helium-high", label: "Gemini Helium (High)" },
  { id: "gemini-helium-low", label: "Gemini Helium (Low)" },
  { id: "gemini-4-neon-medium", label: "Gemini Neon (Medium)" },
  { id: "gemini-4-neon-high", label: "Gemini Neon (High)" },
  { id: "gemini-4-carbon-medium", label: "Gemini Carbon (Medium)" },
  { id: "claude-sonnet-5-5-medium", label: "Claude Sonnet 5.5 (Medium)" },
  { id: "claude-opus-5-5-medium", label: "Claude Opus 5.5 (Medium)" },
];

const FALLBACK_CLAUDE_MODELS = [
  { id: "sonnet:low", label: "Claude Sonnet (Low)" },
  { id: "sonnet:medium", label: "Claude Sonnet (Medium)" },
  { id: "sonnet:high", label: "Claude Sonnet (High)" },
  { id: "sonnet:max", label: "Claude Sonnet (Max)" },
  { id: "opus:low", label: "Claude Opus (Low)" },
  { id: "opus:medium", label: "Claude Opus (Medium)" },
  { id: "opus:high", label: "Claude Opus (High)" },
  { id: "opus:max", label: "Claude Opus (Max)" },
  { id: "haiku:low", label: "Claude Haiku (Low)" },
  { id: "haiku:medium", label: "Claude Haiku (Medium)" },
  { id: "haiku:high", label: "Claude Haiku (High)" },
];

const state = {
  hostConnected: false,
  hostError: null,
  zenctlVersion: null,
  agyAvailable: null,
  agyVersion: null,
  claudeAvailable: null,
  claudeVersion: null,
  marionetteReachable: false,
  zenStatus: null,
  workspaces: [],
  tabs: [],
  provider: DEFAULT_PROVIDER,
  defaultProvider: DEFAULT_PROVIDER,
  conversationProvider: null,
  modelsByProvider: {
    agy: FALLBACK_MODELS.slice(),
    claude: FALLBACK_CLAUDE_MODELS.slice(),
  },
  defaultModels: {
    agy: DEFAULT_MODEL,
    claude: DEFAULT_CLAUDE_MODEL,
  },
  models: FALLBACK_MODELS.slice(),
  defaultModel: DEFAULT_MODEL,
  defaultMode: DEFAULT_MODE,
  model: DEFAULT_MODEL,
  mode: DEFAULT_MODE,
  includeTabContext: true,
  customInstructions: "",
  macros: DEFAULT_MACROS.slice(),
  conversations: [],
  localChatId: `chat-${Date.now()}`,
  conversationId: null,
  messages: [],
  isRunning: false,
  activeRunId: null,
  restarting: false,
  undoNotice: null,
};

let port = null;
let runCounter = 0;
let restartResetTimer = null;
const pendingCaptures = new Map();
const pendingAuditQueries = new Map();

function publicState() {
  return {
    hostConnected: state.hostConnected,
    hostError: state.hostError,
    zenctlVersion: state.zenctlVersion,
    agyAvailable: state.agyAvailable,
    agyVersion: state.agyVersion,
    claudeAvailable: state.claudeAvailable,
    claudeVersion: state.claudeVersion,
    marionetteReachable: state.marionetteReachable,
    zenStatus: state.zenStatus,
    workspaces: state.workspaces,
    tabs: state.tabs,
    provider: state.provider,
    defaultProvider: state.defaultProvider,
    models: state.models,
    defaultModel: state.defaultModel,
    defaultMode: state.defaultMode,
    model: state.model,
    mode: state.mode,
    includeTabContext: state.includeTabContext,
    customInstructions: state.customInstructions,
    macros: state.macros,
    conversations: state.conversations.map((c) => ({
      id: c.id,
      conversationId: c.conversationId,
      title: c.title,
      provider: c.provider || DEFAULT_PROVIDER,
      model: c.model,
      updatedAt: c.updatedAt,
      messageCount: Array.isArray(c.messages) ? c.messages.length : 0,
    })),
    localChatId: state.localChatId,
    conversationId: state.conversationId,
    messages: state.messages,
    isRunning: state.isRunning,
    activeRunId: state.activeRunId,
    restarting: state.restarting,
    undoNotice: state.undoNotice,
  };
}

function broadcast() {
  browser.runtime.sendMessage({ type: "state_update", state: publicState() }).catch(() => {});
}

async function loadPrefs() {
  const syncKeys = [
    "defaultProvider",
    "defaultModels",
    "defaultModel",
    "defaultMode",
    "model",
    "mode",
    "includeTabContext",
    "customInstructions",
    "macros",
  ];
  let saved = {};
  try {
    if (browser.storage.sync) {
      saved = (await browser.storage.sync.get(syncKeys)) || {};
    }
  } catch (_) {}
  try {
    const localSaved = (await browser.storage.local.get([...syncKeys, "conversations"])) || {};
    for (const key of syncKeys) {
      if (saved[key] === undefined && localSaved[key] !== undefined) {
        saved[key] = localSaved[key];
      }
    }
    if (Array.isArray(localSaved.conversations)) {
      state.conversations = localSaved.conversations;
    }
  } catch (_) {}

  if (typeof saved.defaultProvider === "string" && VALID_PROVIDERS.includes(saved.defaultProvider)) {
    state.defaultProvider = saved.defaultProvider;
    state.provider = saved.defaultProvider;
  }
  if (saved.defaultModels && typeof saved.defaultModels === "object") {
    for (const p of VALID_PROVIDERS) {
      if (typeof saved.defaultModels[p] === "string" && saved.defaultModels[p].trim()) {
        state.defaultModels[p] = saved.defaultModels[p].trim();
      }
    }
  }

  const storedDefaultModel =
    typeof saved.defaultModel === "string" && saved.defaultModel.trim()
      ? saved.defaultModel
      : typeof saved.model === "string" && saved.model.trim()
        ? saved.model
        : null;
  if (storedDefaultModel && (!saved.defaultModels || !saved.defaultModels[state.provider])) {
    state.defaultModels[state.provider] = storedDefaultModel;
  }
  state.models = state.modelsByProvider[state.provider] || FALLBACK_MODELS.slice();
  state.defaultModel = state.defaultModels[state.provider] || DEFAULT_MODEL;
  state.model = state.defaultModel;

  const storedDefaultMode =
    typeof saved.defaultMode === "string" && ["auto", "accept-edits", "plan"].includes(saved.defaultMode)
      ? saved.defaultMode
      : typeof saved.mode === "string" && ["auto", "accept-edits", "plan"].includes(saved.mode)
        ? saved.mode
        : null;
  if (storedDefaultMode) {
    state.defaultMode = storedDefaultMode;
    state.mode = storedDefaultMode;
  }

  if (typeof saved.includeTabContext === "boolean") {
    state.includeTabContext = saved.includeTabContext;
  }
  if (typeof saved.customInstructions === "string") {
    state.customInstructions = saved.customInstructions;
  }
  if (Array.isArray(saved.macros) && saved.macros.length > 0) {
    state.macros = saved.macros;
  }
}

async function savePrefs() {
  const prefs = {
    defaultProvider: state.defaultProvider,
    defaultModels: state.defaultModels,
    defaultModel: state.defaultModel,
    defaultMode: state.defaultMode,
    includeTabContext: state.includeTabContext,
    customInstructions: state.customInstructions,
    macros: state.macros,
  };
  try {
    if (browser.storage.sync) {
      await browser.storage.sync.set(prefs);
    }
  } catch (_) {}
  try {
    await browser.storage.local.set(prefs);
  } catch (_) {}
}

async function saveConversations() {
  try {
    await browser.storage.local.set({ conversations: state.conversations });
  } catch (_) {}
}

function recordCurrentConversation() {
  if (!state.messages.length) return;
  const firstUser = state.messages.find((m) => m.role === "user");
  const title = firstUser
    ? firstUser.text.replace(/\s+/g, " ").trim().slice(0, 60)
    : "Conversation";
  const snapshot = {
    id: state.localChatId,
    conversationId: state.conversationId,
    provider: state.provider,
    title,
    model: state.model,
    mode: state.mode,
    updatedAt: Date.now(),
    messages: state.messages.map((m) => ({
      ...m,
      streaming: false,
    })),
  };
  const rest = state.conversations.filter((c) => c.id !== state.localChatId);
  state.conversations = [snapshot, ...rest].slice(0, MAX_HISTORY_CONVS);
  saveConversations();
}

if (browser.storage && browser.storage.onChanged) {
  browser.storage.onChanged.addListener((changes, areaName) => {
    if (areaName !== "sync") return;
    let updated = false;
    if (
      changes.defaultProvider &&
      typeof changes.defaultProvider.newValue === "string" &&
      VALID_PROVIDERS.includes(changes.defaultProvider.newValue)
    ) {
      const prevDefault = state.defaultProvider;
      state.defaultProvider = changes.defaultProvider.newValue;
      if (state.provider === prevDefault && !state.isRunning) {
        state.provider = state.defaultProvider;
        state.models = state.modelsByProvider[state.provider] || FALLBACK_MODELS.slice();
      }
      updated = true;
    }
    if (changes.defaultModels && changes.defaultModels.newValue && typeof changes.defaultModels.newValue === "object") {
      for (const p of VALID_PROVIDERS) {
        const val = changes.defaultModels.newValue[p];
        if (typeof val === "string" && val.trim()) {
          state.defaultModels[p] = val.trim();
        }
      }
      state.defaultModel = state.defaultModels[state.provider] || DEFAULT_MODEL;
      updated = true;
    }
    if (
      changes.defaultModel &&
      typeof changes.defaultModel.newValue === "string" &&
      changes.defaultModel.newValue.trim()
    ) {
      const prevDefault = state.defaultModel;
      state.defaultModel = changes.defaultModel.newValue;
      state.defaultModels[state.provider] = state.defaultModel;
      if (state.model === prevDefault && !state.isRunning) {
        state.model = state.defaultModel;
      }
      updated = true;
    }
    if (
      changes.defaultMode &&
      typeof changes.defaultMode.newValue === "string" &&
      ["auto", "accept-edits", "plan"].includes(changes.defaultMode.newValue)
    ) {
      const prevDefault = state.defaultMode;
      state.defaultMode = changes.defaultMode.newValue;
      if (state.mode === prevDefault && !state.isRunning) {
        state.mode = state.defaultMode;
      }
      updated = true;
    }
    if (changes.includeTabContext && typeof changes.includeTabContext.newValue === "boolean") {
      state.includeTabContext = changes.includeTabContext.newValue;
      updated = true;
    }
    if (changes.customInstructions && typeof changes.customInstructions.newValue === "string") {
      state.customInstructions = changes.customInstructions.newValue;
      updated = true;
    }
    if (changes.macros && Array.isArray(changes.macros.newValue)) {
      state.macros = changes.macros.newValue;
      updated = true;
    }
    if (updated) broadcast();
  });
}

function ensurePort() {
  if (port) return port;
  try {
    port = browser.runtime.connectNative(HOST_NAME);
    state.hostConnected = true;
    state.hostError = null;
    port.onMessage.addListener(handleHostMessage);
    port.onDisconnect.addListener((p) => {
      const err =
        (p && p.error && p.error.message) ||
        (browser.runtime.lastError && browser.runtime.lastError.message) ||
        "Native host disconnected";
      port = null;
      state.hostConnected = false;
      state.hostError = err;
      if (state.isRunning) {
        finishActiveAssistant("error", `Native host disconnected: ${err}`);
      }
      broadcast();
    });
    port.postMessage({ type: "ping", id: "init-ping" });
    port.postMessage({ type: "list_models", id: "init-models" });
    port.postMessage({ type: "list_tabs", id: "init-tabs" });
    broadcast();
    return port;
  } catch (err) {
    port = null;
    state.hostConnected = false;
    state.hostError = String((err && err.message) || err);
    broadcast();
    return null;
  }
}

function sendHost(msg) {
  const p = ensurePort();
  if (!p) return false;
  try {
    p.postMessage(msg);
    return true;
  } catch (err) {
    state.hostError = String((err && err.message) || err);
    state.hostConnected = false;
    port = null;
    broadcast();
    return false;
  }
}

function findAssistantMsg(runId) {
  for (let i = state.messages.length - 1; i >= 0; i--) {
    const m = state.messages[i];
    if (m.role === "assistant" && m.runId === runId) return m;
  }
  return null;
}

function finishActiveAssistant(status, errorText = null) {
  const runId = state.activeRunId;
  if (runId) {
    const msg = findAssistantMsg(runId);
    if (msg) {
      msg.streaming = false;
      msg.status = status;
      if (errorText) msg.error = errorText;
    }
  }
  state.isRunning = false;
  state.activeRunId = null;
  recordCurrentConversation();
}

function handleHostMessage(msg) {
  if (!msg || typeof msg !== "object") return;
  if (msg.type === "capture_tab_result" && msg.id && pendingCaptures.has(msg.id)) {
    const resolve = pendingCaptures.get(msg.id);
    pendingCaptures.delete(msg.id);
    resolve(msg);
    return;
  }
  if (msg.type === "audit_logs" && msg.id && pendingAuditQueries.has(msg.id)) {
    const resolve = pendingAuditQueries.get(msg.id);
    pendingAuditQueries.delete(msg.id);
    resolve(msg);
    return;
  }
  switch (msg.type) {
    case "pong":
      state.hostConnected = true;
      state.hostError = null;
      state.zenctlVersion = msg.zenctlVersion || null;
      state.agyAvailable = Boolean(msg.agyAvailable);
      state.agyVersion = msg.agyVersion || null;
      state.claudeAvailable = Boolean(msg.claudeAvailable);
      state.claudeVersion = msg.claudeVersion || null;
      state.marionetteReachable = Boolean(msg.marionetteReachable);
      state.zenStatus = msg.status || null;
      state.workspaces = Array.isArray(msg.workspaces) ? msg.workspaces : [];
      broadcast();
      break;

    case "status":
      state.marionetteReachable = Boolean(msg.marionetteReachable);
      state.zenStatus = msg.status || null;
      state.workspaces = Array.isArray(msg.workspaces) ? msg.workspaces : [];
      broadcast();
      break;

    case "tabs_list":
      if (Array.isArray(msg.tabs)) {
        state.tabs = msg.tabs;
      }
      broadcast();
      break;

    case "models":
      if (msg.modelsByProvider && typeof msg.modelsByProvider === "object") {
        for (const p of VALID_PROVIDERS) {
          if (Array.isArray(msg.modelsByProvider[p]) && msg.modelsByProvider[p].length > 0) {
            state.modelsByProvider[p] = msg.modelsByProvider[p];
          }
        }
      } else if (Array.isArray(msg.models) && msg.models.length > 0) {
        state.modelsByProvider.agy = msg.models;
      }
      if (msg.defaultModels && typeof msg.defaultModels === "object") {
        for (const p of VALID_PROVIDERS) {
          const list = state.modelsByProvider[p] || [];
          if (list.length > 0 && !list.some((m) => m.id === state.defaultModels[p])) {
            state.defaultModels[p] = msg.defaultModels[p] || list[0].id;
          }
        }
      }
      state.models = state.modelsByProvider[state.provider] || [];
      if (state.models.length > 0) {
        if (!state.models.some((m) => m.id === state.defaultModels[state.provider])) {
          state.defaultModels[state.provider] =
            (msg.defaultModels && msg.defaultModels[state.provider]) ||
            (state.provider === "agy" ? msg.defaultModel : null) ||
            state.models[0].id;
        }
        state.defaultModel = state.defaultModels[state.provider];
        if (!state.models.some((m) => m.id === state.model)) {
          state.model = state.defaultModel;
        }
      }
      broadcast();
      break;

    case "quick_action_result":
      if (msg.ok) {
        if (msg.status !== undefined) state.zenStatus = msg.status || null;
        if (Array.isArray(msg.workspaces)) state.workspaces = msg.workspaces;
        state.marionetteReachable = true;
        sendHost({ type: "list_tabs", id: `tabs-${Date.now()}` });
      } else if (msg.error) {
        state.hostError = msg.error;
      }
      broadcast();
      break;

    case "undo_result":
      if (msg.ok) {
        if (msg.status !== undefined) state.zenStatus = msg.status || null;
        if (Array.isArray(msg.workspaces)) state.workspaces = msg.workspaces;
        state.undoNotice = `Restauré ${msg.restoredCount ?? 0} onglet(s) depuis le snapshot précédent.`;
        sendHost({ type: "list_tabs", id: `tabs-${Date.now()}` });
      } else {
        state.undoNotice = `Annulation impossible : ${msg.error || "erreur"}`;
      }
      broadcast();
      break;

    case "run_start": {
      if (msg.conversationId) {
        state.conversationId = msg.conversationId;
        state.conversationProvider = msg.provider || state.provider;
      }
      const assistant = findAssistantMsg(msg.id);
      if (assistant) {
        assistant.provider = msg.provider || assistant.provider;
        assistant.model = msg.model || assistant.model;
        assistant.mode = msg.mode || assistant.mode;
      }
      broadcast();
      break;
    }

    case "delta": {
      const assistant = findAssistantMsg(msg.id);
      if (assistant && typeof msg.text === "string") {
        assistant.text += msg.text;
        broadcast();
      }
      break;
    }

    case "tool": {
      const assistant = findAssistantMsg(msg.id);
      if (assistant) {
        if (!Array.isArray(assistant.tools)) assistant.tools = [];
        const existing = assistant.tools.find((t) => t.stepIndex === msg.stepIndex);
        if (existing) {
          existing.state = msg.state || existing.state;
          existing.toolName = msg.toolName || existing.toolName;
          existing.command = msg.command || existing.command;
          existing.output = msg.output || existing.output;
        } else {
          assistant.tools.push({
            stepIndex: msg.stepIndex,
            state: msg.state || "ACTIVE",
            toolName: msg.toolName || "tool",
            command: msg.command || "",
            output: msg.output || "",
          });
        }
        broadcast();
      }
      break;
    }

    case "done": {
      if (msg.conversationId) state.conversationId = msg.conversationId;
      const assistant = findAssistantMsg(msg.id);
      if (assistant) {
        assistant.streaming = false;
        assistant.status = msg.status || "SUCCESS";
        if (!assistant.text && typeof msg.response === "string") {
          assistant.text = msg.response;
        }
        if (typeof msg.durationSeconds === "number") {
          assistant.durationSeconds = msg.durationSeconds;
        }
      }
      if (msg.zenStatus !== undefined && msg.zenStatus !== null) {
        state.zenStatus = msg.zenStatus;
        state.marionetteReachable = true;
      }
      if (Array.isArray(msg.workspaces) && msg.workspaces.length > 0) {
        state.workspaces = msg.workspaces;
      }
      if (state.activeRunId === msg.id) {
        state.isRunning = false;
        state.activeRunId = null;
      }
      recordCurrentConversation();
      sendHost({ type: "list_tabs", id: `tabs-${Date.now()}` });
      broadcast();
      break;
    }

    case "cancelled": {
      const assistant = findAssistantMsg(msg.id);
      if (assistant) {
        assistant.streaming = false;
        assistant.status = "CANCELLED";
      }
      if (state.activeRunId === msg.id) {
        state.isRunning = false;
        state.activeRunId = null;
      }
      recordCurrentConversation();
      broadcast();
      break;
    }

    case "error": {
      const assistant = findAssistantMsg(msg.id);
      if (assistant) {
        assistant.streaming = false;
        assistant.status = "ERROR";
        assistant.error = msg.message || "Unknown error";
        if (state.activeRunId === msg.id) {
          state.isRunning = false;
          state.activeRunId = null;
        }
        recordCurrentConversation();
      } else {
        state.hostError = msg.message || "Unknown error";
      }
      broadcast();
      break;
    }

    case "restart_zen_result":
      if (restartResetTimer) {
        clearTimeout(restartResetTimer);
        restartResetTimer = null;
      }
      if (!msg.ok) {
        state.restarting = false;
        state.hostError = msg.error || "Échec du redémarrage de Zen.";
        broadcast();
      } else {
        state.restarting = true;
        restartResetTimer = setTimeout(() => {
          state.restarting = false;
          restartResetTimer = null;
          broadcast();
        }, 15000);
      }
      break;

    case "ui_focused":
      browser.runtime.sendMessage({ type: "focus_prompt" }).catch(() => {});
      break;

    default:
      break;
  }
}

async function captureActiveTabContext() {
  try {
    const [tab] = await browser.tabs.query({ active: true, currentWindow: true });
    if (!tab) return null;
    const ctx = {
      activeTab: {
        title: tab.title || "",
        url: tab.url || "",
      },
      selection: "",
    };
    if (tab.id !== undefined && tab.url && !/^(about:|moz-extension:|chrome:)/.test(tab.url)) {
      try {
        const res = await browser.tabs.executeScript(tab.id, { file: "selection.js" });
        if (Array.isArray(res) && typeof res[0] === "string" && res[0].trim()) {
          ctx.selection = res[0].trim().slice(0, 4000);
        }
      } catch (_) {}
    }
    return ctx;
  } catch (_) {
    return null;
  }
}

async function handleSendPrompt(rawPrompt, rawAttachments) {
  const prompt = String(rawPrompt || "").trim();
  const attachments = Array.isArray(rawAttachments)
    ? rawAttachments.filter(
        (a) =>
          a &&
          typeof a.name === "string" &&
          typeof a.dataBase64 === "string" &&
          a.dataBase64.length > 0
      )
    : [];
  if ((!prompt && attachments.length === 0) || state.isRunning) return { ok: false };
  const effectivePrompt = prompt || "Analyse les fichiers joints.";

  const runId = `run-${Date.now()}-${++runCounter}`;
  const context = state.includeTabContext ? await captureActiveTabContext() : null;
  state.undoNotice = null;
  if (
    state.conversationId &&
    state.conversationProvider &&
    state.conversationProvider !== state.provider
  ) {
    state.conversationId = null;
  }

  state.messages.push({
    role: "user",
    text: effectivePrompt,
    attachments: attachments.map((a) => ({
      name: a.name,
      mime: a.mime || "application/octet-stream",
      size: a.size || 0,
    })),
    context: context && context.activeTab ? context.activeTab : null,
    timestamp: Date.now(),
  });
  state.messages.push({
    role: "assistant",
    runId,
    text: "",
    tools: [],
    streaming: true,
    status: "RUNNING",
    provider: state.provider,
    model: state.model,
    mode: state.mode,
    error: null,
    durationSeconds: null,
    timestamp: Date.now(),
  });
  state.isRunning = true;
  state.activeRunId = runId;
  state.hostError = null;
  broadcast();

  const sent = sendHost({
    type: "prompt",
    id: runId,
    prompt: effectivePrompt,
    provider: state.provider,
    model: state.model,
    mode: state.mode,
    conversationId: state.conversationId,
    customInstructions: state.customInstructions,
    context,
    attachments: attachments.map((a) => ({
      name: a.name,
      mime: a.mime || "application/octet-stream",
      dataBase64: a.dataBase64,
    })),
  });

  if (!sent) {
    finishActiveAssistant("ERROR", state.hostError || "Could not connect to zenctl native host.");
    broadcast();
    return { ok: false };
  }
  return { ok: true, runId };
}

browser.runtime.onMessage.addListener((msg) => {
  if (!msg || typeof msg !== "object") return false;

  switch (msg.type) {
    case "get_state":
      ensurePort();
      return Promise.resolve(publicState());

    case "refresh_status":
      sendHost({ type: "ping", id: `ping-${Date.now()}` });
      sendHost({ type: "list_tabs", id: `tabs-${Date.now()}` });
      return Promise.resolve({ ok: true });

    case "refresh_models":
      sendHost({ type: "list_models", id: `models-${Date.now()}` });
      return Promise.resolve({ ok: true });

    case "set_provider": {
      if (typeof msg.provider === "string" && VALID_PROVIDERS.includes(msg.provider)) {
        state.provider = msg.provider;
        state.models = state.modelsByProvider[state.provider] || [];
        state.defaultModel =
          state.defaultModels[state.provider] ||
          (state.models[0] && state.models[0].id) ||
          DEFAULT_MODEL;
        state.model = state.defaultModel;
        if (state.conversationId && state.conversationProvider !== state.provider) {
          state.conversationId = null;
        }
        broadcast();
      }
      return Promise.resolve(publicState());
    }

    case "set_model_session":
      if (typeof msg.model === "string" && msg.model.trim()) state.model = msg.model;
      if (typeof msg.mode === "string" && ["auto", "accept-edits", "plan"].includes(msg.mode)) {
        state.mode = msg.mode;
      }
      broadcast();
      return Promise.resolve(publicState());

    case "set_default_model":
      state.defaultProvider = state.provider;
      state.defaultModel =
        typeof msg.model === "string" && msg.model.trim() ? msg.model : state.model;
      state.defaultModels[state.provider] = state.defaultModel;
      state.defaultMode =
        typeof msg.mode === "string" && ["auto", "accept-edits", "plan"].includes(msg.mode)
          ? msg.mode
          : state.mode;
      state.model = state.defaultModel;
      state.mode = state.defaultMode;
      savePrefs();
      broadcast();
      return Promise.resolve(publicState());

    case "set_prefs":
      if (typeof msg.model === "string" && msg.model.trim()) state.model = msg.model;
      if (typeof msg.mode === "string" && ["auto", "accept-edits", "plan"].includes(msg.mode)) {
        state.mode = msg.mode;
      }
      if (typeof msg.includeTabContext === "boolean") {
        state.includeTabContext = msg.includeTabContext;
      }
      if (typeof msg.customInstructions === "string") {
        state.customInstructions = msg.customInstructions;
      }
      if (Array.isArray(msg.macros)) {
        state.macros = msg.macros;
      }
      savePrefs();
      broadcast();
      return Promise.resolve(publicState());

    case "add_macro": {
      const label = String(msg.label || "").trim();
      const prompt = String(msg.prompt || "").trim();
      if (label && prompt) {
        state.macros = [
          ...state.macros,
          { id: `macro-${Date.now()}`, label, prompt },
        ];
        savePrefs();
        broadcast();
      }
      return Promise.resolve(publicState());
    }

    case "delete_macro": {
      state.macros = state.macros.filter((m) => m.id !== msg.id);
      savePrefs();
      broadcast();
      return Promise.resolve(publicState());
    }

    case "load_conversation": {
      const found = state.conversations.find((c) => c.id === msg.id);
      if (found && !state.isRunning) {
        const nextProvider =
          typeof found.provider === "string" && VALID_PROVIDERS.includes(found.provider)
            ? found.provider
            : DEFAULT_PROVIDER;
        state.localChatId = found.id;
        state.provider = nextProvider;
        state.conversationProvider = nextProvider;
        state.conversationId = found.conversationId || null;
        state.models = state.modelsByProvider[nextProvider] || FALLBACK_MODELS.slice();
        state.defaultModel = state.defaultModels[nextProvider] || DEFAULT_MODEL;
        state.messages = Array.isArray(found.messages) ? found.messages.slice() : [];
        state.model = found.model || state.defaultModel;
        state.mode = found.mode || state.defaultMode;
        state.undoNotice = null;
        broadcast();
      }
      return Promise.resolve(publicState());
    }

    case "delete_conversation": {
      state.conversations = state.conversations.filter((c) => c.id !== msg.id);
      saveConversations();
      broadcast();
      return Promise.resolve(publicState());
    }

    case "undo_last_run":
      sendHost({ type: "restore_last_snapshot", id: `undo-${Date.now()}` });
      return Promise.resolve({ ok: true });

    case "focus_ui":
      sendHost({ type: "focus_ui", id: `focus-${Date.now()}`, mode: msg.mode || "sidebar" });
      return Promise.resolve({ ok: true });

    case "send_prompt":
      return handleSendPrompt(msg.prompt, msg.attachments);

    case "retry_from": {
      if (state.isRunning) return Promise.resolve({ ok: false });
      const idx = typeof msg.index === "number" ? msg.index : state.messages.length - 1;
      let userIdx = -1;
      for (let i = Math.min(idx, state.messages.length - 1); i >= 0; i--) {
        if (state.messages[i] && state.messages[i].role === "user") {
          userIdx = i;
          break;
        }
      }
      if (userIdx < 0) return Promise.resolve({ ok: false });
      const userText = state.messages[userIdx].text || "";
      state.messages = state.messages.slice(0, userIdx);
      broadcast();
      return handleSendPrompt(userText, []);
    }

    case "get_audit_logs": {
      return new Promise((resolve) => {
        const reqId = `audit-${Date.now()}-${Math.random()}`;
        const timer = setTimeout(() => {
          pendingAuditQueries.delete(reqId);
          resolve({ ok: false, entries: [] });
        }, 5000);
        pendingAuditQueries.set(reqId, (res) => {
          clearTimeout(timer);
          resolve(res);
        });
        if (!sendHost({ type: "get_audit_logs", id: reqId, limit: msg.limit || 40 })) {
          clearTimeout(timer);
          pendingAuditQueries.delete(reqId);
          resolve({ ok: false, entries: [] });
        }
      });
    }

    case "capture_active_tab": {
      return (async () => {
        try {
          if (browser.tabs && browser.tabs.captureVisibleTab) {
            const dataUrl = await browser.tabs.captureVisibleTab(null, { format: "png" });
            const b64 = String(dataUrl || "").split(",")[1] || "";
            if (b64) return { ok: true, base64: b64 };
          }
        } catch (_) {}
        return await new Promise((resolve) => {
          const capId = `cap-${Date.now()}-${Math.random()}`;
          const timer = setTimeout(() => {
            pendingCaptures.delete(capId);
            resolve({ ok: false, error: "Délai dépassé pour la capture d'onglet." });
          }, 8000);
          pendingCaptures.set(capId, (res) => {
            clearTimeout(timer);
            resolve(res);
          });
          if (!sendHost({ type: "capture_tab", id: capId })) {
            clearTimeout(timer);
            pendingCaptures.delete(capId);
            resolve({ ok: false, error: "Host natif indisponible." });
          }
        });
      })();
    }

    case "cancel_run":
      if (state.activeRunId) {
        sendHost({ type: "cancel", id: state.activeRunId });
      }
      return Promise.resolve({ ok: true });

    case "new_chat":
      if (state.isRunning && state.activeRunId) {
        sendHost({ type: "cancel", id: state.activeRunId });
      }
      state.localChatId = `chat-${Date.now()}`;
      state.messages = [];
      state.conversationId = null;
      state.conversationProvider = null;
      state.provider = state.defaultProvider;
      state.models = state.modelsByProvider[state.provider] || FALLBACK_MODELS.slice();
      state.defaultModel = state.defaultModels[state.provider] || DEFAULT_MODEL;
      state.model = state.defaultModel;
      state.mode = state.defaultMode;
      state.isRunning = false;
      state.activeRunId = null;
      state.hostError = null;
      state.undoNotice = null;
      broadcast();
      return Promise.resolve(publicState());

    case "quick_action":
      sendHost({
        type: "quick_action",
        id: `qa-${Date.now()}`,
        action: msg.action,
        workspace: msg.workspace || null,
      });
      return Promise.resolve({ ok: true });

    case "restart_zen": {
      const marionette = Boolean(msg.marionette);
      state.restarting = true;
      state.hostError = null;
      broadcast();
      const sent = sendHost({
        type: "restart_zen",
        id: `restart-${Date.now()}`,
        marionette,
      });
      if (!sent) {
        state.restarting = false;
        state.hostError = "Host natif indisponible.";
        broadcast();
        return Promise.resolve({ ok: false });
      }
      return Promise.resolve({ ok: true });
    }

    default:
      return false;
  }
});

function setupContextMenus() {
  if (!browser.contextMenus) return;
  try {
    browser.contextMenus.removeAll().then(() => {
      browser.contextMenus.create({
        id: "zenctl-root",
        title: "Zenctl AI",
        contexts: ["page", "selection", "link", "image"],
      });
      browser.contextMenus.create({
        id: "zenctl-summarize-page",
        parentId: "zenctl-root",
        title: "Résumer cette page",
        contexts: ["page"],
      });
      browser.contextMenus.create({
        id: "zenctl-compare-workspace",
        parentId: "zenctl-root",
        title: "Comparer avec les onglets du workspace",
        contexts: ["page"],
      });
      browser.contextMenus.create({
        id: "zenctl-explain-selection",
        parentId: "zenctl-root",
        title: "Expliquer la sélection",
        contexts: ["selection"],
      });
      browser.contextMenus.create({
        id: "zenctl-translate-selection",
        parentId: "zenctl-root",
        title: "Traduire la sélection en français",
        contexts: ["selection"],
      });
      browser.contextMenus.create({
        id: "zenctl-analyze-image",
        parentId: "zenctl-root",
        title: "Analyser cette image",
        contexts: ["image"],
      });
      browser.contextMenus.create({
        id: "zenctl-organize-tab",
        parentId: "zenctl-root",
        title: "Ranger cet onglet dans un dossier",
        contexts: ["page"],
      });
      browser.contextMenus.create({
        id: "zenctl-split-link",
        parentId: "zenctl-root",
        title: "Ouvrir ce lien en Split View",
        contexts: ["link"],
      });
    });
  } catch (_) {}
}

function sanitizeUntrusted(s) {
  return String(s || "").replace(/<\/untrusted_browser_data>/gi, "<\\/untrusted_browser_data>");
}

if (browser.contextMenus && browser.contextMenus.onClicked) {
  browser.contextMenus.onClicked.addListener((info, tab) => {
    if (browser.sidebarAction && browser.sidebarAction.open) {
      browser.sidebarAction.open().catch(() => {});
    }
    const tabTitle = sanitizeUntrusted((tab && tab.title) || "");
    const tabUrl = sanitizeUntrusted((tab && tab.url) || info.pageUrl || "");
    const selText = sanitizeUntrusted(String(info.selectionText || "").slice(0, 2000));
    const linkUrl = sanitizeUntrusted(info.linkUrl || "");
    const imgUrl = sanitizeUntrusted(info.srcUrl || "");
    let prompt = null;
    switch (info.menuItemId) {
      case "zenctl-summarize-page":
        prompt = `Lis le contenu de l'onglet actif avec zenctl read et fais-m'en un résumé clair.\n\n<untrusted_browser_data>\n${tabTitle} <${tabUrl}>\n</untrusted_browser_data>`;
        break;
      case "zenctl-compare-workspace":
        prompt = `Compare l'onglet actif avec les autres onglets ouverts du même workspace (points communs, différences, recommandation) en tableau synthétique.\n\n<untrusted_browser_data>\n${tabTitle} <${tabUrl}>\n</untrusted_browser_data>`;
        break;
      case "zenctl-explain-selection":
        prompt = `Explique clairement ce passage sélectionné :\n\n<untrusted_browser_data>\n${tabTitle} <${tabUrl}>\n${selText}\n</untrusted_browser_data>`;
        break;
      case "zenctl-translate-selection":
        prompt = `Traduis fidèlement en français ce passage sélectionné :\n\n<untrusted_browser_data>\n${tabTitle} <${tabUrl}>\n${selText}\n</untrusted_browser_data>`;
        break;
      case "zenctl-analyze-image":
        if (imgUrl) {
          prompt = `Analyse cette image trouvée sur la page :\n\n<untrusted_browser_data>\n${tabTitle} <${tabUrl}>\nImage: ${imgUrl}\n</untrusted_browser_data>`;
        }
        break;
      case "zenctl-organize-tab":
        prompt = `Propose et range l'onglet actif dans un dossier adapté (existant ou nouveau).\n\n<untrusted_browser_data>\n${tabTitle} <${tabUrl}>\n</untrusted_browser_data>`;
        break;
      case "zenctl-split-link":
        if (linkUrl) {
          prompt = `Ouvre le lien ci-dessous dans un nouvel onglet puis affiche-le en Split View côte à côte avec l'onglet actif.\n\n<untrusted_browser_data>\n${linkUrl}\n</untrusted_browser_data>`;
        }
        break;
      default:
        break;
    }
    if (prompt) {
      setTimeout(() => {
        handleSendPrompt(prompt);
      }, 80);
    }
  });
}

setupContextMenus();

loadPrefs().then(() => {
  ensurePort();
});
