const SUGGESTIONS = [
  "Résume mes workspaces et mes onglets ouverts",
  "Trouve les onglets en double (sans rien fermer)",
  "Trie mes onglets par thème et propose des dossiers",
  "Décharge tous les workspaces sauf l'actif",
];

const MODE_LABELS = {
  auto: "auto",
  "accept-edits": "accept-edits",
  plan: "plan",
};

const isPopup = document.body.classList.contains("mode-popup");

const els = {
  statusDot: document.getElementById("status-dot"),
  statusMeta: document.getElementById("status-meta"),
  openSidebarBtn: document.getElementById("open-sidebar-btn"),
  newChatBtn: document.getElementById("new-chat-btn"),
  settingsBtn: document.getElementById("settings-btn"),
  controlsBar: document.getElementById("controls-bar"),
  modelFamilySelect: document.getElementById("model-family-select"),
  modelEffortSelect: document.getElementById("model-effort-select"),
  setDefaultBtn: document.getElementById("set-default-btn"),
  modeSelect: document.getElementById("mode-select"),
  ctxCheckbox: document.getElementById("ctx-checkbox"),
  wsStrip: document.getElementById("ws-strip"),
  banner: document.getElementById("banner"),
  messages: document.getElementById("messages"),
  promptInput: document.getElementById("prompt-input"),
  sendBtn: document.getElementById("send-btn"),
  modelBadge: document.getElementById("model-badge"),
};

let currentState = null;

function clearNode(node) {
  while (node.firstChild) node.removeChild(node.firstChild);
}

function appendInlineMarkdown(parent, text) {
  // Supports inline `code`, **bold**, and *italic* safely via DOM nodes.
  const regex = /(`[^`]+`|\*\*[^*]+\*\*|\*[^*\n]+\*)/g;
  let lastIndex = 0;
  let match;
  while ((match = regex.exec(text)) !== null) {
    if (match.index > lastIndex) {
      parent.appendChild(document.createTextNode(text.slice(lastIndex, match.index)));
    }
    const token = match[0];
    if (token.startsWith("`") && token.endsWith("`")) {
      const code = document.createElement("code");
      code.textContent = token.slice(1, -1);
      parent.appendChild(code);
    } else if (token.startsWith("**") && token.endsWith("**")) {
      const strong = document.createElement("strong");
      strong.textContent = token.slice(2, -2);
      parent.appendChild(strong);
    } else if (token.startsWith("*") && token.endsWith("*")) {
      const em = document.createElement("em");
      em.textContent = token.slice(1, -1);
      parent.appendChild(em);
    }
    lastIndex = match.index + token.length;
  }
  if (lastIndex < text.length) {
    parent.appendChild(document.createTextNode(text.slice(lastIndex)));
  }
}

function renderMarkdownInto(container, markdown) {
  clearNode(container);
  const src = String(markdown || "");
  if (!src.trim()) return;

  const lines = src.replace(/\r\n/g, "\n").split("\n");
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];

    // Fenced code block
    if (line.trimStart().startsWith("```")) {
      const buf = [];
      i++;
      while (i < lines.length && !lines[i].trimStart().startsWith("```")) {
        buf.push(lines[i]);
        i++;
      }
      i++; // skip closing fence
      const pre = document.createElement("pre");
      const code = document.createElement("code");
      code.textContent = buf.join("\n");
      pre.appendChild(code);
      container.appendChild(pre);
      continue;
    }

    if (!line.trim()) {
      i++;
      continue;
    }

    // Headings
    const heading = line.match(/^(#{1,3})\s+(.*)$/);
    if (heading) {
      const h = document.createElement(`h${heading[1].length}`);
      appendInlineMarkdown(h, heading[2]);
      container.appendChild(h);
      i++;
      continue;
    }

    // Unordered list
    if (/^\s*[-*]\s+/.test(line)) {
      const ul = document.createElement("ul");
      while (i < lines.length && /^\s*[-*]\s+/.test(lines[i])) {
        const li = document.createElement("li");
        appendInlineMarkdown(li, lines[i].replace(/^\s*[-*]\s+/, ""));
        ul.appendChild(li);
        i++;
      }
      container.appendChild(ul);
      continue;
    }

    // Ordered list
    if (/^\s*\d+\.\s+/.test(line)) {
      const ol = document.createElement("ol");
      while (i < lines.length && /^\s*\d+\.\s+/.test(lines[i])) {
        const li = document.createElement("li");
        appendInlineMarkdown(li, lines[i].replace(/^\s*\d+\.\s+/, ""));
        ol.appendChild(li);
        i++;
      }
      container.appendChild(ol);
      continue;
    }

    // Paragraph
    const paraLines = [];
    while (
      i < lines.length &&
      lines[i].trim() &&
      !lines[i].trimStart().startsWith("```") &&
      !/^(#{1,3})\s+/.test(lines[i]) &&
      !/^\s*[-*]\s+/.test(lines[i]) &&
      !/^\s*\d+\.\s+/.test(lines[i])
    ) {
      paraLines.push(lines[i]);
      i++;
    }
    const p = document.createElement("p");
    appendInlineMarkdown(p, paraLines.join("\n"));
    container.appendChild(p);
  }
}

const EFFORT_ORDER = ["low", "medium", "high", "xhigh", "max"];
let groupedModels = [];

function formatFamilyLabel(rawFamily) {
  const trimmed = rawFamily.trim();
  const match = trimmed.match(/^(Gemini|Claude)\s+(.+)$/i);
  if (match) {
    return `${match[1]} · ${match[2]}`;
  }
  return trimmed;
}

function parseModelEntry(m) {
  const label = String(m.label || m.id || "").trim();
  const match = label.match(/^(.*?)\s*\(([^)]+)\)\s*$/);
  if (match) {
    const familyKey = match[1].trim();
    const effort = match[2].trim();
    return {
      id: m.id,
      rawLabel: label,
      familyKey,
      familyLabel: formatFamilyLabel(familyKey),
      effort,
    };
  }
  return {
    id: m.id,
    rawLabel: label,
    familyKey: label,
    familyLabel: formatFamilyLabel(label),
    effort: "",
  };
}

