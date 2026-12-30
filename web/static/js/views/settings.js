"use strict";
// PCs, Settings and help pages.

async function viewPcs([name] = []) {
  await loadPcs();
  drawHeader();
  const playing = (p) => state.live.find((l) => l.name === p.name);
  return {
    title: "PCs",
    html: `${pageHead("PCs", name ? '<a href="#/pcs">All PCs</a>' : "")}${state.pcs.length ? `<div id="pcs"></div><section class="panel section prose"><h2 class="mt-0">Add another PC</h2>${addPcSteps()}</section>` : nothing("")}`,
    mount() {
      if (!state.pcs.length) return;
      dataTable(document.getElementById("pcs"), { rows: state.pcs.filter(p => !name || p.name === name), key: "last", cols: [
        { k: "name", label: "Name", l: true }, { k: "status", label: "Now", l: true, v: (p) => (playing(p) ? 1 : 0), html: (p) => (playing(p) ? `<span class="rating smooth">Playing ${esc(playing(p).now.game)}</span>` : `<span class="muted">Not playing</span>`) },
        { k: "last", label: "Last recording", html: (p) => (p.matches ? when(p.last) : "–") }, { k: "matches", label: "Recordings" }, { k: "gpu", label: "GPU", l: true, opt: true, html: (p) => esc(p.gpu || "–") }, { k: "cpu", label: "CPU", l: true, opt: true, html: (p) => esc(p.cpu || "–") }] });
    },
  };
}

const UPDATE_STATES = { checking: "Checking for a new version, and installing it if there is one.", current: "Already up to date.", updated: "Installed a new version.",
  offline: "The download failed. Check the server’s internet connection.", failed: "The update failed. The updater’s log on the server says why.",
  reverted: "The new version didn’t start, so the previous one is back.", waiting: "The newest version didn’t start earlier, so it’s waiting for another." };
function updateState(u) {
  if (u.requested) return "Starting…";
  if (u.state === "current" && u.update) return "The signed container release does not offer a newer dashboard image yet.";
  return Object.hasOwn(UPDATE_STATES, u.state) ? `${UPDATE_STATES[u.state]}${u.state !== "checking" && u.at ? ` <span class="muted">${when(u.at)}</span>` : ""}` : "Not checked yet.";
}
const updateBusy = (u) => u.available && (u.requested || u.state === "checking");
const updatesPanel = (u) => `<p>${u.version ? `This is PlayScope <b>${esc(u.version)}</b>.` : "This copy of PlayScope isn’t a published version."}${u.update ? ` <a href="${esc(u.update.url)}" target="_blank" rel="noopener">See what’s new in ${esc(u.update.version)}</a>` : ""}</p>
  ${u.available ? `<p><label class="check"><input type="checkbox" id="auto-update"${u.auto ? " checked" : ""}> Install new versions automatically, once a day</label></p>
    <p><button type="button" class="btn btn-primary" id="update-now"${updateBusy(u) ? " disabled" : ""}>Update now</button></p>
    <p role="status" id="update-state">${updateState(u)}</p>
    <p class="muted small">Matches and settings are kept. The dashboard is away for a few seconds while a new version starts.</p>`
  : `<p>Updates can’t be controlled from this page, because the updater isn’t running or is from an older setup. To add it, run the <a href="https://github.com/johnwatso/PlayScope#readme" target="_blank" rel="noopener">install command</a> on the server again. If you turned it off with <code>AUTO_UPDATE=0</code> or have a setup of your own, see <a href="https://github.com/johnwatso/PlayScope/blob/main/docs/dashboard.md#updates" target="_blank" rel="noopener">the guide</a>.</p>`}`;
/** Game artwork is a server setting, so it applies to every browser. GAME_ARTWORK=false on the server overrides it. */
const artworkPanel = (a) => a.allowed
  ? `<p><label class="check"><input type="checkbox" id="game-artwork"${a.on ? " checked" : ""}> Show game icons from Steam, and arena pictures on The Finals page</label></p>
    <p role="status" id="artwork-state" class="muted small">The server caches Steam’s square library-list icons, so browsers only contact this dashboard. When off, games show their initials and nothing is downloaded. This applies to everyone who uses this dashboard.</p>`
  : `<p>Game artwork is turned off on the server with <code>GAME_ARTWORK=false</code> in its <code>.env</code> file. Remove that line and run <code>docker compose up -d</code> to choose here instead.</p>`;
