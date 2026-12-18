import { TRANSLATIONS } from "./i18n.js";
import { VirtualPreviewTable } from "./virtual_table.js";

const tauriInvoke = (cmd, args = {}) => window.__TAURI__.core.invoke(cmd, args);
const tauriListen = (ev, cb) => window.__TAURI__.event.listen(ev, cb);
const tauriOpenDialog = (opts) => window.__TAURI__.dialog.open(opts);
const tauriSaveDialog = (opts) => window.__TAURI__.dialog.save(opts);

const appModel = {
  folders: [],
  lang: "id",
  theme: "light",
  pendingConfirmAction: null,
};

const el = (id) => document.getElementById(id);

function tr(key) {
  return TRANSLATIONS[appModel.lang]?.[key] ?? key;
}

function escapeHtml(str) {
  return String(str)
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

function formatBytes(bytes) {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let value = bytes;
  let idx = -1;
  while (value >= 1024 && idx < units.length - 1) {
    value /= 1024;
    idx++;
  }
  return `${value.toFixed(1)} ${units[idx]}`;
}

function applyTranslations() {
  document.documentElement.lang = appModel.lang;
  el("btn-lang").textContent = appModel.lang.toUpperCase();
  el("settings-lang").value = appModel.lang;
  for (const node of document.querySelectorAll("[data-i18n]")) {
    const key = node.getAttribute("data-i18n");
    if (key) node.textContent = tr(key);
  }
}

function applyTheme(theme) {
  appModel.theme = theme;
  document.documentElement.setAttribute("data-theme", theme);
  el("btn-theme").textContent = theme === "dark" ? "☀️" : "🌙";
  el("settings-theme").value = theme;
}

function renderFolderChips() {
  const container = el("folder-chips");
  container.innerHTML = "";
  appModel.folders.forEach((folder, idx) => {
    const chip = document.createElement("span");
    chip.className = "chip";
    chip.textContent = folder;
    const rm = document.createElement("button");
    rm.textContent = "×";
    rm.addEventListener("click", () => {
      appModel.folders.splice(idx, 1);
      renderFolderChips();
    });
    chip.appendChild(rm);
    container.appendChild(chip);
  });
}

function splitCsv(text) {
  return text
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);
}

const previewTable = new VirtualPreviewTable({
  viewport: el("preview-viewport"),
  spacer: el("preview-spacer"),
  rowsContainer: el("preview-rows"),
  fetchSlice: (offset, limit) => tauriInvoke("get_organize_preview_slice", { offset, limit }),
  onToggle: async (index, selected) => {
    const slice = await tauriInvoke("toggle_organize_row", { index, selected });
    updatePreviewHeader(slice);
  },
  getBadgeText: (row) => {
    if (row.skip_reason) return `${tr("skipped_badge")}: ${row.skip_reason}`;
    if (row.conflict_resolved) return tr("conflict_badge");
    return "";
  },
});

function updatePreviewHeader(slice) {
  el("preview-heading").textContent =
    `${slice.summary.total} file (${slice.selected_count} dipilih, ${slice.summary.skipped} dilewati, ${slice.summary.conflicts_resolved} konflik)`;
}

function showExecutionSummary(targetId, summary) {
  const box = el(targetId);
  box.classList.remove("hidden");
  const modeLabel = summary.dry_run ? "Dry-run" : "Eksekusi";
  const failRows = summary.records
    .filter((r) => r.status === "failed" || r.status === "needs_rescan")
    .slice(0, 50)
    .map((r) => `<li><code>${escapeHtml(r.from)}</code> — ${escapeHtml(r.reason ?? r.status)}</li>`)
    .join("");

  box.innerHTML = `
    <strong>${modeLabel}: ${summary.succeeded} berhasil, ${summary.skipped} dilewati, ${summary.needs_rescan} perlu scan ulang, ${summary.failed} gagal</strong>
    ${failRows ? `<ul>${failRows}</ul>` : ""}
  `;
}