function effortSortRank(effort) {
  const idx = EFFORT_ORDER.indexOf(String(effort || "").toLowerCase());
  return idx >= 0 ? idx : 100;
}

function buildModelGroups(models) {
  const map = new Map();
  for (const m of models || []) {
    const entry = parseModelEntry(m);
    if (!map.has(entry.familyKey)) {
      map.set(entry.familyKey, {
        key: entry.familyKey,
        label: entry.familyLabel,
        variants: [],
      });
    }
    map.get(entry.familyKey).variants.push(entry);
  }
  const groups = [...map.values()];
  for (const g of groups) {
    g.variants.sort((a, b) => {
      const diff = effortSortRank(a.effort) - effortSortRank(b.effort);
      if (diff !== 0) return diff;
      return a.effort.localeCompare(b.effort);
    });
  }
  return groups;
}

function findModelMeta(modelId) {
  for (const g of groupedModels) {
    for (const v of g.variants) {
      if (v.id === modelId) return { group: g, variant: v };
    }
  }
  if (groupedModels.length && groupedModels[0].variants.length) {
    return { group: groupedModels[0], variant: groupedModels[0].variants[0] };
  }
  return null;
}

function renderModels(state) {
  const prevKeys = groupedModels.map((g) => g.key).join("|");
  groupedModels = buildModelGroups(state.models);
  const newKeys = groupedModels.map((g) => g.key).join("|");

  if (prevKeys !== newKeys || els.modelFamilySelect.options.length !== groupedModels.length) {
    clearNode(els.modelFamilySelect);
    for (const g of groupedModels) {
      const opt = document.createElement("option");
      opt.value = g.key;
      opt.textContent = g.label;
      els.modelFamilySelect.appendChild(opt);
    }
  }

  const active = findModelMeta(state.model);
  if (active) {
    els.modelFamilySelect.value = active.group.key;
    const variants = active.group.variants;
    const hasVariants = variants.length > 1 || (variants.length === 1 && variants[0].effort);
    if (hasVariants) {
      els.modelEffortSelect.classList.remove("hidden");
      clearNode(els.modelEffortSelect);
      for (const v of variants) {
        const opt = document.createElement("option");
        opt.value = v.id;
        opt.textContent = v.effort || v.rawLabel;
        els.modelEffortSelect.appendChild(opt);
      }
      els.modelEffortSelect.value = active.variant.id;
      els.modelEffortSelect.disabled = variants.length <= 1;
    } else {
      els.modelEffortSelect.classList.add("hidden");
    }
  }

  els.modeSelect.value = state.mode;
  els.ctxCheckbox.checked = Boolean(state.includeTabContext);

  const isDefault = state.model === state.defaultModel && state.mode === state.defaultMode;
  els.setDefaultBtn.textContent = isDefault ? "★" : "☆";
  els.setDefaultBtn.classList.toggle("is-default", isDefault);
  els.setDefaultBtn.title = isDefault
    ? "Modèle et mode par défaut actuels"
    : "Définir ce modèle et mode comme défaut (synchronisé)";

  const badgeModel = active
    ? active.variant.effort
      ? `${active.group.label} · ${active.variant.effort}`
      : active.group.label
    : state.model;
  els.modelBadge.textContent = `${badgeModel} · ${MODE_LABELS[state.mode] || state.mode}`;
}

