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
  exportBtn: document.getElementById("export-btn"),
  historyBtn: document.getElementById("history-btn"),
  historyDrawer: document.getElementById("history-drawer"),
  auditBtn: document.getElementById("audit-btn"),
  auditDrawer: document.getElementById("audit-drawer"),
  newChatBtn: document.getElementById("new-chat-btn"),
  marionetteToggleBtn: document.getElementById("marionette-toggle-btn"),
  settingsBtn: document.getElementById("settings-btn"),
  controlsBar: document.getElementById("controls-bar"),
  providerAgyBtn: document.getElementById("provider-agy-btn"),
  providerClaudeBtn: document.getElementById("provider-claude-btn"),
  modelFamilySelect: document.getElementById("model-family-select"),
  modelEffortSelect: document.getElementById("model-effort-select"),
  setDefaultBtn: document.getElementById("set-default-btn"),
  modeSelect: document.getElementById("mode-select"),
  ctxCheckbox: document.getElementById("ctx-checkbox"),
  customInstructions: document.getElementById("custom-instructions"),
  macrosEditorList: document.getElementById("macros-editor-list"),
  macroLabelInput: document.getElementById("macro-label-input"),
  macroPromptInput: document.getElementById("macro-prompt-input"),
  macroAddBtn: document.getElementById("macro-add-btn"),
  wsStrip: document.getElementById("ws-strip"),
  banner: document.getElementById("banner"),
  messages: document.getElementById("messages"),
  mentionMenu: document.getElementById("mention-menu"),
  quickModelMenu: document.getElementById("quick-model-menu"),
  attachmentsStrip: document.getElementById("attachments-strip"),
  fileInput: document.getElementById("file-input"),
  attachBtn: document.getElementById("attach-btn"),
  screenshotBtn: document.getElementById("screenshot-btn"),
  promptInput: document.getElementById("prompt-input"),
  sendBtn: document.getElementById("send-btn"),
  modelBadge: document.getElementById("model-badge"),
};

let currentState = null;
const EFFORT_ORDER = ["low", "medium", "high", "xhigh", "max"];
let groupedModels = [];
let customSaveTimer = null;
let mentionCandidates = [];
let mentionSelectedIdx = 0;
let mentionRange = null;
let pendingAttachments = [];
let dragDepth = 0;
let promptHistory = [];
let historyCursor = -1;
let historyDraft = "";
let auditOnlyErrors = false;
const MAX_FILE_BYTES = 8 * 1024 * 1024;
const MAX_TOTAL_BYTES = 12 * 1024 * 1024;

function clearNode(node) {
  while (node.firstChild) node.removeChild(node.firstChild);
}