function showConfirmModal(info, onConfirm) {
  appModel.pendingConfirmAction = onConfirm;
  el("confirm-summary").textContent =
    `${info.file_count} file (${formatBytes(info.total_bytes)}) → ${info.destination}`;

  const ackWrap = el("confirm-ack-wrap");
  const ackBox = el("chk-confirm-ack");
  const proceedBtn = el("btn-confirm-proceed");

  ackBox.checked = false;
  if (info.requires_ack) {
    ackWrap.classList.remove("hidden");
    proceedBtn.disabled = true;
  } else {
    ackWrap.classList.add("hidden");
    proceedBtn.disabled = false;
  }
  el("modal-confirm").classList.remove("hidden");
}

function renderDuplicates(slice) {
  el("dedup-summary").textContent =
    `${slice.total_groups} grup · dapat dibebaskan ${formatBytes(slice.total_reclaimable_bytes)} · ${slice.selected_trash_count} dipilih ke Trash (${formatBytes(slice.selected_trash_bytes)})`;

  const container = el("dedup-groups");
  container.innerHTML = "";

  for (const group of slice.groups) {
    const card = document.createElement("div");
    card.className = "dup-group stack";
    const header = document.createElement("div");
    header.innerHTML = `<strong>Grup #${group.group_index + 1} · ${group.files.length} file · ${formatBytes(group.size)} · bebas ${formatBytes(group.reclaimable_bytes)}</strong>`;
    card.appendChild(header);

    for (const file of group.files) {
      const row = document.createElement("div");
      row.className = "dup-file-row";

      const left = document.createElement("div");
      left.className = "row gap-sm grow";

      const radio = document.createElement("input");
      radio.type = "radio";
      radio.name = `master-${group.group_index}`;
      radio.checked = file.is_master;
      radio.disabled = file.is_hardlink;
      radio.addEventListener("change", async () => {
        const updated = await tauriInvoke("set_duplicate_master", {
          groupIndex: group.group_index,
          fileIndex: file.file_index,
        });
        renderDuplicates(updated);
      });

      const pathSpan = document.createElement("span");
      pathSpan.className = "ellipsis";
      pathSpan.textContent = file.path;
      left.append(radio, pathSpan);

      const right = document.createElement("div");
      right.className = "row gap-sm";
      if (file.is_master) {
        const b = document.createElement("span");
        b.className = "badge badge-ok";
        b.textContent = tr("master_badge");
        right.appendChild(b);
      } else if (file.is_hardlink) {
        const b = document.createElement("span");
        b.className = "badge badge-muted";
        b.textContent = tr("hardlink_badge");
        right.appendChild(b);
      } else {
        const label = document.createElement("label");
        label.className = "checkbox-inline";
        const cb = document.createElement("input");
        cb.type = "checkbox";
        cb.checked = file.selected_for_trash;
        cb.addEventListener("change", async () => {
          const updated = await tauriInvoke("toggle_duplicate_trash", {
            groupIndex: group.group_index,
            fileIndex: file.file_index,
            selected: cb.checked,
          });
          renderDuplicates(updated);
        });
        const txt = document.createElement("span");
        txt.textContent = "Trash";
        label.append(cb, txt);
        right.appendChild(label);
      }

      row.append(left, right);
      card.appendChild(row);
    }
    container.appendChild(card);
  }
}