function renderHeader(state) {
  els.statusDot.classList.remove("ok", "warn");
  if (state.hostConnected && state.marionetteReachable && state.agyAvailable !== false) {
    els.statusDot.classList.add("ok");
  } else if (state.hostConnected) {
    els.statusDot.classList.add("warn");
  }

  if (!state.hostConnected) {
    els.statusMeta.textContent = "Host déconnecté";
  } else if (!state.marionetteReachable) {
    els.statusMeta.textContent = "Marionette inactif";
  } else if (state.zenStatus) {
    const ws = state.zenStatus.activeWorkspace || "";
    const tabs = state.zenStatus.tabs ?? 0;
    const folders = state.zenStatus.folders ?? 0;
    els.statusMeta.textContent = `${ws} · ${tabs} onglets · ${folders} dossiers`;
  } else {
    els.statusMeta.textContent = "Connecté";
  }
}

function renderBanner(state) {
  let text = "";
  let isError = false;
  if (!state.hostConnected && state.hostError) {
    text = `Host natif indisponible : ${state.hostError}. Lance « zenctl init » dans un terminal.`;
    isError = true;
  } else if (state.agyAvailable === false) {
    text = "Binaire « agy » introuvable dans le PATH.";
    isError = true;
  } else if (state.hostConnected && !state.marionetteReachable) {
    text = "Zen n'expose pas Marionette sur 127.0.0.1:2828. Relance Zen après « zenctl init ».";
    isError = true;
  } else if (state.hostError) {
    text = state.hostError;
    isError = true;
  }

  if (text) {
    els.banner.textContent = text;
    els.banner.classList.remove("hidden");
    els.banner.classList.toggle("error", isError);
  } else {
    els.banner.classList.add("hidden");
  }
}

function renderWorkspaces(state) {
  const list = Array.isArray(state.workspaces) ? state.workspaces : [];
  if (list.length === 0) {
    els.wsStrip.classList.add("hidden");
    return;
  }
  els.wsStrip.classList.remove("hidden");
  clearNode(els.wsStrip);

  for (const ws of list) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "pill" + (ws.active ? " active" : "");
    btn.textContent = `${ws.name || ws.uuid} (${ws.tabCount ?? 0})`;
    btn.title = `Basculer vers ${ws.name || ws.uuid}`;
    btn.addEventListener("click", () => {
      browser.runtime.sendMessage({
        type: "quick_action",
        action: "switch_ws",
        workspace: ws.uuid,
      });
    });
    els.wsStrip.appendChild(btn);
  }

  const unloadBtn = document.createElement("button");
  unloadBtn.type = "button";
  unloadBtn.className = "pill";
  unloadBtn.textContent = "Décharger autres";
  unloadBtn.title = "Décharger les onglets des autres workspaces";
  unloadBtn.addEventListener("click", () => {
    browser.runtime.sendMessage({
      type: "quick_action",
      action: "unload_other_ws",
    });
  });
  els.wsStrip.appendChild(unloadBtn);
}