/** THE FINALS page. The key stays on the server: the browser only ever sends it. */
const finalsPanel = (f) => f.on
  ? `<p>Connected to finals.id as <b>${esc(f.player)}</b>. ${f.syncing ? "Reading matches now." : f.synced ? `${plural(f.matches, "match", "matches")} read, last checked ${ago(f.synced)}.` : ""} See them on <a href="#/finals">The Finals</a>.</p>
    ${f.error ? `<p class="note" role="alert">${esc(f.error)}</p>` : ""}
    <p><button type="button" class="btn btn-danger" id="finals-forget">Remove the key</button></p>
    <p role="status" id="finals-state" class="muted small">Removing the key also deletes the matches read from finals.id. Your recordings are kept.</p>`
  : `<p>Adds a page that shows the arena and mode of each match of THE FINALS, and your frame rate in each arena. PlayScope reads your matches from <a href="https://finals.id" target="_blank" rel="noopener">finals.id</a> and pairs them with recordings by time.</p>
    <form id="finals-form" class="finals-form"><label for="finals-key">Personal finals.id API key</label><span><input type="password" id="finals-key" autocomplete="off" spellcheck="false" placeholder="ftk_…" required> <button type="submit" class="btn btn-primary">Save</button></span></form>
    <p role="status" id="finals-state" class="muted small">Make a personal key while signed in to finals.id. It is kept on this server, used only to read your own matches, and never shown again. Arena pictures come from THE FINALS Wiki when game icons are on.</p>`;
function mountFinalsSettings() {
  const say = (text) => { const el = document.getElementById("finals-state"); if (el) el.textContent = text; };
  const send = async (body, busy) => {
    busy.disabled = true;
    say(body.key ? "Checking the key with finals.id…" : "Removing…");
    try {
      const r = await fetch("/api/finals", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });
      const j = await r.json();
      if (!r.ok) throw new Error(j.error);
      showFinals(j);
      await refresh();
    } catch (e) { say(e.message || "That didn’t work."); if (busy.isConnected) busy.disabled = false; }
  };
  const form = document.getElementById("finals-form"), forget = document.getElementById("finals-forget");
  if (form) form.onsubmit = (e) => { e.preventDefault(); send({ key: document.getElementById("finals-key").value }, form.querySelector("button")); };
  if (forget) forget.onclick = async () => {
    const ok = await confirmDialog({
      title: "Remove finals.id key?",
      message: "This disconnects THE FINALS integration and removes match history synced from finals.id. Your PlayScope recordings are kept.",
      confirmLabel: "Remove key",
      danger: true,
    });
    if (ok) send({ forget: true }, forget);
  };
}
const tokenListHtml = (tokens) => tokens.length
  ? `<div class="table in-panel mt-2"><table><thead><tr><th class="l">Label</th><th class="l">PC pin</th><th class="l">Last used</th><th class="l">Status</th><th></th></tr></thead><tbody>${tokens.map((t) => `<tr><td class="l" data-label="Label">${esc(t.label)}</td><td class="l" data-label="PC pin">${esc(t.pc || "Any")}</td><td class="l" data-label="Last used">${t.last_used_at ? when(t.last_used_at) : "Never"}</td><td class="l" data-label="Status">${t.revoked_at ? "Revoked" : "Active"}</td><td>${t.revoked_at ? "" : `<button type="button" class="btn btn-danger token-revoke" data-id="${esc(t.id)}" data-label="${esc(t.label)}">Revoke</button>`}</td></tr>`).join("")}</tbody></table></div>`
  : `<p class="muted small">No per-PC tokens created yet.</p>`;
const tokensPanel = (tokens) => `<p>Create per-PC or friend upload tokens for the dashboard’s proxied ingest endpoint (<code>${esc(location.origin)}/api/ingest</code>). Optionally pin a token to one PC name, and revoke it at any time without affecting other PCs.</p>
  <form id="token-form" class="finals-form mb-2">
    <input type="text" id="token-label" placeholder="Label (e.g. Alex’s PC)" required maxlength="64">
    <input type="text" id="token-pc" placeholder="Pin PC name (optional)" maxlength="64">
    <button type="submit" class="btn btn-primary">Create token</button>
  </form>
  <div id="token-created" class="note" hidden></div>
  <p role="status" id="token-state" class="muted small"></p>
  <div id="token-list">${tokenListHtml(tokens)}</div>`;