async function refreshHistory() {
  const [batches, pending] = await Promise.all([
    tauriInvoke("list_history_batches"),
    tauriInvoke("get_pending_operations"),
  ]);

  const banner = el("pending-banner");
  const pendingSection = el("history-pending-section");
  if (pending.length > 0) {
    banner.classList.remove("hidden");
    el("pending-message").textContent = `${pending.length} operasi berstatus Pending perlu diperiksa.`;
    pendingSection.classList.remove("hidden");
    pendingSection.innerHTML = `<div class="banner banner-warn"><strong>Pending (${pending.length}):</strong> ${pending.map((p) => escapeHtml(p.from)).join(", ")}</div>`;
  } else {
    banner.classList.add("hidden");
    pendingSection.classList.add("hidden");
  }

  const list = el("history-list");
  list.innerHTML = "";
  for (const batch of batches) {
    const row = document.createElement("div");
    row.className = "dup-group row space-between";
    const info = document.createElement("div");
    const dt = new Date(batch.created_at * 1000).toLocaleString();
    info.innerHTML = `<strong>Batch #${batch.id} · ${escapeHtml(batch.kind)}</strong><div class="muted-line">${escapeHtml(dt)} · ${escapeHtml(batch.summary ?? "")}</div>`;

    const actions = document.createElement("div");
    actions.className = "row gap-sm";
    const btnDetail = document.createElement("button");
    btnDetail.className = "btn btn-secondary btn-sm";
    btnDetail.textContent = tr("detail_btn");
    btnDetail.addEventListener("click", async () => {
      const ops = await tauriInvoke("get_batch_detail", { batchId: batch.id });
      el("modal-batch-title").textContent = `Batch #${batch.id}`;
      el("modal-batch-body").innerHTML = ops
        .map((o) => `<div>[${escapeHtml(o.status)}] ${escapeHtml(o.op)}: <code>${escapeHtml(o.from)}</code> → <code>${escapeHtml(o.to ?? "-")}</code> ${escapeHtml(o.error ?? "")}</div>`)
        .join("");
      el("modal-batch").classList.remove("hidden");
    });

    const btnUndo = document.createElement("button");
    btnUndo.className = "btn btn-primary btn-sm";
    btnUndo.textContent = tr("undo_btn");
    btnUndo.addEventListener("click", async () => {
      await tauriInvoke("undo_batch", { batchId: batch.id });
      await refreshHistory();
    });

    actions.append(btnDetail, btnUndo);
    row.append(info, actions);
    list.appendChild(row);
  }
}

async function startScanFlow() {
  if (appModel.folders.length === 0) return;

  const warnings = await tauriInvoke("check_scan_warnings", { roots: appModel.folders });
  if (warnings.length > 0) {
    el("modal-warning-list").innerHTML = warnings
      .map((w) => `<li><strong>${escapeHtml(w.kind)}</strong>: ${escapeHtml(w.path)} — ${escapeHtml(w.message)}</li>`)
      .join("");
    el("modal-warning").classList.remove("hidden");
    return;
  }

  await dispatchScan();
}

async function dispatchScan() {
  el("progress-area").classList.remove("hidden");
  el("progress-bar").style.width = "15%";
  el("btn-pause").classList.remove("hidden");
  el("btn-resume").classList.add("hidden");

  await tauriInvoke("start_scan", {
    req: {
      roots: appModel.folders,
      min_size: Number(el("select-min-size").value),
      exclude_patterns: splitCsv(el("input-exclude").value),
      extensions: splitCsv(el("input-extensions").value),
      include_subfolders: el("chk-subfolders").checked,
      follow_symlinks: el("chk-symlinks").checked,
    },
  });
}