function renderMessages(state) {
  const stickToBottom =
    els.messages.scrollHeight - els.messages.scrollTop - els.messages.clientHeight < 60;

  clearNode(els.messages);

  if (!state.messages || state.messages.length === 0) {
    const empty = document.createElement("div");
    empty.className = "empty-state";

    const title = document.createElement("div");
    title.className = "empty-title";
    title.textContent = "Pilote Zen Browser avec agy";

    const sub = document.createElement("div");
    sub.className = "empty-sub";
    sub.textContent = "Onglets, workspaces et dossiers — en langage naturel.";

    const sugWrap = document.createElement("div");
    sugWrap.className = "suggestions";
    for (const s of SUGGESTIONS) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "suggestion";
      btn.textContent = s;
      btn.addEventListener("click", () => sendPrompt(s));
      sugWrap.appendChild(btn);
    }

    empty.appendChild(title);
    empty.appendChild(sub);
    empty.appendChild(sugWrap);
    els.messages.appendChild(empty);
    return;
  }

  for (const msg of state.messages) {
    if (msg.role === "user") {
      const wrap = document.createElement("div");
      wrap.className = "msg msg-user";

      const txt = document.createElement("div");
      txt.className = "msg-user-text";
      txt.textContent = msg.text;
      wrap.appendChild(txt);

      if (msg.context && (msg.context.title || msg.context.url)) {
        const ctx = document.createElement("div");
        ctx.className = "msg-context";
        ctx.textContent = `Contexte : ${msg.context.title || msg.context.url}`;
        wrap.appendChild(ctx);
      }
      els.messages.appendChild(wrap);
      continue;
    }

    // Assistant message
    const wrap = document.createElement("div");
    wrap.className = "msg msg-assistant";

    if (Array.isArray(msg.tools) && msg.tools.length > 0) {
      const toolList = document.createElement("div");
      toolList.className = "tool-list";
      for (const tool of msg.tools) {
        const details = document.createElement("details");
        details.className = "tool-chip";

        const summary = document.createElement("summary");
        const st = document.createElement("span");
        const stateUpper = String(tool.state || "").toUpperCase();
        if (stateUpper === "ACTIVE") {
          st.className = "tool-chip-state";
          st.textContent = "…";
        } else if (stateUpper === "CANCELED" || stateUpper === "CANCELLED" || stateUpper === "ERROR" || stateUpper === "FAILED") {
          st.className = "tool-chip-state error";
          st.textContent = "✗";
        } else {
          st.className = "tool-chip-state";
          st.textContent = "✓";
        }

        const cmd = document.createElement("span");
        cmd.className = "tool-chip-cmd";
        cmd.textContent = tool.command || tool.toolName || "tool";
        summary.appendChild(st);
        summary.appendChild(cmd);
        details.appendChild(summary);

        if (tool.output) {
          const out = document.createElement("pre");
          out.className = "tool-chip-out";
          out.textContent = tool.output;
          details.appendChild(out);
        }
        toolList.appendChild(details);
      }
      wrap.appendChild(toolList);
    }

    if (msg.text) {
      const body = document.createElement("div");
      body.className = "msg-body";
      renderMarkdownInto(body, msg.text);
      wrap.appendChild(body);
    } else if (msg.streaming) {
      const waiting = document.createElement("div");
      waiting.className = "msg-meta";
      waiting.textContent = "Réflexion…";
      wrap.appendChild(waiting);
    }

    if (msg.error) {
      const err = document.createElement("div");
      err.className = "msg-error";
      err.textContent = msg.error;
      wrap.appendChild(err);
    }

    if (!msg.streaming) {
      const meta = document.createElement("div");
      meta.className = "msg-meta";
      const parts = [];
      if (msg.model) parts.push(msg.model);
      if (msg.status === "CANCELLED") parts.push("annulé");
      else if (typeof msg.durationSeconds === "number") {
        parts.push(`${msg.durationSeconds.toFixed(1)}s`);
      }
      meta.textContent = parts.join(" · ");
      wrap.appendChild(meta);
    }

    els.messages.appendChild(wrap);
  }

  if (stickToBottom) {
    els.messages.scrollTop = els.messages.scrollHeight;
  }
}