function appendInlineMarkdown(parent, text) {
  const regex = /(\[[^\]\n]+\]\(https?:\/\/[^)\s]+\)|`[^`]+`|\*\*[^*]+\*\*|\*[^*\n]+\*)/g;
  let lastIndex = 0;
  let match;
  while ((match = regex.exec(text)) !== null) {
    if (match.index > lastIndex) {
      parent.appendChild(document.createTextNode(text.slice(lastIndex, match.index)));
    }
    const token = match[0];
    if (token.startsWith("[")) {
      const mLink = token.match(/^\[([^\]]+)\]\((https?:\/\/[^)\s]+)\)$/);
      if (mLink && /^https?:\/\//i.test(mLink[2])) {
        const a = document.createElement("a");
        a.href = mLink[2];
        a.textContent = mLink[1];
        a.target = "_blank";
        a.rel = "noopener noreferrer";
        parent.appendChild(a);
      } else {
        parent.appendChild(document.createTextNode(token));
      }
    } else if (token.startsWith("`") && token.endsWith("`")) {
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

function copyTextWithFeedback(text, btn) {
  const prev = btn.textContent;
  navigator.clipboard.writeText(text).then(() => {
    btn.textContent = "Copié ✓";
    setTimeout(() => {
      btn.textContent = prev;
    }, 1400);
  }).catch(() => {});
}

function splitTableRow(line) {
  const trimmed = line.trim().replace(/^\|/, "").replace(/\|$/, "");
  return trimmed.split("|").map((c) => c.trim());
}

function isTableSeparator(line) {
  const cells = splitTableRow(line);
  return cells.length > 0 && cells.every((c) => /^:?-{3,}:?$/.test(c));
}

function renderMarkdownInto(container, markdown) {
  clearNode(container);
  const src = String(markdown || "");
  if (!src.trim()) return;

  const lines = src.replace(/\r\n/g, "\n").split("\n");
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];

    if (line.trimStart().startsWith("```")) {
      const buf = [];
      i++;
      while (i < lines.length && !lines[i].trimStart().startsWith("```")) {
        buf.push(lines[i]);
        i++;
      }
      i++;
      const codeText = buf.join("\n");
      const wrap = document.createElement("div");
      wrap.className = "code-block";
      const copyBtn = document.createElement("button");
      copyBtn.type = "button";
      copyBtn.className = "code-copy-btn";
      copyBtn.textContent = "Copier";
      copyBtn.addEventListener("click", () => copyTextWithFeedback(codeText, copyBtn));
      const pre = document.createElement("pre");
      const code = document.createElement("code");
      code.textContent = codeText;
      pre.appendChild(code);
      wrap.appendChild(copyBtn);
      wrap.appendChild(pre);
      container.appendChild(wrap);
      continue;
    }

    if (!line.trim()) {
      i++;
      continue;
    }

    if (
      line.includes("|") &&
      i + 1 < lines.length &&
      lines[i + 1].includes("|") &&
      isTableSeparator(lines[i + 1])
    ) {
      const headers = splitTableRow(line);
      i += 2;
      const rows = [];
      while (i < lines.length && lines[i].trim() && lines[i].includes("|")) {
        rows.push(splitTableRow(lines[i]));
        i++;
      }
      const wrap = document.createElement("div");
      wrap.className = "md-table-wrap";
      const table = document.createElement("table");
      table.className = "md-table";
      const thead = document.createElement("thead");
      const headTr = document.createElement("tr");
      for (const h of headers) {
        const th = document.createElement("th");
        appendInlineMarkdown(th, h);
        headTr.appendChild(th);
      }
      thead.appendChild(headTr);
      table.appendChild(thead);
      const tbody = document.createElement("tbody");
      for (const row of rows) {
        const tr = document.createElement("tr");
        for (let c = 0; c < headers.length; c++) {
          const td = document.createElement("td");
          appendInlineMarkdown(td, row[c] || "");
          tr.appendChild(td);
        }
        tbody.appendChild(tr);
      }
      table.appendChild(tbody);
      wrap.appendChild(table);
      container.appendChild(wrap);
      continue;
    }

    const heading = line.match(/^(#{1,3})\s+(.*)$/);
    if (heading) {
      const h = document.createElement(`h${heading[1].length}`);
      appendInlineMarkdown(h, heading[2]);
      container.appendChild(h);
      i++;
      continue;
    }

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

function formatFamilyLabel(rawFamily) {
  const trimmed = rawFamily.trim();
  const match = trimmed.match(/^(Gemini|Claude)\s+(.+)$/i);
  if (match) return `${match[1]} · ${match[2]}`;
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

function activeProviderAvailable(state) {
  if (!state) return true;
  if (state.provider === "claude") return state.claudeAvailable !== false;
  return state.agyAvailable !== false;
}

function providerDisplayName(provider) {
  return provider === "claude" ? "Claude" : "agy";
}

function providerBadgeName(provider) {
  return provider === "claude" ? "Claude CLI" : "agy";
}

function renderModels(state) {
  if (els.providerAgyBtn) {
    els.providerAgyBtn.classList.toggle("active", state.provider !== "claude");
    els.providerAgyBtn.title =
      state.agyAvailable === false ? "Binaire « agy » introuvable dans le PATH" : "Utiliser agy CLI";
  }
  if (els.providerClaudeBtn) {
    els.providerClaudeBtn.classList.toggle("active", state.provider === "claude");
    els.providerClaudeBtn.title =
      state.claudeAvailable === false
        ? "Binaire « claude » introuvable dans le PATH"
        : "Utiliser Claude CLI";
  }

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

  if (document.activeElement !== els.customInstructions) {
    els.customInstructions.value = state.customInstructions || "";
  }

  const isDefault =
    state.provider === state.defaultProvider &&
    state.model === state.defaultModel &&
    state.mode === state.defaultMode;
  els.setDefaultBtn.textContent = isDefault ? "★" : "☆";
  els.setDefaultBtn.classList.toggle("is-default", isDefault);
  els.setDefaultBtn.title = isDefault
    ? "Provider, modèle et mode par défaut actuels"
    : "Définir ce provider, modèle et mode comme défaut (synchronisé)";

  const badgeModel = active
    ? active.variant.effort
      ? `${active.group.label} · ${active.variant.effort}`
      : active.group.label
    : state.model;
  els.modelBadge.textContent = `${providerBadgeName(state.provider)} · ${badgeModel} · ${MODE_LABELS[state.mode] || state.mode}`;
  if (els.promptInput) {
    els.promptInput.placeholder = `Demande à ${providerDisplayName(state.provider)}… (@ onglet, / macro)`;
  }
}

function renderMacrosEditor(state) {
  clearNode(els.macrosEditorList);
  for (const m of state.macros || []) {
    const row = document.createElement("div");
    row.className = "macro-row";

    const title = document.createElement("span");
    title.className = "macro-row-title";
    title.textContent = m.label;

    const prompt = document.createElement("span");
    prompt.className = "macro-row-prompt";
    prompt.textContent = m.prompt;
    prompt.title = m.prompt;

    const del = document.createElement("button");
    del.type = "button";
    del.className = "icon-btn";
    del.textContent = "×";
    del.title = "Supprimer cette macro";
    del.addEventListener("click", () => {
      browser.runtime.sendMessage({ type: "delete_macro", id: m.id });
    });

    row.appendChild(title);
    row.appendChild(prompt);
    row.appendChild(del);
    els.macrosEditorList.appendChild(row);
  }
}

function renderHistoryDrawer(state) {
  clearNode(els.historyDrawer);
  const convs = state.conversations || [];
  if (!convs.length) {
    const empty = document.createElement("div");
    empty.className = "status-meta";
    empty.textContent = "Aucune conversation enregistrée.";
    els.historyDrawer.appendChild(empty);
    return;
  }
  for (const c of convs) {
    const item = document.createElement("div");
    item.className = "history-item";

    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "history-item-btn";
    btn.textContent = c.title || "Conversation";
    btn.title = `${c.title} (${c.messageCount} msg)`;
    btn.addEventListener("click", () => {
      browser.runtime.sendMessage({ type: "load_conversation", id: c.id });
      els.historyDrawer.classList.add("hidden");
      els.historyBtn.classList.remove("active");
    });

    const del = document.createElement("button");
    del.type = "button";
    del.className = "icon-btn";
    del.textContent = "×";
    del.title = "Supprimer de l'historique";
    del.addEventListener("click", () => {
      browser.runtime.sendMessage({ type: "delete_conversation", id: c.id });
    });

    item.appendChild(btn);
    item.appendChild(del);
    els.historyDrawer.appendChild(item);
  }
}

function renderHeader(state) {
  els.statusDot.classList.remove("ok", "warn");
  if (state.hostConnected && state.marionetteReachable && activeProviderAvailable(state)) {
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
    els.statusMeta.textContent = [ws, `${tabs} onglets`, `${folders} dossiers`]
      .filter(Boolean)
      .join(" · ");
  } else {
    els.statusMeta.textContent = "Connecté";
  }
  els.statusMeta.title = els.statusMeta.textContent;

  if (els.marionetteToggleBtn) {
    els.marionetteToggleBtn.disabled = !state.hostConnected || Boolean(state.restarting);
    if (state.hostConnected && !state.marionetteReachable) {
      els.marionetteToggleBtn.classList.add("active");
      els.marionetteToggleBtn.title = "Relancer Zen avec Marionette (réactiver zenctl)";
    } else {
      els.marionetteToggleBtn.classList.remove("active");
      els.marionetteToggleBtn.title = "Relancer Zen sans Marionette (mode navigation normale)";
    }
  }
}

function renderBanner(state) {
  let text = "";
  let isError = false;
  let actionLabel = null;
  let actionHandler = null;

  if (state.restarting) {
    text = "Redémarrage de Zen en cours…";
  } else if (!state.hostConnected && state.hostError) {
    text = `Host natif indisponible : ${state.hostError}. Lance « zenctl init » dans un terminal.`;
    isError = true;
  } else if (!activeProviderAvailable(state)) {
    text =
      state.provider === "claude"
        ? "Binaire « claude » introuvable dans le PATH."
        : "Binaire « agy » introuvable dans le PATH.";
    isError = true;
  } else if (state.hostConnected && !state.marionetteReachable) {
    text = "Mode normal actif (sans Marionette).";
    actionLabel = "Relancer avec Marionette";
    actionHandler = () => {
      browser.runtime.sendMessage({ type: "restart_zen", marionette: true });
    };
  } else if (state.hostError) {
    text = state.hostError;
    isError = true;
  } else if (state.undoNotice) {
    text = state.undoNotice;
    isError = false;
  }

  clearNode(els.banner);
  if (text) {
    if (actionLabel && actionHandler) {
      const row = document.createElement("div");
      row.className = "banner-row";
      const span = document.createElement("span");
      span.textContent = text;
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "banner-action-btn";
      btn.textContent = actionLabel;
      btn.addEventListener("click", actionHandler);
      row.appendChild(span);
      row.appendChild(btn);
      els.banner.appendChild(row);
    } else {
      els.banner.textContent = text;
    }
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
  unloadBtn.textContent = "Mettre en veille autres";
  unloadBtn.title = "Libérer la RAM des autres workspaces sans fermer d'onglets";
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
    title.textContent = `Pilote Zen Browser avec ${providerDisplayName(state.provider)}`;

    const sub = document.createElement("div");
    sub.className = "empty-sub";
    sub.textContent = "Onglets, workspaces, dossiers et split views — tape @ pour citer un onglet.";

    const sugWrap = document.createElement("div");
    sugWrap.className = "suggestions";
    for (const m of state.macros || []) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "suggestion";
      btn.textContent = m.label;
      btn.title = m.prompt;
      btn.addEventListener("click", () => sendPrompt(m.prompt));
      sugWrap.appendChild(btn);
    }

    empty.appendChild(title);
    empty.appendChild(sub);
    empty.appendChild(sugWrap);
    els.messages.appendChild(empty);
    return;
  }

  for (let idx = 0; idx < state.messages.length; idx++) {
    const msg = state.messages[idx];
    if (msg.role === "user") {
      const wrap = document.createElement("div");
      wrap.className = "msg msg-user";

      const txt = document.createElement("div");
      txt.className = "msg-user-text";
      txt.textContent = msg.text;
      wrap.appendChild(txt);

      if (Array.isArray(msg.attachments) && msg.attachments.length > 0) {
        const attRow = document.createElement("div");
        attRow.className = "msg-attachments";
        for (const att of msg.attachments) {
          const chip = document.createElement("span");
          chip.className = "msg-att-chip";
          chip.textContent = `📎 ${att.name}`;
          attRow.appendChild(chip);
        }
        wrap.appendChild(attRow);
      }

      if (msg.context && (msg.context.title || msg.context.url)) {
        const ctx = document.createElement("div");
        ctx.className = "msg-context";
        ctx.textContent = `Contexte : ${msg.context.title || msg.context.url}`;
        wrap.appendChild(ctx);
      }

      if (!state.isRunning && msg.text) {
        const uActions = document.createElement("div");
        uActions.className = "msg-user-actions";
        const editBtn = document.createElement("button");
        editBtn.type = "button";
        editBtn.className = "meta-action-btn";
        editBtn.textContent = "Éditer";
        editBtn.title = "Modifier et renvoyer ce prompt";
        editBtn.addEventListener("click", () => {
          els.promptInput.value = msg.text;
          autoResizeInput();
          focusPrompt(true);
        });
        uActions.appendChild(editBtn);
        wrap.appendChild(uActions);
      }

      els.messages.appendChild(wrap);
      continue;
    }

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
        } else if (
          stateUpper === "CANCELED" ||
          stateUpper === "CANCELLED" ||
          stateUpper === "ERROR" ||
          stateUpper === "FAILED"
        ) {
          st.className = "tool-chip-state error";
          st.textContent = "✗";
        } else {
          st.className = "tool-chip-state";
          st.textContent = "✓";
        }

        const cmd = document.createElement("span");
        cmd.className = "tool-chip-cmd";
        const rawCmd = tool.command || tool.toolName || "tool";
        cmd.textContent = formatToolLabel(rawCmd, tool.toolName);
        cmd.title = rawCmd;
        summary.appendChild(st);
        summary.appendChild(cmd);
        details.appendChild(summary);

        if (tool.output || rawCmd) {
          const out = document.createElement("pre");
          out.className = "tool-chip-out";
          out.textContent = tool.output ? `${rawCmd}\n\n${tool.output}` : rawCmd;
          details.appendChild(out);
        }
        toolList.appendChild(details);
      }
      if (msg.tools.length >= 2) {
        const group = document.createElement("details");
        group.className = "tool-group";
        const gSummary = document.createElement("summary");
        const lastTool = msg.tools[msg.tools.length - 1];
        const lastLabel = formatToolLabel(
          lastTool.command || lastTool.toolName || "tool",
          lastTool.toolName
        );
        const anyActive = msg.tools.some(
          (t) => String(t.state || "").toUpperCase() === "ACTIVE"
        );
        gSummary.textContent = anyActive
          ? `… ${msg.tools.length} actions — ${lastLabel}`
          : `✓ ${msg.tools.length} actions effectuées`;
        group.appendChild(gSummary);
        group.appendChild(toolList);
        wrap.appendChild(group);
      } else {
        wrap.appendChild(toolList);
      }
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
      const metaSpan = document.createElement("span");
      metaSpan.textContent = parts.join(" · ");
      meta.appendChild(metaSpan);

      if (msg.text) {
        const copyMsgBtn = document.createElement("button");
        copyMsgBtn.type = "button";
        copyMsgBtn.className = "meta-action-btn";
        copyMsgBtn.textContent = "Copier";
        copyMsgBtn.title = "Copier la réponse en Markdown";
        copyMsgBtn.addEventListener("click", () => copyTextWithFeedback(msg.text, copyMsgBtn));
        meta.appendChild(copyMsgBtn);
      }

      if (!state.isRunning) {
        const retryBtn = document.createElement("button");
        retryBtn.type = "button";
        retryBtn.className = "meta-action-btn";
        retryBtn.textContent = "↻ Relancer";
        retryBtn.title = "Relancer avec le modèle actuel";
        retryBtn.addEventListener("click", () => {
          browser.runtime.sendMessage({ type: "retry_from", index: idx });
        });
        meta.appendChild(retryBtn);
      }

      const isLastMsg = idx === state.messages.length - 1;
      const hadTools = Array.isArray(msg.tools) && msg.tools.length > 0;
      if (isLastMsg && hadTools && !state.isRunning) {
        const undo = document.createElement("button");
        undo.type = "button";
        undo.className = "undo-btn";
        undo.textContent = "Restaurer onglets";
        undo.title = "Restaurer les onglets fermés depuis le snapshot automatique";
        undo.addEventListener("click", () => {
          browser.runtime.sendMessage({ type: "undo_last_run" });
        });
        meta.appendChild(undo);
      }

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
  renderMacrosEditor(state);
  renderHistoryDrawer(state);
  renderBanner(state);
  renderWorkspaces(state);
  renderMessages(state);
  if (Array.isArray(state.messages)) {
    const userPrompts = state.messages
      .filter((m) => m && m.role === "user" && typeof m.text === "string" && m.text.trim())
      .map((m) => m.text);
    for (const p of userPrompts) {
      if (promptHistory[promptHistory.length - 1] !== p) {
        promptHistory.push(p);
      }
    }
    if (promptHistory.length > 50) {
      promptHistory = promptHistory.slice(-50);
    }
  }
  renderComposer(state);
  if (els.quickModelMenu && !els.quickModelMenu.classList.contains("hidden")) {
    renderQuickModelMenu();
  }
}

function renderQuickModelMenu() {
  if (!els.quickModelMenu || !currentState) return;
  clearNode(els.quickModelMenu);

  const provRow = document.createElement("div");
  provRow.className = "quick-provider-row";
  for (const p of [
    { id: "agy", label: "agy" },
    { id: "claude", label: "Claude CLI" },
  ]) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "quick-effort-btn" + (currentState.provider === p.id ? " active" : "");
    btn.textContent = p.label;
    btn.addEventListener("click", () => {
      browser.runtime.sendMessage({ type: "set_provider", provider: p.id });
    });
    provRow.appendChild(btn);
  }
  els.quickModelMenu.appendChild(provRow);

  for (const g of groupedModels) {
    const row = document.createElement("div");
    row.className = "quick-model-row";

    const name = document.createElement("span");
    name.className = "quick-model-name";
    name.textContent = g.label;
    row.appendChild(name);

    const effs = document.createElement("div");
    effs.className = "quick-model-efforts";
    for (const v of g.variants) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "quick-effort-btn" + (v.id === currentState.model ? " active" : "");
      btn.textContent = v.effort || "Def";
      btn.addEventListener("click", () => {
        browser.runtime.sendMessage({ type: "set_model_session", model: v.id });
        els.quickModelMenu.classList.add("hidden");
      });
      effs.appendChild(btn);
    }
    row.appendChild(effs);
    els.quickModelMenu.appendChild(row);
  }
}