const notesPanel = () => `<p><label class="check"><input type="checkbox" id="show-notes"${state.showNotes ? " checked" : ""}> Show the Notes and tags section on match and play session pages</label></p>
  <p role="status" id="notes-state" class="muted small">Off by default. Turning it off hides the Notes and tags panel on recording pages; any saved notes and tags are kept.</p>`;
async function viewUpdates() {
  const [u, a, f, tokRes, authRes] = await Promise.all([
    api("/api/updates"), api("/api/artwork"), api("/api/finals/settings"),
    api("/api/tokens").catch(() => ({ tokens: [] })), api("/api/auth/status").catch(() => ({ enabled: false })),
  ]);
  const row = (title, desc, id, body) => `<div class="settings-row"><div class="settings-info"><h2>${title}</h2><p>${desc}</p></div><section class="panel prose"${id ? ` id="${id}"` : ""}>${body}</section></div>`;
  return {
    title: "Settings", page: "settings",
    html: `${pageHead("Settings", "Dashboard preferences, integrations and upload access.")}
      <div class="settings-list">
        ${row("Dashboard style", "Glass adds a soft gradient and floating sidebar. Classic keeps the original layout. Saved in this browser.", "dashboard-style", "")}
        ${row("Updates", "Dashboard version and automatic updates. The Windows app manages its own updates separately.", "updates", updatesPanel(u))}
        ${row("Game icons", "Server-cached Steam library icons and arena artwork for all viewers.", "artwork-settings", artworkPanel(a))}
        ${row("Notes and tags", "Optional annotations and custom tags on individual recording pages.", "notes-settings", notesPanel())}
        ${row("THE FINALS", "Connect your finals.id account to match arenas, modes and match results with telemetry.", "finals-settings", finalsPanel(f))}
        ${row("Upload tokens", "Issue and revoke scoped ingest tokens for gaming PCs without sharing your main write token.", "token-settings", tokensPanel(tokRes.tokens || []))}
        ${authRes.enabled ? row("Session", "Dashboard password protection is active on this browser.", "", `<p>Password protection is enabled on this dashboard.</p><p><button type="button" class="btn" id="auth-logout">Sign out</button></p>`) : ""}
      </div>`,
    mount() {
      const styleSwitch = document.getElementById("ui").cloneNode(true);
      styleSwitch.removeAttribute("id");
      bindStyleSwitch(styleSwitch);
      document.getElementById("dashboard-style").append(styleSwitch);
      mountFinalsSettings();
      const notesToggle = document.getElementById("show-notes");
      if (notesToggle) notesToggle.onchange = () => {
        state.showNotes = notesToggle.checked;
        store("showNotes", state.showNotes ? "on" : "off");
        const say = document.getElementById("notes-state");
        if (say) say.textContent = state.showNotes ? "Notes and tags will appear on recording pages." : "Notes and tags are hidden on recording pages.";
      };
      const logout = document.getElementById("auth-logout");
      if (logout) logout.onclick = async () => {
        await fetch("/api/auth/logout", { method: "POST", headers: { "Content-Type": "application/json" }, body: "{}" });
        location.href = "/login";
      };
      const bindRevoke = () => {
        document.querySelectorAll(".token-revoke").forEach((btn) => btn.onclick = async () => {
          const ok = await confirmDialog({
            title: "Revoke upload token?",
            message: `Revoke the token "${btn.dataset.label || btn.dataset.id}"? Any PC using it will stop uploading until configured with a new token.`,
            confirmLabel: "Revoke token",
            danger: true,
          });
          if (!ok) return;
          btn.disabled = true;
          await fetch(`/api/tokens/${encodeURIComponent(btn.dataset.id)}`, { method: "DELETE" });
          const updated = await api("/api/tokens").catch(() => ({ tokens: [] }));
          const list = document.getElementById("token-list");
          if (list) { list.innerHTML = tokenListHtml(updated.tokens || []); bindRevoke(); }
        });
      };
      bindRevoke();
      const tokForm = document.getElementById("token-form");
      if (tokForm) tokForm.onsubmit = async (e) => {
        e.preventDefault();
        const say = document.getElementById("token-state"), box = document.getElementById("token-created");
        say.textContent = "Creating token…";
        try {
          const r = await fetch("/api/tokens", { method: "POST", headers: { "Content-Type": "application/json" },
            body: JSON.stringify({ label: document.getElementById("token-label").value, pc: document.getElementById("token-pc").value }) });
          const j = await r.json();
          if (!r.ok) throw new Error(j.error);
          box.hidden = false;
          const ingestUrl = `${location.origin}/api/ingest`;
          const invite = connectLink({ url: ingestUrl, org: state.connect?.org || "home", bucket: state.connect?.bucket || "hopwatch", token: j.token }, location.origin);
          box.innerHTML = `<p><b>New token for ${esc(j.label)}</b> (shown once):</p><p><code class="code-wrap">${esc(j.token)}</code></p><p class="small muted">Upload URL: <code>${esc(ingestUrl)}</code></p><div class="controls mt-2"><a class="btn btn-primary" href="${esc(invite)}">Connect this PC</a><button type="button" class="btn" id="copy-invite">Copy invite link</button></div>`;
          const copyBtn = document.getElementById("copy-invite");
          if (copyBtn) copyBtn.onclick = async () => {
            try { await copyText(invite); say.textContent = "Invite link copied."; }
            catch { say.textContent = "Couldn’t copy invite link."; }
          };
          say.textContent = "Token created.";
          document.getElementById("token-label").value = "";
          document.getElementById("token-pc").value = "";
          const updated = await api("/api/tokens").catch(() => ({ tokens: [] }));
          const list = document.getElementById("token-list");
          if (list) { list.innerHTML = tokenListHtml(updated.tokens || []); bindRevoke(); }
        } catch (err) { say.textContent = err.message || "Couldn’t create token."; }
      };
      const art = document.getElementById("game-artwork");
      if (art) art.onchange = async () => {
        const state = document.getElementById("artwork-state");
        try {
          const r = await fetch("/api/artwork", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ on: art.checked }) });
          const j = await r.json();
          if (!r.ok) throw new Error(j.error);
          art.checked = j.on;
          state.textContent = j.on ? "Artwork is on. Thumbnails appear as pages load them." : "Artwork is off. Games show their initials.";
        } catch (e) { art.checked = !art.checked; state.textContent = e.message || "That didn’t work."; }
      };
      const box = document.getElementById("updates"), auto = document.getElementById("auto-update"), now = document.getElementById("update-now");
      if (!auto) return;
      const send = async (change) => {
        try {
          const r = await fetch("/api/updates", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(change) });
          const j = await r.json();
          if (!r.ok) throw new Error(j.error);
          await refresh();
        } catch (e) { auto.checked = u.auto; document.getElementById("update-state").textContent = e.message || "That didn’t work."; }
      };
      auto.onchange = () => send({ auto: auto.checked });
      now.onclick = () => { now.disabled = true; send({ now: true }).finally(() => { if (box.isConnected) now.disabled = false; }); };
      // Follow an update to its end. The dashboard doesn't answer while it is being replaced.
      const follow = async () => {
        if (!box.isConnected) return;
        let next;
        try { next = await api("/api/updates"); } catch { document.getElementById("update-state").textContent = "Restarting…"; setTimeout(follow, 3000); return; }
        if (!box.isConnected) return;
        if (next.version !== u.version) location.reload();
        else if (updateBusy(next)) { document.getElementById("update-state").innerHTML = updateState(next); setTimeout(follow, 3000); }
        else refresh();
      };
      if (updateBusy(u)) setTimeout(follow, 3000);
    },
  };
}

