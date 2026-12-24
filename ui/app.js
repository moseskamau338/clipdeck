const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const dialog = window.__TAURI__.dialog;

const $ = (s) => document.querySelector(s);
const MEDIA_EXT = ["mp4", "mov", "m4v", "mkv", "webm", "avi", "wmv", "flv", "mpg", "mpeg", "ts", "mts", "m2ts", "3gp", "ogv", "mp3", "m4a", "wav", "flac", "ogg", "opus", "aac", "wma"];

const store = {
  get: (k, d) => localStorage.getItem(k) ?? d,
  set: (k, v) => localStorage.setItem(k, v),
};

const state = {
  info: null,
  mode: store.get("mode", "video"),
  height: store.get("height", "1080"),
  afmt: store.get("afmt", "m4a"),
  dir: store.get("dir", ""),
  cdest: store.get("cdest", "same"),
  queue: [],
  running: false,
  seq: 0,
  deps: null,
};

/* ---------- helpers ---------- */
const fmtDur = (s) => {
  if (s == null) return "";
  s = Math.round(s);
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), sec = s % 60;
  const p = (n) => String(n).padStart(2, "0");
  return h ? `${h}:${p(m)}:${p(sec)}` : `${m}:${p(sec)}`;
};
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
const basename = (p) => p.split(/[\\/]/).pop();

function segment(el, value, onChange) {
  const set = (v) => el.querySelectorAll("button").forEach((b) => b.classList.toggle("is-on", b.dataset.v === v));
  set(value);
  el.addEventListener("click", (e) => {
    const b = e.target.closest("button");
    if (!b) return;
    e.preventDefault();
    set(b.dataset.v);
    onChange(b.dataset.v);
  });
}

/* ---------- tabs ---------- */
function showTab(name) {
  document.querySelectorAll(".tab").forEach((t) => {
    const on = t.dataset.tab === name;
    t.classList.toggle("is-active", on);
    t.setAttribute("aria-selected", on);
  });
  $("#panel-download").hidden = name !== "download";
  $("#panel-convert").hidden = name !== "convert";
}
document.querySelectorAll(".tab").forEach((t) => t.addEventListener("click", () => showTab(t.dataset.tab)));

/* ---------- dependencies ---------- */
async function refreshDeps() {
  const d = (state.deps = await invoke("check_deps"));
  $("#deps").innerHTML = [
    ["yt-dlp", d.ytdlp, ""],
    ["ffmpeg", d.ffmpeg, ""],
    ["aria2", d.aria2, "opt"],
  ].map(([n, ok, opt]) => `<li class="${ok ? "ok" : opt}" title="${ok ? "installed" : opt ? "optional — speeds up downloads" : "missing"}">${n}</li>`).join("");

  const missing = [!d.ytdlp && "yt-dlp", !d.ffmpeg && "ffmpeg"].filter(Boolean);
  $("#banner").hidden = missing.length === 0;
  $("#banner-text").textContent = `Clipdeck needs ${missing.join(" and ")} to work. It can install them for you.`;
  $("#fetch-btn").disabled = !d.ytdlp;
  $("#update-btn").disabled = !d.ytdlp;
}

$("#install-btn").addEventListener("click", async (e) => {
  const b = e.currentTarget;
  b.disabled = true; b.classList.add("spin"); b.textContent = "Installing";
  try {
    await invoke("install_deps");
  } catch (err) {
    $("#banner-text").textContent = String(err);
  } finally {
    b.disabled = false; b.classList.remove("spin"); b.textContent = "Install missing tools";
    await refreshDeps();
  }
});

$("#update-btn").addEventListener("click", async (e) => {
  const b = e.currentTarget;
  b.disabled = true; b.classList.add("spin"); b.textContent = "Updating";
  try {
    const msg = await invoke("update_ytdlp");
    b.textContent = "Up to date";
    b.title = msg;
  } catch (err) {
    b.textContent = "Update failed";
    b.title = String(err);
  } finally {
    b.classList.remove("spin");
    setTimeout(() => { b.disabled = false; b.textContent = "Update yt-dlp"; }, 2500);
  }
});

/* ---------- fetch ---------- */
$("#url-form").addEventListener("submit", async (e) => {
  e.preventDefault();
  const url = $("#url").value.trim();
  if (!url) return;
  const b = $("#fetch-btn");
  b.disabled = true; b.classList.add("spin");
  $("#preview").hidden = false;
  $("#preview").innerHTML = `<p class="meta">Looking up…</p>`;
  $("#options").hidden = true;
  try {
    state.info = await invoke("fetch_info", { url });
    renderPreview(url);
    $("#options").hidden = false;
  } catch (err) {
    state.info = null;
    $("#preview").innerHTML = `<p class="err-inline meta" style="color:var(--bad);white-space:pre-wrap">${esc(err)}</p>`;
  } finally {
    b.disabled = false; b.classList.remove("spin");
  }
});