async function loadAndRenderAuditDrawer() {
  if (!els.auditDrawer) return;
  clearNode(els.auditDrawer);
  const head = document.createElement("div");
  head.className = "audit-head";
  const title = document.createElement("span");
  title.className = "audit-title";
  title.textContent = "Activité MCP récente";
  const filterBtn = document.createElement("button");
  filterBtn.type = "button";
  filterBtn.className = "meta-action-btn";
  filterBtn.textContent = auditOnlyErrors ? "Afficher tout" : "Erreurs uniquement";
  filterBtn.addEventListener("click", () => {
    auditOnlyErrors = !auditOnlyErrors;
    loadAndRenderAuditDrawer();
  });
  head.appendChild(title);
  head.appendChild(filterBtn);
  els.auditDrawer.appendChild(head);

  try {
    const res = await browser.runtime.sendMessage({ type: "get_audit_logs", limit: 40 });
    let entries = Array.isArray(res && res.entries) ? res.entries.slice().reverse() : [];
    if (auditOnlyErrors) entries = entries.filter((e) => !e.ok);
    if (!entries.length) {
      const empty = document.createElement("div");
      empty.className = "empty-sub";
      empty.style.marginTop = "2px";
      empty.textContent = "Aucune entrée d'audit enregistrée.";
      els.auditDrawer.appendChild(empty);
      return;
    }
    for (const e of entries.slice(0, 30)) {
      const row = document.createElement("div");
      row.className = "audit-row";
      const st = document.createElement("span");
      st.className = "audit-status " + (e.ok ? "ok" : "err");
      st.textContent = e.ok ? "OK" : "ERR";
      const tool = document.createElement("span");
      tool.className = "audit-tool";
      tool.textContent = e.tool || "";
      const tgt = document.createElement("span");
      tgt.className = "audit-target";
      tgt.textContent = e.error || e.target || "-";
      tgt.title = e.error || e.target || "";
      const dur = document.createElement("span");
      dur.className = "audit-dur";
      dur.textContent = `${e.durationMs || 0}ms`;
      row.appendChild(st);
      row.appendChild(tool);
      row.appendChild(tgt);
      row.appendChild(dur);
      els.auditDrawer.appendChild(row);
    }
  } catch (_) {}
}