async function viewHelp() {
  return { title: "What the numbers mean", html: `<article class="prose"><h1>What the numbers mean</h1>
    <h2>Key moments</h2><p>Choose a time on a recording to zoom every chart around that second. The first moment has the longest flagged frame or network gap. PlayScope also checks for FPS falling by half against the previous five seconds. Up to three moments appear, spaced more than ten seconds apart. A likely CPU or GPU cause needs a matching busy-time jump on most stutters in that second.</p>
    <h2>Before and after</h2><p>Compare recordings or date ranges using the median of each metric. A trend label needs at least three readings per side, an 8% change and no overlap in the measured ranges. Other settings may also have changed.</p>
    <h2>Insights</h2><p>Each match page starts with a few sentences worked out from that match’s own figures: which part of the PC set the frame rate, high temperatures, an unstable connection, how steady frame times were, frame stutters, and FPS against the monitor’s refresh rate and FreeSync range. A sentence only appears when its data was recorded. The limits behind them, such as 85% busy or 100°C, are judgements.</p>
    <h2>Lag spikes</h2><p>During a match the game server sends your PC a steady stream of updates, usually dozens a second. A lag spike is a moment when that stream goes quiet for at least 150 milliseconds, and at least four times longer than the usual wait between updates. In the game it can look like rubber-banding, players skipping, or shots that don’t register.</p>
    <p>“Every 1m 12s” is how often they happened on average. At most one is counted per second. “Longest” is the longest the server was quiet for.</p>
    <p>Some gaps aren’t counted: the first and last 15 seconds of a match, moments when the server changes how often it sends updates (such as the end of a round), and moments when a frame hung on your PC in the same second. Those last ones are shown on the match page as “This PC froze”. The 150 millisecond limit is a judgement, so a spike won’t always be something you felt.</p>
    <h2>Connection</h2><p><b>Unstable</b> means at least 90 lag spikes an hour, or 2% estimated packet loss. <b>Some lag</b> means at least 30 lag spikes an hour, or 0.5% estimated packet loss. Anything less is <b>Smooth</b>. Matches under three minutes, or without second-by-second data, aren’t rated.</p>
    <p>PlayScope sees what arrives at your PC. It can’t tell whether the game server, your internet provider or your home network caused a problem. Spikes on every server point towards your side; spikes in one region point towards that region.</p>
    <h2>Lost packets and packet loss</h2><p>Updates that never arrived, estimated from gaps in the stream. Packet loss is the share of all updates that went missing. On the Servers page it only covers matches recorded by a recent version of the Windows app.</p>
    <h2>FPS, 1% low and 0.1% low</h2><p>The 1% low is the frame rate during the slowest 1% of a match. It shows stutter better than the average does. Over several matches, these are averages of each match’s figure, with longer matches counting for more.</p>
    <h2>Frame stutters</h2><p>A stutter is an unusually slow frame, separate from a network lag spike. Each frame counts once, so a burst can include several stutters. After 30 valid frames, the Windows app compares each frame with the median of up to 120 preceding frames. It must exceed 20 ms, 2.5 times that median and the median plus 8 ms.</p>
    <p>A likely GPU or CPU/game cause needs that part’s busy time in the same frame to exceed its own recent median by both 1.5 times and 4 ms. Both or neither means unclear. This is a heuristic, not proof. Rates use only the seconds in which frames were checked; missing capture is never treated as zero.</p>
    <p>Older matches show <b>Slow seconds (estimate)</b>, using their longest frame each second against recent average frame times. This counts seconds, cannot count individual stutters or their causes, and is kept separate in comparisons. Matches without enough frame data show Not recorded.</p>
    <h2>Display and sync</h2><p>Output resolution and refresh rate describe Windows’ mode on the game’s monitor. Game window size is its client area in physical pixels. Neither reveals internal render resolution, upscaling or graphics quality. The summary uses the most frequently sampled output configuration and flags changes; if its limit is reached, only the most frequently tracked settings are shown. Compare can filter on those captured settings before calculating averages.</p>
    <p>Windows HDR uses the newer display API where available. Legacy Advanced Color can also mean wide colour on an SDR display, so it is shown separately. Neither proves the game rendered HDR.</p>
    <p><b>FreeSync supported</b> and <b>enabled at recording start</b> are separate AMD driver readings. Missing APIs and ambiguous monitor matches stay unknown. <b>VRR active during gameplay</b> is not measured. G-Sync and other VRR readings are not available yet.</p>
    <p><b>Time inside the FreeSync range</b> adds individual captured frame times inside the monitor’s advertised range, with separate below/above shares and checked-time coverage. It does not use second-average FPS or treat missing readings as outside the range. Each long frame contributes at most one second. This is not proof of VRR activity: low frame rate compensation can work below the advertised range, and driver range overrides are not read.</p>
    <p><b>V-Sync request</b> uses the most common PresentMon SyncInterval each captured second: 0 requests off, 1 or more requests on. Changes between seconds can show mixed requests. Driver overrides can change the effective setting. <b>Frame rate limits</b> are not recorded and are never guessed from steady FPS.</p>
    <h2>Latency</h2><p><b>PC latency</b> is PresentMon’s estimate of how long your PC takes to turn input into a displayed frame. <b>Until displayed</b> and <b>display latency</b> cover only the last part of that, after the frame is handed over, so they’re much smaller. They’re different measurements and can’t be compared with each other.</p>
    <p>Click and keyboard measurements cover mouse and keyboard only, not controllers, and leave out part of the delay in your mouse and monitor. They can be thrown off by a few odd readings, so they’re shown for single matches and never averaged across them.</p>
    <h2>GPU busy</h2><p>The share of the time the graphics card was working on a frame, averaged over the matches shown.</p>
    <h2>Held back by</h2><p>If the GPU is busy for nearly all of each frame, it sets the frame rate, and lower graphics settings will help. If the CPU is, they mostly won’t.</p>
    <h2>Regions</h2><p>The map shows approximate hosting locations. The list includes regions without a map pin. Select a point in connection history to open its recording.</p><p>Regions come from the address ranges Google Cloud and Vultr publish, refreshed daily. That’s where the server is hosted, which may not match the region name your game shows.</p>
    <p>A region is called out on the Servers page only if it has at least 3 matches, 30 minutes and 2 sessions, loses at least 60 packets an hour, and loses at least 3 times as many as the best region for that game. It must still do so with its worst match left out.</p>
    <h2>Server advice</h2><p>Advice is about single server addresses. Many games hand you a new one each match, so “Collecting data” is normal. Judging one takes at least 3 measured matches, 15 minutes and 2 sessions.</p>
    <p><b>No repeated issues:</b> no match reached 1% packet loss. <b>Worth monitoring:</b> loss was seen, but not enough to blame this server.</p>
    <p><b>Explore alternatives</b> needs at least 5 matches and 30 minutes with a packet loss percentage, covering 80% of the time played there. Two-thirds of those matches must reach 1% loss, across 3 sessions. Other servers must also have done clearly better in the same sessions: at most 0.2% loss, at least 3 times less and 0.5 points lower, for the same game, tuning and driver within 90 minutes. That must hold in at least 2 sessions and two-thirds of those compared.</p>
    <p>Ping, lag spikes and FPS do not affect this advice. PlayScope never blocks a server.</p>
    <h2>Tuning profiles</h2><p>The Windows app reads the graphics card’s driver settings when a match starts and labels the match <b>Stock</b>, <b>OC</b>, <b>UV</b> or <b>OC + UV</b>. A lower voltage than the default is an undervolt (UV). A higher maximum GPU or memory frequency or power limit is an overclock (OC). This needs an AMD card and the AMD part of the installer. On NVIDIA cards only the power limit is recorded, so their matches are labelled only when it was raised or lowered; other matches have no profile. Matches from older Windows apps are labelled the same way from the settings they recorded; labels chosen by hand aren’t used. The profile describes the graphics card only, and doesn’t mean the tuning is stable or faster.</p><h2>The Finals page</h2><p>Each recording is paired with the finals.id round it covers. The Windows app starts a new recording for each game server, which in THE FINALS is one round. A recording is labelled only when at least 80% of it, or of the round, overlaps that round. Anything else is an <b>unclear match</b>: the recording is still counted on every other page, and the switch on The Finals page hides it there. Arena averages are weighted by time played, and “+13% vs avg” compares an arena with your average across every arena shown.</p><h2>Image credits</h2><p>The map uses <a href="https://www.naturalearthdata.com/downloads/110m-physical-vectors/110m-land/">Natural Earth land outlines</a>. Country flags are <a href="https://github.com/twitter/twemoji/tree/v14.0.2">Twemoji</a> by Twitter and contributors, used under <a href="https://creativecommons.org/licenses/by/4.0/">CC BY 4.0</a>. Game icons belong to their respective publishers and are cached from Steam.</p><p>On The Finals page, match data is from <a href="https://finals.id">Finals.ID</a> under <a href="https://creativecommons.org/licenses/by-nc-sa/4.0/">CC BY-NC-SA 4.0</a>, and arena pictures are from <a href="https://www.thefinals.wiki">THE FINALS Wiki</a>. PlayScope is not affiliated with Embark Studios.</p></article>`, mount() {} };
}