function wireEvents() {
  for (const tabBtn of document.querySelectorAll(".tab-btn")) {
    tabBtn.addEventListener("click", () => {
      const target = tabBtn.getAttribute("data-tab");
      document.querySelectorAll(".tab-btn").forEach((b) => b.classList.remove("active"));
      document.querySelectorAll(".tab-panel").forEach((p) => p.classList.remove("active"));
      tabBtn.classList.add("active");
      el(`tab-${target}`).classList.add("active");
      if (target === "history") refreshHistory();
    });
  }

  el("btn-view-pending").addEventListener("click", () => {
    document.querySelector('[data-tab="history"]').click();
  });

  el("btn-theme").addEventListener("click", async () => {
    const next = appModel.theme === "light" ? "dark" : "light";
    applyTheme(next);
    const cur = await tauriInvoke("get_settings");
    await tauriInvoke("update_settings", { settings: { ...cur, theme: next } });
  });

  el("settings-theme").addEventListener("change", async (e) => {
    applyTheme(e.target.value);
    const cur = await tauriInvoke("get_settings");
    await tauriInvoke("update_settings", { settings: { ...cur, theme: e.target.value } });
  });

  el("btn-lang").addEventListener("click", async () => {
    appModel.lang = appModel.lang === "id" ? "en" : "id";
    applyTranslations();
    const cur = await tauriInvoke("get_settings");
    await tauriInvoke("update_settings", { settings: { ...cur, language: appModel.lang } });
  });

  el("settings-lang").addEventListener("change", async (e) => {
    appModel.lang = e.target.value;
    applyTranslations();
    const cur = await tauriInvoke("get_settings");
    await tauriInvoke("update_settings", { settings: { ...cur, language: appModel.lang } });
  });

  el("btn-pick-folders").addEventListener("click", async () => {
    const picked = await tauriOpenDialog({ directory: true, multiple: true });
    if (Array.isArray(picked)) {
      for (const p of picked) {
        if (!appModel.folders.includes(p)) appModel.folders.push(p);
      }
      renderFolderChips();
    } else if (typeof picked === "string" && !appModel.folders.includes(picked)) {
      appModel.folders.push(picked);
      renderFolderChips();
    }
  });

  el("btn-clear-folders").addEventListener("click", () => {
    appModel.folders = [];
    renderFolderChips();
  });

  el("btn-pick-target").addEventListener("click", async () => {
    const picked = await tauriOpenDialog({ directory: true, multiple: false });
    if (typeof picked === "string") el("input-target-root").value = picked;
  });

  el("btn-scan").addEventListener("click", startScanFlow);
  el("btn-warn-cancel").addEventListener("click", () => el("modal-warning").classList.add("hidden"));
  el("btn-warn-continue").addEventListener("click", async () => {
    el("modal-warning").classList.add("hidden");
    await dispatchScan();
  });

  el("btn-pause").addEventListener("click", async () => {
    await tauriInvoke("pause_scan");
    el("btn-pause").classList.add("hidden");
    el("btn-resume").classList.remove("hidden");
  });
  el("btn-resume").addEventListener("click", async () => {
    await tauriInvoke("resume_scan");
    el("btn-resume").classList.add("hidden");
    el("btn-pause").classList.remove("hidden");
  });
  el("btn-cancel").addEventListener("click", async () => {
    await tauriInvoke("cancel_scan");
  });

  const buildOrganizeReq = () => {
    const regexEnabled = el("chk-regex-enable").checked;
    const pat = el("input-regex-pattern").value.trim();
    const targetTmpl = el("input-regex-target").value.trim();
    const regexRules = regexEnabled && pat && targetTmpl
      ? [{ id: "ui_regex", pattern: pat, target_template: targetTmpl }]
      : [];
    return {
      target_root: el("input-target-root").value,
      by_category: el("chk-by-category").checked,
      by_date: el("chk-by-date").checked,
      date_source: el("select-date-source").value,
      date_format: el("select-date-format").value,
      custom_template: el("input-template").value || null,
      regex_rules: regexRules,
    };
  };

  el("btn-preview").addEventListener("click", async () => {
    const slice = await tauriInvoke("preview_organize", { req: buildOrganizeReq() });
    updatePreviewHeader(slice);
    previewTable.setTotal(slice.total);
  });

  el("btn-select-all").addEventListener("click", async () => {
    const slice = await tauriInvoke("set_all_organize_rows", { selected: true });
    updatePreviewHeader(slice);
    await previewTable.render();
  });
  el("btn-deselect-all").addEventListener("click", async () => {
    const slice = await tauriInvoke("set_all_organize_rows", { selected: false });
    updatePreviewHeader(slice);
    await previewTable.render();
  });

  el("btn-dry-run").addEventListener("click", async () => {
    const summary = await tauriInvoke("execute_organize", {
      dryRun: true,
      acknowledgedLargeBatch: false,
    });
    showExecutionSummary("organizer-result", summary);
  });

  el("btn-execute-organize").addEventListener("click", async () => {
    const info = await tauriInvoke("get_organize_confirmation");
    showConfirmModal(info, async (ack) => {
      const summary = await tauriInvoke("execute_organize", {
        dryRun: false,
        acknowledgedLargeBatch: ack,
      });
      showExecutionSummary("organizer-result", summary);
    });
  });

  el("chk-confirm-ack").addEventListener("change", (e) => {
    el("btn-confirm-proceed").disabled = !e.target.checked;
  });
  el("btn-confirm-cancel").addEventListener("click", () => el("modal-confirm").classList.add("hidden"));
  el("btn-confirm-proceed").addEventListener("click", async () => {
    const ack = el("chk-confirm-ack").checked;
    el("modal-confirm").classList.add("hidden");
    if (appModel.pendingConfirmAction) {
      await appModel.pendingConfirmAction(ack);
      appModel.pendingConfirmAction = null;
    }
  });

  const buildDedupReq = () => ({
    match_mode: el("select-match-mode").value,
    priority_folders: splitCsv(el("input-priority-folders").value),
    deprioritized_folders: [],
    use_created_time: false,
    preferred_name_patterns: [],
    avoid_name_patterns: splitCsv(el("input-avoid-patterns").value),
    prefer_shorter_path: false,
  });

  const exportReport = async (kind, format) => {
    const ext = format === "csv" ? "csv" : "json";
    const picked = await tauriSaveDialog({
      defaultPath: `sfo-${kind}-report.${ext}`,
      filters: [{ name: format.toUpperCase(), extensions: [ext] }],
    });
    if (typeof picked === "string" && picked) {
      await tauriInvoke("export_report_to_file", { kind, format, outputPath: picked });
    }
  };

  el("btn-export-org-csv").addEventListener("click", () => exportReport("organize", "csv"));
  el("btn-export-org-json").addEventListener("click", () => exportReport("organize", "json"));
  el("btn-export-dup-csv").addEventListener("click", () => exportReport("duplicates", "csv"));
  el("btn-export-dup-json").addEventListener("click", () => exportReport("duplicates", "json"));

  const refreshProfiles = async () => {
    const profiles = await tauriInvoke("list_profiles");
    const select = el("select-profile");
    select.innerHTML = "";
    for (const p of profiles) {
      const opt = document.createElement("option");
      opt.value = p.name;
      opt.textContent = p.name;
      select.appendChild(opt);
    }
  };

  el("btn-save-profile").addEventListener("click", async () => {
    const name = el("input-profile-name").value.trim() || el("select-profile").value;
    if (!name) return;
    await tauriInvoke("save_profile", {
      name,
      req: buildOrganizeReq(),
    });
    await refreshProfiles();
  });

  el("btn-load-profile").addEventListener("click", async () => {
    const name = el("select-profile").value;
    if (!name) return;
    const profile = await tauriInvoke("load_profile", { name });
    el("input-profile-name").value = profile.name;
    el("chk-by-category").checked = profile.rules.by_category;
    el("chk-by-date").checked = profile.rules.by_date;
    el("select-date-source").value = profile.rules.date_source;
    el("select-date-format").value = profile.rules.date_format;
    el("input-template").value = profile.rules.custom_template ?? "";
    const firstRegex = profile.rules.regex_rules?.[0];
    el("chk-regex-enable").checked = Boolean(firstRegex);
    el("input-regex-pattern").value = firstRegex?.pattern ?? "";
    el("input-regex-target").value = firstRegex?.target_template ?? "";
  });

  el("btn-rename-profile").addEventListener("click", async () => {
    const oldName = el("select-profile").value;
    const newName = el("input-profile-name").value.trim();
    if (!oldName || !newName) return;
    await tauriInvoke("rename_profile", { oldName, newName });
    await refreshProfiles();
  });

  el("btn-delete-profile").addEventListener("click", async () => {
    const name = el("select-profile").value;
    if (!name) return;
    await tauriInvoke("delete_profile", { name });
    await refreshProfiles();
  });

  el("btn-export-profile").addEventListener("click", async () => {
    const name = el("select-profile").value;
    if (!name) return;
    const jsonStr = await tauriInvoke("export_profile", { name });
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(jsonStr);
    }
  });

  el("btn-import-profile").addEventListener("click", async () => {
    const jsonStr = window.prompt("Tempel JSON profile:");
    if (!jsonStr) return;
    await tauriInvoke("import_profile", { jsonStr });
    await refreshProfiles();
  });

  appModel.refreshProfiles = refreshProfiles;

  el("btn-find-dups").addEventListener("click", async () => {
    const slice = await tauriInvoke("run_dedup", { req: buildDedupReq() });
    renderDuplicates(slice);
  });
  el("btn-auto-master").addEventListener("click", async () => {
    const slice = await tauriInvoke("auto_select_masters", { req: buildDedupReq() });
    renderDuplicates(slice);
  });
  el("btn-trash-dups").addEventListener("click", async () => {
    const info = await tauriInvoke("get_dedup_confirmation");
    showConfirmModal(info, async (ack) => {
      const summary = await tauriInvoke("execute_dedup_trash", {
        dryRun: false,
        acknowledgedLargeBatch: ack,
      });
      showExecutionSummary("dedup-result", summary);
    });
  });

  el("btn-find-similar").addEventListener("click", async () => {
    const groups = await tauriInvoke("find_similar_images", {
      maxDistance: 8,
      req: buildDedupReq(),
    });
    el("dedup-summary").textContent = `${groups.length} grup gambar mirip (pHash)`;
    const container = el("dedup-groups");
    container.innerHTML = "";
    for (const g of groups) {
      const card = document.createElement("div");
      card.className = "dup-group stack";
      card.innerHTML = `<strong>pHash ${escapeHtml(g.representative_phash)} · ${g.files.length} gambar</strong>` +
        g.files.map((f) => `<div class="dup-file-row"><span class="ellipsis">${escapeHtml(f.path)}</span><span class="badge ${f.is_master ? "badge-ok" : "badge-muted"}">${f.is_master ? tr("master_badge") : `dist=${f.distance}`}</span></div>`).join("");
      container.appendChild(card);
    }
  });

  el("btn-hardlink-dups").addEventListener("click", () => {
    el("chk-hardlink-ack").checked = false;
    el("btn-hardlink-proceed").disabled = true;
    el("modal-hardlink").classList.remove("hidden");
  });
  el("chk-hardlink-ack").addEventListener("change", (e) => {
    el("btn-hardlink-proceed").disabled = !e.target.checked;
  });
  el("btn-hardlink-cancel").addEventListener("click", () => {
    el("modal-hardlink").classList.add("hidden");
  });
  el("btn-hardlink-proceed").addEventListener("click", async () => {
    el("modal-hardlink").classList.add("hidden");
    const summary = await tauriInvoke("execute_dedup_hardlink", {
      dryRun: false,
      confirmedHardlinkWarning: true,
    });
    showExecutionSummary("dedup-result", summary);
  });

  el("btn-check-updates").addEventListener("click", async () => {
    el("update-status").textContent = "...";
    try {
      const ver = await tauriInvoke("check_for_updates");
      el("update-status").textContent = ver ? `Tersedia versi baru: ${ver}` : "Aplikasi sudah mutakhir.";
    } catch (err) {
      el("update-status").textContent = String(err);
    }
  });

  el("btn-refresh-history").addEventListener("click", refreshHistory);
  el("btn-batch-close").addEventListener("click", () => el("modal-batch").classList.add("hidden"));
  el("btn-clear-history").addEventListener("click", async () => {
    await tauriInvoke("clear_history");
    await refreshHistory();
  });
}