function autoResizeInput() {
  els.promptInput.style.height = "auto";
  els.promptInput.style.height = Math.min(els.promptInput.scrollHeight, 120) + "px";
}

function hideMentionMenu() {
  mentionCandidates = [];
  mentionRange = null;
  els.mentionMenu.classList.add("hidden");
  clearNode(els.mentionMenu);
}

function formatToolLabel(raw, toolName) {
  const mcpName = String(toolName || "")
    .replace(/^mcp__[^_]+__/i, "")
    .trim()
    .toLowerCase();
  const mcpMap = {
    zen_status: "Statut Zen Browser",
    zen_list_workspaces: "Liste des workspaces",
    zen_switch_workspace: "Changement de workspace",
    zen_list_tabs: "Liste des onglets",
    zen_read_tab: "Lecture de la page",
    zen_search_content: "Recherche dans les pages",
    zen_open_tabs: "Ouverture d'onglet(s)",
    zen_close_tabs: "Fermeture d'onglet(s)",
    zen_move_tabs: "Déplacement d'onglet(s)",
    zen_activate_tab: "Activation d'onglet",
    zen_dedupe_tabs: "Déduplication d'onglets",
    zen_sort_tabs: "Tri des onglets",
    zen_tab_action: "Action sur onglet(s)",
    zen_list_folders: "Liste des dossiers",
    zen_folder: "Gestion de dossier",
    zen_split: "Split View",
    zen_page_inspect: "Inspection de la page",
    zen_page_click: "Clic sur un élément",
    zen_page_type: "Saisie de texte",
    zen_page_wait: "Attente de la page",
    zen_page_scroll: "Défilement de la page",
    zen_page_press: "Touche clavier",
    zen_page_upload: "Envoi de fichier",
    zen_page_navigate: "Navigation dans l'onglet",
    zen_page_back: "Page précédente",
    zen_page_forward: "Page suivante",
    zen_page_select: "Sélection d'option",
    zen_page_extract: "Extraction de données",
    zen_page_screenshot: "Capture d'élément/page",
    zen_downloads: "Téléchargements récents",
    zen_bookmarks_search: "Recherche de favoris",
    zen_bookmarks_add: "Ajout de favori",
    zen_session: "Session nommée",
    zen_snapshot: "Snapshot",
    zen_audio: "Contrôle audio/média",
    zen_history: "Historique",
    zen_screenshot: "Capture d'écran",
    zen_compact: "Mode compact",
    zen_export_md: "Export Markdown",
  };
  if (mcpMap[mcpName]) return mcpMap[mcpName];

  const s = String(raw || "").trim();
  if (!s) return "Action";
  const m = s.match(/zenctl(?:\.exe)?["']?\s+(?:--json\s+)?([a-z-]+)(?:\s+([a-z-]+))?/i);
  if (!m) return s;
  const sub = (m[1] || "").toLowerCase();
  const sub2 = (m[2] || "").toLowerCase();
  if (sub === "page") {
    const map = {
      inspect: "Inspection de la page",
      click: "Clic sur un élément",
      type: "Saisie de texte",
      wait: "Attente de la page",
      scroll: "Défilement de la page",
      press: "Touche clavier",
      upload: "Envoi de fichier",
      navigate: "Navigation dans l'onglet",
      back: "Page précédente",
      forward: "Page suivante",
      select: "Sélection d'option",
      extract: "Extraction de données",
      screenshot: "Capture d'élément/page",
    };
    return map[sub2] || `Interaction page (${sub2 || "..."})`;
  }
  const topMap = {
    tabs: "Liste des onglets",
    open: "Ouverture d'onglet(s)",
    close: "Fermeture d'onglet(s)",
    move: "Déplacement d'onglet(s)",
    activate: "Activation d'onglet",
    reload: "Rechargement d'onglet",
    read: "Lecture de la page",
    "search-content": "Recherche dans les pages",
    dedupe: "Déduplication d'onglets",
    sort: "Tri des onglets",
    folder: `Dossier (${sub2 || "action"})`,
    folders: "Liste des dossiers",
    session: `Session (${sub2 || "action"})`,
    "switch-ws": "Changement de workspace",
    workspaces: "Liste des workspaces",
    downloads: "Téléchargements récents",
    bookmarks: `Favoris (${sub2 || "action"})`,
    history: "Historique",
    screenshot: "Capture d'écran",
  };
  return topMap[sub] || s;
}

function applyMention(item) {
  if (!mentionRange) return;
  const val = els.promptInput.value;
  let replacement = "";
  if (item.kind === "/") {
    replacement = item.prompt;
  } else if (item.kind === "WS") {
    replacement = `[Workspace: ${item.label}] `;
  } else {
    replacement = `[Tab: ${item.label} | id=${item.id}] `;
  }
  const next = val.slice(0, mentionRange.start) + replacement + val.slice(mentionRange.end);
  const cursor = mentionRange.start + replacement.length;
  els.promptInput.value = next;
  els.promptInput.setSelectionRange(cursor, cursor);
  hideMentionMenu();
  autoResizeInput();
  els.promptInput.focus();
}

function renderMentionMenu() {
  clearNode(els.mentionMenu);
  if (!mentionCandidates.length) {
    els.mentionMenu.classList.add("hidden");
    return;
  }
  els.mentionMenu.classList.remove("hidden");
  mentionCandidates.forEach((item, idx) => {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "mention-item" + (idx === mentionSelectedIdx ? " selected" : "");
    const kind = document.createElement("span");
    kind.className = "mention-kind";
    kind.textContent = item.kind;
    const title = document.createElement("span");
    title.className = "mention-title";
    title.textContent = item.display;
    btn.appendChild(kind);
    btn.appendChild(title);
    btn.addEventListener("mousedown", (e) => {
      e.preventDefault();
      applyMention(item);
    });
    els.mentionMenu.appendChild(btn);
  });
}

function updateMentionSuggestions() {
  if (!currentState) return;
  const pos = els.promptInput.selectionStart;
  const before = els.promptInput.value.slice(0, pos);

  const slashMatch = before.match(/^\/([^\s/]*)$/);
  if (slashMatch) {
    const q = slashMatch[1].toLowerCase();
    mentionRange = { start: 0, end: pos };
    const items = [];
    for (const m of currentState.macros || []) {
      const label = String(m.label || "");
      const prompt = String(m.prompt || "");
      if (!q || label.toLowerCase().includes(q) || prompt.toLowerCase().includes(q)) {
        items.push({
          kind: "/",
          label,
          prompt,
          display: `${label} — ${prompt.slice(0, 50)}`,
        });
      }
    }
    mentionCandidates = items.slice(0, 10);
    mentionSelectedIdx = 0;
    renderMentionMenu();
    return;
  }

  const m = before.match(/(^|\s)@([^\s@]*)$/);
  if (!m) {
    hideMentionMenu();
    return;
  }
  const atStart = pos - m[2].length - 1;
  const q = m[2].toLowerCase();
  mentionRange = { start: atStart, end: pos };

  const items = [];
  for (const ws of currentState.workspaces || []) {
    const name = ws.name || ws.uuid;
    if (!q || name.toLowerCase().includes(q)) {
      items.push({ kind: "WS", label: name, id: ws.uuid, display: name });
    }
  }
  for (const t of currentState.tabs || []) {
    const title = t.title || t.url || t.id;
    const hay = `${title}\n${t.url || ""}`.toLowerCase();
    if (!q || hay.includes(q)) {
      items.push({
        kind: "TAB",
        label: title.slice(0, 60),
        id: t.id,
        display: t.workspaceName ? `${title} (${t.workspaceName})` : title,
      });
    }
    if (items.length >= 10) break;
  }
  mentionCandidates = items.slice(0, 10);
  mentionSelectedIdx = 0;
  renderMentionMenu();
}

function formatBytes(bytes) {
  if (bytes < 1024) return `${bytes} o`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} Ko`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} Mo`;
}

function readFileAsBase64(file) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const result = String(reader.result || "");
      const idx = result.indexOf(",");
      resolve(idx >= 0 ? result.slice(idx + 1) : result);
    };
    reader.onerror = () => reject(reader.error || new Error("Erreur de lecture fichier"));
    reader.readAsDataURL(file);
  });
}

