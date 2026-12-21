const HOST_NAME = "io.zenctl.host";
const DEFAULT_MODEL = "gemini-helium-medium";
const DEFAULT_MODE = "auto";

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

const state = {
  hostConnected: false,
  hostError: null,
  zenctlVersion: null,
  agyAvailable: null,
  agyVersion: null,
  marionetteReachable: false,
  zenStatus: null,
  workspaces: [],
  models: FALLBACK_MODELS.slice(),
  defaultModel: DEFAULT_MODEL,
  defaultMode: DEFAULT_MODE,
  model: DEFAULT_MODEL,
  mode: DEFAULT_MODE,
  includeTabContext: true,
  conversationId: null,
  messages: [],
  isRunning: false,
  activeRunId: null,
};

let port = null;
let runCounter = 0;

function publicState() {
  return {
    hostConnected: state.hostConnected,
    hostError: state.hostError,
    zenctlVersion: state.zenctlVersion,
    agyAvailable: state.agyAvailable,
    agyVersion: state.agyVersion,
    marionetteReachable: state.marionetteReachable,
    zenStatus: state.zenStatus,
    workspaces: state.workspaces,
    models: state.models,
    defaultModel: state.defaultModel,
    defaultMode: state.defaultMode,
    model: state.model,
    mode: state.mode,
    includeTabContext: state.includeTabContext,
    conversationId: state.conversationId,
    messages: state.messages,
    isRunning: state.isRunning,
    activeRunId: state.activeRunId,
  };
}

function broadcast() {
  browser.runtime.sendMessage({ type: "state_update", state: publicState() }).catch(() => {
    // No popup/sidebar currently open.
  });
}

async function loadPrefs() {
  const keys = ["defaultModel", "defaultMode", "model", "mode", "includeTabContext"];
  let saved = {};
  try {
    if (browser.storage.sync) {
      saved = (await browser.storage.sync.get(keys)) || {};
    }
  } catch (_) {}
  try {
    const localSaved = (await browser.storage.local.get(keys)) || {};
    for (const key of keys) {
      if (saved[key] === undefined && localSaved[key] !== undefined) {
        saved[key] = localSaved[key];
      }
    }
  } catch (_) {}

  const storedDefaultModel =
    typeof saved.defaultModel === "string" && saved.defaultModel.trim()
      ? saved.defaultModel
      : typeof saved.model === "string" && saved.model.trim()
        ? saved.model
        : null;
  if (storedDefaultModel) {
    state.defaultModel = storedDefaultModel;
    state.model = storedDefaultModel;
  }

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
}

async function savePrefs() {
  const prefs = {
    defaultModel: state.defaultModel,
    defaultMode: state.defaultMode,
    includeTabContext: state.includeTabContext,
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

if (browser.storage && browser.storage.onChanged) {
  browser.storage.onChanged.addListener((changes, areaName) => {
    if (areaName !== "sync") return;
    let updated = false;
    if (
      changes.defaultModel &&
      typeof changes.defaultModel.newValue === "string" &&
      changes.defaultModel.newValue.trim()
    ) {
      const prevDefault = state.defaultModel;
      state.defaultModel = changes.defaultModel.newValue;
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
      const err = (p && p.error && p.error.message) ||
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
}

function handleHostMessage(msg) {
  if (!msg || typeof msg !== "object") return;
  switch (msg.type) {
    case "pong":
      state.hostConnected = true;
      state.hostError = null;
      state.zenctlVersion = msg.zenctlVersion || null;
      state.agyAvailable = Boolean(msg.agyAvailable);
      state.agyVersion = msg.agyVersion || null;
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

    case "models":
      if (Array.isArray(msg.models) && msg.models.length > 0) {
        state.models = msg.models;
        if (!state.models.some((m) => m.id === state.defaultModel)) {
          state.defaultModel = msg.defaultModel || state.models[0].id;
        }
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
      } else if (msg.error) {
        state.hostError = msg.error;
      }
      broadcast();
      break;

    case "run_start": {
      if (msg.conversationId) {
        state.conversationId = msg.conversationId;
      }
      const assistant = findAssistantMsg(msg.id);
      if (assistant) {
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
      } else {
        state.hostError = msg.message || "Unknown error";
      }
      broadcast();
      break;
    }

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
      } catch (_) {
        // Ignore pages where script injection is disallowed.
      }
    }
    return ctx;
  } catch (_) {
    return null;
  }
}

async function handleSendPrompt(rawPrompt) {
  const prompt = String(rawPrompt || "").trim();
  if (!prompt || state.isRunning) return { ok: false };

  const runId = `run-${Date.now()}-${++runCounter}`;
  const context = state.includeTabContext ? await captureActiveTabContext() : null;

  state.messages.push({
    role: "user",
    text: prompt,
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
    prompt,
    model: state.model,
    mode: state.mode,
    conversationId: state.conversationId,
    context,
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
      return Promise.resolve({ ok: true });

    case "refresh_models":
      sendHost({ type: "list_models", id: `models-${Date.now()}` });
      return Promise.resolve({ ok: true });

    case "set_model_session":
      if (typeof msg.model === "string" && msg.model.trim()) state.model = msg.model;
      if (typeof msg.mode === "string" && ["auto", "accept-edits", "plan"].includes(msg.mode)) {
        state.mode = msg.mode;
      }
      broadcast();
      return Promise.resolve(publicState());

    case "set_default_model":
      state.defaultModel =
        typeof msg.model === "string" && msg.model.trim() ? msg.model : state.model;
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
      if (typeof msg.model === "string" && msg.model.trim()) {
        state.model = msg.model;
      }
      if (typeof msg.mode === "string" && ["auto", "accept-edits", "plan"].includes(msg.mode)) {
        state.mode = msg.mode;
      }
      if (typeof msg.includeTabContext === "boolean") {
        state.includeTabContext = msg.includeTabContext;
      }
      savePrefs();
      broadcast();
      return Promise.resolve(publicState());

    case "send_prompt":
      return handleSendPrompt(msg.prompt);

    case "cancel_run":
      if (state.activeRunId) {
        sendHost({ type: "cancel", id: state.activeRunId });
      }
      return Promise.resolve({ ok: true });

    case "new_chat":
      if (state.isRunning && state.activeRunId) {
        sendHost({ type: "cancel", id: state.activeRunId });
      }
      state.messages = [];
      state.conversationId = null;
      state.model = state.defaultModel;
      state.mode = state.defaultMode;
      state.isRunning = false;
      state.activeRunId = null;
      state.hostError = null;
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

    default:
      return false;
  }
});

loadPrefs().then(() => {
  ensurePort();
});