function renderComposer(state) {
  if (state.isRunning) {
    els.sendBtn.textContent = "Stop";
    els.sendBtn.classList.add("stop");
    els.sendBtn.disabled = false;
  } else {
    els.sendBtn.textContent = "Envoyer";
    els.sendBtn.classList.remove("stop");
    els.sendBtn.disabled = false;
  }
}

function render(state) {
  currentState = state;
  renderHeader(state);
  renderModels(state);
  renderBanner(state);
  renderWorkspaces(state);
  renderMessages(state);
  renderComposer(state);
}

function autoResizeInput() {
  els.promptInput.style.height = "auto";
  els.promptInput.style.height = Math.min(els.promptInput.scrollHeight, 120) + "px";
}

function sendPrompt(text) {
  const prompt = String(text !== undefined ? text : els.promptInput.value).trim();
  if (!prompt) return;
  els.promptInput.value = "";
  autoResizeInput();
  browser.runtime.sendMessage({ type: "send_prompt", prompt });
  els.promptInput.focus();
}

// Event listeners
els.sendBtn.addEventListener("click", () => {
  if (currentState && currentState.isRunning) {
    browser.runtime.sendMessage({ type: "cancel_run" });
  } else {
    sendPrompt();
  }
});

els.promptInput.addEventListener("input", autoResizeInput);
els.promptInput.addEventListener("keydown", (ev) => {
  if (ev.key === "Enter" && !ev.shiftKey) {
    ev.preventDefault();
    if (currentState && !currentState.isRunning) {
      sendPrompt();
    }
  }
});

els.newChatBtn.addEventListener("click", () => {
  browser.runtime.sendMessage({ type: "new_chat" });
});

els.settingsBtn.addEventListener("click", () => {
  const hidden = els.controlsBar.classList.toggle("hidden");
  els.settingsBtn.classList.toggle("active", !hidden);
});

els.modelFamilySelect.addEventListener("change", () => {
  const nextGroup = groupedModels.find((g) => g.key === els.modelFamilySelect.value);
  if (!nextGroup || !nextGroup.variants.length) return;
  const currentMeta = currentState ? findModelMeta(currentState.model) : null;
  const wantedEffort = currentMeta ? currentMeta.variant.effort.toLowerCase() : "medium";
  const match =
    nextGroup.variants.find((v) => v.effort.toLowerCase() === wantedEffort) ||
    nextGroup.variants.find((v) => v.effort.toLowerCase() === "medium") ||
    nextGroup.variants[0];
  browser.runtime.sendMessage({ type: "set_model_session", model: match.id });
});

els.modelEffortSelect.addEventListener("change", () => {
  browser.runtime.sendMessage({ type: "set_model_session", model: els.modelEffortSelect.value });
});

els.setDefaultBtn.addEventListener("click", () => {
  if (!currentState) return;
  browser.runtime.sendMessage({
    type: "set_default_model",
    model: currentState.model,
    mode: currentState.mode,
  });
});

els.modeSelect.addEventListener("change", () => {
  browser.runtime.sendMessage({ type: "set_model_session", mode: els.modeSelect.value });
});

els.ctxCheckbox.addEventListener("change", () => {
  browser.runtime.sendMessage({
    type: "set_prefs",
    includeTabContext: els.ctxCheckbox.checked,
  });
});

if (els.openSidebarBtn) {
  if (!isPopup) {
    els.openSidebarBtn.classList.add("hidden");
  } else {
    els.openSidebarBtn.addEventListener("click", () => {
      if (browser.sidebarAction && browser.sidebarAction.open) {
        browser.sidebarAction.open();
      }
      window.close();
    });
  }
}

browser.runtime.onMessage.addListener((msg) => {
  if (msg && msg.type === "state_update" && msg.state) {
    render(msg.state);
  }
});

browser.runtime.sendMessage({ type: "get_state" }).then((state) => {
  if (state) render(state);
  browser.runtime.sendMessage({ type: "refresh_status" });
  els.promptInput.focus();
});