function renderAttachments() {
  if (!els.attachmentsStrip) return;
  clearNode(els.attachmentsStrip);
  if (pendingAttachments.length === 0) {
    els.attachmentsStrip.classList.add("hidden");
    return;
  }
  els.attachmentsStrip.classList.remove("hidden");
  for (const att of pendingAttachments) {
    const chip = document.createElement("span");
    chip.className = "attachment-chip";
    const name = document.createElement("span");
    name.className = "attachment-name";
    name.textContent = `${att.name} (${formatBytes(att.size)})`;
    name.title = att.name;
    const rm = document.createElement("button");
    rm.type = "button";
    rm.className = "attachment-remove";
    rm.textContent = "×";
    rm.title = "Retirer";
    rm.addEventListener("click", () => {
      pendingAttachments = pendingAttachments.filter((a) => a.id !== att.id);
      renderAttachments();
    });
    chip.appendChild(name);
    chip.appendChild(rm);
    els.attachmentsStrip.appendChild(chip);
  }
}

async function addFiles(fileList) {
  const files = Array.from(fileList || []);
  if (!files.length) return;
  let total = pendingAttachments.reduce((acc, a) => acc + a.size, 0);
  for (const file of files) {
    if (pendingAttachments.length >= 10) break;
    if (file.size > MAX_FILE_BYTES) {
      els.banner.textContent = `Fichier trop volumineux (${file.name}, max 8 Mo).`;
      els.banner.classList.remove("hidden");
      continue;
    }
    if (total + file.size > MAX_TOTAL_BYTES) {
      els.banner.textContent = "Taille totale des pièces jointes limitée à 12 Mo.";
      els.banner.classList.remove("hidden");
      continue;
    }
    try {
      const dataBase64 = await readFileAsBase64(file);
      total += file.size;
      pendingAttachments.push({
        id: `att-${Date.now()}-${Math.random()}`,
        name: file.name || "fichier.bin",
        mime: file.type || "application/octet-stream",
        size: file.size,
        dataBase64,
      });
    } catch (_) {}
  }
  renderAttachments();
}