async function init() {
  wireEvents();

  if (window.__TAURI__) {
    await tauriListen("sfo://event", ({ payload }) => {
      if (payload.type === "ScanProgress") {
        const p = payload.payload;
        el("progress-status").textContent = `${p.files_scanned} file (${formatBytes(p.total_bytes)})`;
        el("progress-rate").textContent = `${Math.round(p.files_per_sec)} file/dtk`;
        el("progress-bar").style.width = p.finished ? "100%" : "65%";
      } else if (payload.type === "CancelPending") {
        el("progress-status").textContent = tr("completing_current");
      } else if (payload.type === "ScanFinished") {
        const s = payload.payload;
        el("progress-bar").style.width = "100%";
        el("progress-status").textContent = `${s.cancelled ? tr("status_cancelled") : tr("status_done")} · ${s.files_scanned} file`;
      }
    });

    const [settings, blacklist] = await Promise.all([
      tauriInvoke("get_settings"),
      tauriInvoke("get_system_blacklist"),
    ]);

    applyTheme(settings.theme);
    appModel.lang = settings.language;
    applyTranslations();

    el("blacklist-list").innerHTML = blacklist.map((b) => `<li>${escapeHtml(b)}</li>`).join("");
    await Promise.all([refreshHistory(), appModel.refreshProfiles?.()]);
  } else {
    applyTranslations();
  }
}

init();