function renderPreview(url) {
  const info = state.info;
  if (info.kind === "video") {
    const e = info.entry;
    $("#preview").innerHTML = `
      <div class="vcard">
        <div class="thumb">${e.thumbnail ? `<img src="${esc(e.thumbnail)}" alt="">` : ""}${e.duration ? `<span class="dur">${fmtDur(e.duration)}</span>` : ""}</div>
        <div><h4>${esc(e.title)}</h4><div class="meta">${esc(info.channel ?? "")}</div></div>
      </div>`;
    return;
  }
  const wanted = new URL(url, "https://x").searchParams.get("v");
  const hasWanted = wanted && info.entries.some((e) => e.id === wanted);
  $("#preview").innerHTML = `
    <div class="plist-head">
      <h4>${esc(info.title)}</h4>
      <span class="meta" id="sel-count"></span>
      <button class="link" id="sel-all">All</button><button class="link" id="sel-none">None</button>
    </div>
    <ul class="plist">${info.entries.map((e, i) => `
      <li><label>
        <input type="checkbox" data-i="${i}" ${!hasWanted || e.id === wanted ? "checked" : ""}>
        <span class="n">${String(i + 1).padStart(2, "0")}</span>
        <span class="t">${esc(e.title)}</span>
        <span class="d">${fmtDur(e.duration)}</span>
      </label></li>`).join("")}
    </ul>`;
  const boxes = () => [...$("#preview").querySelectorAll("input[type=checkbox]")];
  const count = () => ($("#sel-count").textContent = `${boxes().filter((b) => b.checked).length} / ${boxes().length}`);
  $("#preview").addEventListener("change", count);
  $("#sel-all").onclick = () => { boxes().forEach((b) => (b.checked = true)); count(); };
  $("#sel-none").onclick = () => { boxes().forEach((b) => (b.checked = false)); count(); };
  count();
}

/* ---------- options ---------- */
function updateOptionsUi() {
  $("#row-res").hidden = state.mode !== "video";
  $("#row-audio").hidden = state.mode !== "audio";
  $("#format-hint").textContent = state.mode === "video"
    ? "MP4 · H.264 + AAC · fast-start — plays in PowerPoint, Keynote & Google Slides"
    : state.afmt === "mp3" ? "MP3 · highest quality VBR" : "M4A · AAC — best for Keynote & PowerPoint";
}
segment($("#mode"), state.mode, (v) => { state.mode = v; store.set("mode", v); updateOptionsUi(); });
segment($("#height"), state.height, (v) => { state.height = v; store.set("height", v); });
segment($("#afmt"), state.afmt, (v) => { state.afmt = v; store.set("afmt", v); updateOptionsUi(); });
segment($("#cdest"), state.cdest, (v) => { state.cdest = v; store.set("cdest", v); });

function renderDir() { $("#dir").textContent = state.dir; $("#dir-btn").title = state.dir; }
$("#dir-btn").addEventListener("click", async () => {
  const picked = await dialog.open({ directory: true, defaultPath: state.dir || undefined });
  if (picked) { state.dir = picked; store.set("dir", picked); renderDir(); }
});

$("#download-btn").addEventListener("click", () => {
  const info = state.info;
  if (!info) return;
  let entries;
  if (info.kind === "video") entries = [info.entry];
  else {
    entries = [...$("#preview").querySelectorAll("input[type=checkbox]:checked")].map((b) => info.entries[+b.dataset.i]);
    if (!entries.length) return;
  }
  const res = state.height ? (state.height === "2160" ? "4K" : `${state.height}p`) : "best";
  for (const e of entries) {
    enqueue({
      kind: "download",
      title: e.title,
      sub: state.mode === "video" ? `MP4 · ${res}` : state.afmt.toUpperCase(),
      job: {
        url: e.url,
        mode: state.mode,
        height: state.mode === "video" && state.height ? Number(state.height) : null,
        audio_format: state.afmt,
        out_dir: state.dir,
      },
    });
  }
});

/* ---------- convert ---------- */
async function addFiles(paths) {
  const files = paths.filter((p) => MEDIA_EXT.includes(p.split(".").pop().toLowerCase()));
  if (!files.length) return;
  showTab("convert");
  for (const p of files) {
    enqueue({
      kind: "convert",
      title: basename(p),
      sub: "→ MP4 · H.264 + AAC",
      path: p,
      outDir: state.cdest === "dir" ? state.dir : null,
    });
  }
}

$("#drop").addEventListener("click", async () => {
  const picked = await dialog.open({ multiple: true, filters: [{ name: "Video & audio", extensions: MEDIA_EXT }] });
  if (picked) addFiles(Array.isArray(picked) ? picked : [picked]);
});

window.__TAURI__.webview.getCurrentWebview().onDragDropEvent((e) => {
  const t = e.payload.type;
  $("#dropveil").hidden = !(t === "enter" || t === "over");
  $("#drop").classList.toggle("is-over", t === "enter" || t === "over");
  if (t === "drop") addFiles(e.payload.paths || []);
});