function exportConversationMarkdown() {
  const msgs = currentState && Array.isArray(currentState.messages) ? currentState.messages : [];
  if (!msgs.length) {
    els.banner.textContent = "Aucun message à exporter.";
    els.banner.classList.remove("hidden");
    return;
  }
  const lines = [
    "# Zenctl AI — Conversation",
    "",
    `- Date : ${new Date().toISOString()}`,
    `- Modèle : ${currentState.model || "-"}`,
    "",
  ];
  for (const m of msgs) {
    if (m.role === "user") {
      lines.push("## Utilisateur", "", m.text || "");
      if (Array.isArray(m.attachments) && m.attachments.length > 0) {
        lines.push("", `Pièces jointes : ${m.attachments.map((a) => a.name).join(", ")}`);
      }
      lines.push("");
    } else {
      lines.push("## Assistant", "", m.text || "");
      if (m.error) lines.push("", `> Erreur : ${m.error}`);
      lines.push("");
    }
  }
  const blob = new Blob([lines.join("\n")], { type: "text/markdown;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  const stamp = new Date().toISOString().slice(0, 16).replace(/[:T]/g, "-");
  a.href = url;
  a.download = `zenctl-chat-${stamp}.md`;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

function sendPrompt(text) {
  const prompt = String(text !== undefined ? text : els.promptInput.value).trim();
  const attachmentsToSend = pendingAttachments.slice();
  if (!prompt && attachmentsToSend.length === 0) return;
  if (prompt && promptHistory[promptHistory.length - 1] !== prompt) {
    promptHistory.push(prompt);
    if (promptHistory.length > 50) promptHistory = promptHistory.slice(-50);
  }
  historyCursor = -1;
  historyDraft = "";
  hideMentionMenu();
  els.promptInput.value = "";
  pendingAttachments = [];
  renderAttachments();
  autoResizeInput();
  browser.runtime.sendMessage({
    type: "send_prompt",
    prompt,
    attachments: attachmentsToSend,
  });
  els.promptInput.focus();
}

els.sendBtn.addEventListener("click", () => {
  if (currentState && currentState.isRunning) {
    browser.runtime.sendMessage({ type: "cancel_run" });
  } else {
    sendPrompt();
  }
});

els.promptInput.addEventListener("input", () => {
  autoResizeInput();
  updateMentionSuggestions();
});

els.promptInput.addEventListener("keydown", (ev) => {
  if (mentionCandidates.length > 0) {
    if (ev.key === "ArrowDown") {
      ev.preventDefault();
      mentionSelectedIdx = (mentionSelectedIdx + 1) % mentionCandidates.length;
      renderMentionMenu();
      return;
    }
    if (ev.key === "ArrowUp") {
      ev.preventDefault();
      mentionSelectedIdx = (mentionSelectedIdx - 1 + mentionCandidates.length) % mentionCandidates.length;
      renderMentionMenu();
      return;
    }
    if (ev.key === "Enter" || ev.key === "Tab") {
      ev.preventDefault();
      applyMention(mentionCandidates[mentionSelectedIdx]);
      return;
    }
    if (ev.key === "Escape") {
      ev.preventDefault();
      hideMentionMenu();
      return;
    }
  }

  if (mentionCandidates.length === 0) {
    if (ev.key === "ArrowUp" && promptHistory.length > 0) {
      const val = els.promptInput.value;
      if (historyCursor === -1 && val === "") {
        ev.preventDefault();
        historyDraft = val;
        historyCursor = promptHistory.length - 1;
        els.promptInput.value = promptHistory[historyCursor];
        autoResizeInput();
        return;
      }
      if (historyCursor > 0) {
        ev.preventDefault();
        historyCursor -= 1;
        els.promptInput.value = promptHistory[historyCursor];
        autoResizeInput();
        return;
      }
    }
    if (ev.key === "ArrowDown" && historyCursor !== -1) {
      ev.preventDefault();
      if (historyCursor < promptHistory.length - 1) {
        historyCursor += 1;
        els.promptInput.value = promptHistory[historyCursor];
      } else {
        historyCursor = -1;
        els.promptInput.value = historyDraft;
      }
      autoResizeInput();
      return;
    }
  }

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

if (els.exportBtn) {
  els.exportBtn.addEventListener("click", exportConversationMarkdown);
}

if (els.attachBtn && els.fileInput) {
  els.attachBtn.addEventListener("click", () => els.fileInput.click());
  els.fileInput.addEventListener("change", () => {
    if (els.fileInput.files && els.fileInput.files.length > 0) {
      addFiles(els.fileInput.files);
      els.fileInput.value = "";
    }
  });
}

if (els.screenshotBtn) {
  els.screenshotBtn.addEventListener("click", async () => {
    els.screenshotBtn.disabled = true;
    try {
      const res = await browser.runtime.sendMessage({ type: "capture_active_tab" });
      if (res && res.ok && res.base64) {
        if (pendingAttachments.length < 10) {
          const byteLen = Math.floor((res.base64.length * 3) / 4);
          pendingAttachments.push({
            id: `att-${Date.now()}-${Math.random()}`,
            name: "capture-onglet.png",
            mime: "image/png",
            size: byteLen,
            dataBase64: res.base64,
          });
          renderAttachments();
        }
      } else {
        els.banner.textContent = (res && res.error) || "Impossible de capturer l'onglet actif.";
        els.banner.classList.remove("hidden");
      }
    } catch (err) {
      els.banner.textContent = String((err && err.message) || err);
      els.banner.classList.remove("hidden");
    } finally {
      els.screenshotBtn.disabled = false;
    }
  });
}

els.promptInput.addEventListener("paste", (ev) => {
  const items = ev.clipboardData && ev.clipboardData.items ? Array.from(ev.clipboardData.items) : [];
  const files = [];
  for (const item of items) {
    if (item.kind === "file") {
      const f = item.getAsFile();
      if (f) files.push(f);
    }
  }
  if (files.length > 0) {
    ev.preventDefault();
    addFiles(files);
  }
});

const appRoot = document.querySelector(".app");
if (appRoot) {
  appRoot.addEventListener("dragenter", (ev) => {
    if (ev.dataTransfer && Array.from(ev.dataTransfer.types || []).includes("Files")) {
      ev.preventDefault();
      dragDepth += 1;
      appRoot.classList.add("drag-over");
    }
  });
  appRoot.addEventListener("dragover", (ev) => {
    if (ev.dataTransfer && Array.from(ev.dataTransfer.types || []).includes("Files")) {
      ev.preventDefault();
    }
  });
  appRoot.addEventListener("dragleave", () => {
    dragDepth = Math.max(0, dragDepth - 1);
    if (dragDepth === 0) appRoot.classList.remove("drag-over");
  });
  appRoot.addEventListener("drop", (ev) => {
    dragDepth = 0;
    appRoot.classList.remove("drag-over");
    if (ev.dataTransfer && ev.dataTransfer.files && ev.dataTransfer.files.length > 0) {
      ev.preventDefault();
      addFiles(ev.dataTransfer.files);
    }
  });
}

els.historyBtn.addEventListener("click", () => {
  const hidden = els.historyDrawer.classList.toggle("hidden");
  els.historyBtn.classList.toggle("active", !hidden);
  if (!hidden && els.auditDrawer) {
    els.auditDrawer.classList.add("hidden");
    if (els.auditBtn) els.auditBtn.classList.remove("active");
  }
});

if (els.auditBtn && els.auditDrawer) {
  els.auditBtn.addEventListener("click", () => {
    const hidden = els.auditDrawer.classList.toggle("hidden");
    els.auditBtn.classList.toggle("active", !hidden);
    if (!hidden) {
      els.historyDrawer.classList.add("hidden");
      els.historyBtn.classList.remove("active");
      loadAndRenderAuditDrawer();
    }
  });
}

if (els.modelBadge && els.quickModelMenu) {
  els.modelBadge.addEventListener("click", () => {
    const hidden = els.quickModelMenu.classList.toggle("hidden");
    if (!hidden) renderQuickModelMenu();
  });
}

els.settingsBtn.addEventListener("click", () => {
  const hidden = els.controlsBar.classList.toggle("hidden");
  els.settingsBtn.classList.toggle("active", !hidden);
});

if (els.marionetteToggleBtn) {
  els.marionetteToggleBtn.addEventListener("click", () => {
    if (!currentState || !currentState.hostConnected || currentState.restarting) return;
    browser.runtime.sendMessage({
      type: "restart_zen",
      marionette: !currentState.marionetteReachable,
    });
  });
}

if (els.providerAgyBtn) {
  els.providerAgyBtn.addEventListener("click", () => {
    browser.runtime.sendMessage({ type: "set_provider", provider: "agy" });
  });
}

if (els.providerClaudeBtn) {
  els.providerClaudeBtn.addEventListener("click", () => {
    browser.runtime.sendMessage({ type: "set_provider", provider: "claude" });
  });
}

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

els.customInstructions.addEventListener("input", () => {
  if (customSaveTimer) clearTimeout(customSaveTimer);
  customSaveTimer = setTimeout(() => {
    browser.runtime.sendMessage({
      type: "set_prefs",
      customInstructions: els.customInstructions.value,
    });
  }, 350);
});

els.macroAddBtn.addEventListener("click", () => {
  const label = els.macroLabelInput.value.trim();
  const prompt = els.macroPromptInput.value.trim();
  if (!label || !prompt) return;
  els.macroLabelInput.value = "";
  els.macroPromptInput.value = "";
  browser.runtime.sendMessage({ type: "add_macro", label, prompt });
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
  } else if (msg && msg.type === "focus_prompt") {
    focusPrompt(true);
  }
});

function focusPrompt(force = false) {
  if (!els.promptInput) return;
  const active = document.activeElement;
  if (
    !force &&
    active &&
    active !== document.body &&
    active !== document.documentElement &&
    active !== els.promptInput &&
    ["INPUT", "TEXTAREA", "SELECT"].includes(active.tagName)
  ) {
    return;
  }
  try {
    window.focus();
  } catch (_) {}
  try {
    els.promptInput.focus({ preventScroll: true });
  } catch (_) {
    els.promptInput.focus();
  }
}

function requestChromeFocus() {
  browser.runtime
    .sendMessage({ type: "focus_ui", mode: isPopup ? "popup" : "sidebar" })
    .catch(() => {});
}

window.addEventListener("focus", () => focusPrompt(true));
window.addEventListener("pageshow", () => focusPrompt(true));
document.addEventListener("visibilitychange", () => {
  if (!document.hidden) {
    focusPrompt(true);
    requestChromeFocus();
  }
});
document.addEventListener("keydown", (ev) => {
  const active = document.activeElement;
  if (
    active &&
    ["INPUT", "TEXTAREA", "SELECT"].includes(active.tagName)
  ) {
    return;
  }
  if (ev.key && ev.key.length === 1 && !ev.ctrlKey && !ev.metaKey && !ev.altKey) {
    focusPrompt(true);
  }
});

focusPrompt(true);
requestChromeFocus();
requestAnimationFrame(() => focusPrompt());
setTimeout(() => focusPrompt(), 80);
setTimeout(() => focusPrompt(), 200);
setTimeout(() => focusPrompt(), 350);

browser.runtime.sendMessage({ type: "get_state" }).then((state) => {
  if (state) render(state);
  browser.runtime.sendMessage({ type: "refresh_status" });
  focusPrompt();
});