/* ---------- queue ---------- */
function enqueue(item) {
  item.id = `j${Date.now().toString(36)}${state.seq++}`;
  item.n = state.queue.length + 1;
  item.status = "waiting";
  item.percent = 0;
  state.queue.push(item);
  $("#queue-list").insertAdjacentHTML("beforeend", `
    <li class="item waiting" id="${item.id}">
      <span class="idx">${String(item.n).padStart(2, "0")}</span>
      <span class="title" title="${esc(item.title)}">${esc(item.title)}</span>
      <div class="act"></div>
      <div class="sub"></div>
      <div class="bar"><i></i></div>
    </li>`);
  renderItem(item);
  pump();
}

function renderItem(it) {
  const el = document.getElementById(it.id);
  if (!el) return;
  el.className = `item ${it.status}${it.status === "converting" && it.percent == null ? " indeterminate" : ""}`;
  const label = {
    waiting: "queued",
    downloading: "downloading",
    converting: it.message || "converting",
    done: "saved",
    error: "failed",
    cancelled: "cancelled",
  }[it.status];
  const bits = [it.sub, `<span class="${it.status === "done" ? "status-done" : ""}">${esc(label)}</span>`];
  if (it.percent != null && (it.status === "downloading" || it.status === "converting")) bits.push(`${it.percent.toFixed(0)}%`);
  if (it.speed && it.status === "downloading") bits.push(esc(it.speed));
  if (it.eta && it.status === "downloading") bits.push(`eta ${esc(it.eta)}`);
  el.querySelector(".sub").innerHTML = bits.map((b) => `<span>${b}</span>`).join("");
  el.querySelector(".bar i").style.width = `${it.status === "done" ? 100 : it.percent ?? 0}%`;

  const act = el.querySelector(".act");
  if (it.status === "done") act.innerHTML = `<button title="Show in folder" data-a="reveal">↗</button>`;
  else if (it.status === "error" || it.status === "cancelled") act.innerHTML = `<button title="Retry" data-a="retry">↻</button><button title="Remove" data-a="remove">×</button>`;
  else act.innerHTML = `<button title="Cancel" data-a="cancel">×</button>`;

  let err = el.querySelector(".err");
  if (it.status === "error") {
    if (!err) { err = document.createElement("pre"); err.className = "err"; el.appendChild(err); }
    err.textContent = it.message;
  } else if (err) err.remove();
  updateCount();
}

function updateCount() {
  const q = state.queue;
  const done = q.filter((i) => i.status === "done").length;
  const active = q.filter((i) => ["waiting", "downloading", "converting"].includes(i.status)).length;
  $("#count").textContent = q.length ? `${done} done · ${active} left` : "empty";
  $("#empty").hidden = q.length > 0;
  $("#clear-btn").hidden = !q.some((i) => ["done", "cancelled"].includes(i.status));
}

$("#queue-list").addEventListener("click", async (e) => {
  const b = e.target.closest("button[data-a]");
  if (!b) return;
  const it = state.queue.find((i) => i.id === b.closest(".item").id);
  if (!it) return;
  switch (b.dataset.a) {
    case "reveal": invoke("reveal", { path: it.path }); break;
    case "cancel":
      if (it.status === "waiting") { it.status = "cancelled"; renderItem(it); }
      else invoke("cancel_job", { id: it.id });
      break;
    case "retry": it.status = "waiting"; it.percent = 0; it.message = null; renderItem(it); pump(); break;
    case "remove": removeItem(it); break;
  }
});

function removeItem(it) {
  state.queue = state.queue.filter((i) => i !== it);
  document.getElementById(it.id)?.remove();
  updateCount();
}
$("#clear-btn").addEventListener("click", () => {
  state.queue.filter((i) => ["done", "cancelled"].includes(i.status)).forEach(removeItem);
});

listen("progress", ({ payload: p }) => {
  const it = state.queue.find((i) => i.id === p.id);
  if (!it || ["done", "error", "cancelled"].includes(it.status)) return;
  if (p.stage === "done" || p.stage === "error" || p.stage === "cancelled") return; // settled by pump()
  it.status = p.stage;
  if (p.stage !== "converting" || p.percent != null) it.percent = p.percent;
  it.speed = p.speed; it.eta = p.eta;
  if (p.message) it.message = p.message;
  renderItem(it);
});

async function pump() {
  if (state.running) return;
  state.running = true;
  try {
    let it;
    while ((it = state.queue.find((i) => i.status === "waiting"))) {
      it.status = it.kind === "download" ? "downloading" : "converting";
      it.percent = it.kind === "download" ? 0 : null;
      renderItem(it);
      try {
        it.path = it.kind === "download"
          ? await invoke("start_download", { id: it.id, job: it.job })
          : await invoke("convert_file", { id: it.id, path: it.path, outDir: it.outDir });
        it.status = "done";
        it.message = null;
      } catch (err) {
        it.status = String(err) === "Cancelled" ? "cancelled" : "error";
        it.message = String(err);
      }
      renderItem(it);
    }
  } finally {
    state.running = false;
  }
}

/* ---------- boot ---------- */
(async () => {
  if (!state.dir) { state.dir = await invoke("default_dir"); store.set("dir", state.dir); }
  renderDir();
  updateOptionsUi();
  updateCount();
  await refreshDeps();
  $("#url").focus();
})();
