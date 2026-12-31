# PlayScope WebUI Design System

This document is the authoritative design and UI engineering reference for the PlayScope WebUI (`web/static/`). All contributors and coding agents (Gemini, Claude, Codex, and others) must follow these conventions when modifying or adding WebUI pages and components.

The Windows app has its own guide in [docs/windows-design.md](docs/windows-design.md), which lists what the two should share.

---

## 1. Design philosophy

**"Linear meets UniFi for PC telemetry."**

PlayScope is a consumer gaming performance analytics application — not a generic self-hosted monitoring dashboard and not a stereotypical RGB gamer UI.

- **Clarity and restraint:** Lead with the numbers and charts the user came for. Use alignment, typography, whitespace, and subtle 1px hairline dividers (`--line`) before reaching for extra boxes or nested cards.
- **Technical depth without noise:** Preserve statistical integrity, sensor accuracy, and like-for-like methodology, while keeping caveats, raw PresentMon metrics, and advanced configuration behind progressive disclosure (`<details>`, tooltips, or expandable rows).
- **Equal polish in Dark and Light modes:** Neither appearance is an afterthought. Every colour, surface, border, chart, and interactive state must pass WCAG 2.2 AA contrast in both themes and across all three accents.
- **No build step:** Plain HTML, CSS, and ES2022 JS with ECharts 5.6.0. Prefer shared CSS tokens and utility classes in `app.css` over ad-hoc inline `style="..."` attributes (keep inline styles only for genuinely dynamic data values such as progress bar widths or artwork CSS variables).

---

## Dashboard styles

Glass is the default. It uses a CSS gradient, translucent surfaces, rounded controls and a floating desktop sidebar. Classic keeps the original layout and surface treatments. Both share markup, routes, charts and data. Keep shared rules in `app.css` and layout overrides in `glass.css` or `classic.css`. The base measurements below apply unless a style overrides them.

`appearance.js` sets `data-ui` before first paint. The gear menu and Settings share the same style switch. Preserve the current view and its state when switching styles. Theme and accent are independent browser preferences.

## 2. Typography hierarchy

System UI sans-serif stack (`system-ui, -apple-system, "Segoe UI", Roboto, sans-serif`) with `-webkit-font-smoothing: antialiased`.

| Role | Token / Size | Weight | Line height | Usage |
| :--- | :--- | :--- | :--- | :--- |
| Page heading (`h1`) | `28px` (`24px` mobile) | `650` | `1.2` | One per page in `.head` |
| Section heading (`h2`) | `--lg` (`16px`) | `600` | `1.3` | Panels, major sections, Compare subheads |
| Subsection (`h3`) | `--md` (`14px`) | `600` | `1.4` | Chart titles, minor panels |
| Body | `--md` (`14px`) | `400` | `1.5` | Prose, descriptions, notes |
| Secondary / controls | `--sm` (`13px`) | `400–500` | `1.4` | Table cells, inputs, buttons, subtitles |
| Captions / labels | `--xs` (`12px`) | `400–500` | `1.4` | Table headers, timestamps, filter labels |
| Micro kicker / KPI label | `11px` uppercase | `500` | `1.0` | `letter-spacing: .08em` (KPI labels, sidebar section labels) |
| KPI value | `28px` (`.stats dd`) / `38–40px` (hero) | `600–650` | `1.0–1.25` | Always `font-variant-numeric: tabular-nums` |

**Rule:** All numeric displays (tables, KPI cards, timestamps, deltas, chart tooltips) MUST use `font-variant-numeric: tabular-nums` so numbers align cleanly and do not jitter during live updates.

---

## 3. Spacing tokens

4px base grid (`--space: 4px`):

- `--s-1: 4px` — tight inline gaps, label-to-input spacing
- `--s-2: 8px` — control bar gaps, button icon spacing
- `--s-3: 12px` — stat card grid gap, stacked panel spacing
- `--s-4: 16px` — standard panel padding, chart grid gap
- `--s-5: 20px` — page horizontal padding, major panel padding (Compare)
- `--s-6: 24px` — vertical spacing between major blocks
- `--s-8: 32px` — `.section` top margin separating distinct page sections

Shared utility classes in `app.css`: `.mt-0`, `.mt-2`, `.mt-3`, `.mt-4`, `.mb-2`, `.mb-4`, `.code-wrap`, `.form-stack`, `.form-field`.

---

## 4. Colour tokens & surface hierarchy

### Dark mode (default)
- `--bg: #0b0c19` — application canvas
- `--panel: #1a1a2e` / `--panel-fill: linear-gradient(160deg, #1d1d33, #171727)` — primary cards, sidebar, tables
- `--raised: #24243c` — hover states, popovers, tooltips, sidebar PC status card
- `--line: #2c2b46` — default 1px hairline borders & dividers
- `--line-strong: #33335a` — interactive control borders (inputs, selects, buttons, segmented controls)
- `--text: #ecebf5` — primary ink
- `--muted: #aaa8c2` — secondary ink (`>= 7.5:1` on `--panel`)
- `--inactive: #9593b2` — tertiary / unknown states (`>= 5.0:1` on `--raised`)

### Light mode (`:root[data-theme="light"]`)
- `--bg: #f4f4f9` — application canvas
- `--panel: #ffffff` / `--panel-fill: linear-gradient(180deg, #ffffff, #fbfbfe)` — primary cards
- `--raised: #eeeef5` — hover states, subtle fills
- `--line: #dfdfeb` — hairline borders
- `--line-strong: #c9c9da` — interactive control borders
- `--text: #1b1b2e` — primary ink
- `--muted: #57566e` — secondary ink
- `--inactive: #6b6a82` — tertiary ink

### Status colours
- `--good`: `#4cc38a` (dark) / `#167448` (light) — smooth connection, positive delta, active recording, enabled display feature
- `--warn`: `#e0a53a` (dark) / `#936000` (light) — some lag, watch status, thin sample caution
- `--bad`: `#f07575` (dark) / `#bb303b` (light) — rough connection, negative delta, offline error, destructive text
- `--danger-fill: #b91c1c` / `--danger-fill-hover: #991b1b` — solid destructive confirmation buttons (`>= 6.4:1` with white text)

---

## 5. Semantic metric colours

Metric colours remain invariant regardless of the user's chosen accent colour so a user always recognizes a metric by colour across pages:

| Metric family | Token | Dark | Light |
| :--- | :--- | :--- | :--- |
| FPS / frame rate | `--m-fps` | `#5b97f7` | `#2361c8` |
| 1% / 0.1% low consistency | `--m-consistency` | `#a38af2` | `#6847bd` |
| Latency / ping | `--m-latency` | `#3cbfa3` | `#0a7a66` |
| Thermals (GPU/CPU temp) | `--m-thermal` | `#e9a94b` | `#9a6206` |
| Power / voltage | `--m-power` | `#45bcd6` | `#0b7491` |
| Clocks | `--m-clock` | `#a38af2` | `#6847bd` |
| Lag spikes | `--m-spike` | `#ec8f65` | `#ad4d22` |
| Lost packets | `--m-lost` | `#ec7a7a` | `#b5363f` |

---

## 6. Accent colours

Three supported accents (`blue`, `purple`, `rose`) persisted via `appearance.js` (`data-accent`).

**Contrast rule:** `--accent` is used for icons, borders, active indicators, and soft tints (`--accent-soft`, `--accent-line`). Filled primary buttons and badges with white `--on-accent` text MUST use `--accent-fill` / `--accent-fill-2`, which are darkened in dark mode to guarantee `>= 4.5:1` WCAG AA contrast:

| Accent | Dark `--accent` | Dark `--accent-fill` | Dark `--link` | Light `--accent` / `--accent-fill` |
| :--- | :--- | :--- | :--- | :--- |
| Blue (default) | `#4f8dff` | `#2563eb` (`5.17:1`) | `#8cbcf5` | `#1f63d6` (`5.51:1`) |
| Purple | `#8b6cf6` | `#6d48d6` (`5.92:1`) | `#c2a7ff` | `#6a43c9` (`6.44:1`) |
| Rose | `#e2558a` | `#be2d65` (`5.60:1`) | `#f6a4c3` | `#b8336a` (`5.65:1`) |

---

## 7. Border radii & dividers

- `--r: 8px` — buttons, inputs, selects, segmented controls, nav items, game artwork, tooltips
- `--r-lg: 12px` — panels, stat cards, tables, modals, popovers
- `999px` — pills, count badges, status dots
- Dividers: `1px solid var(--line)` inside panels and tables; avoid thick borders (`> 1px`) except for 2px active tab underlines, 2px focus rings, or 3px callout left accents.

---

## 8. Buttons & interaction states

Use a strict three-tier button hierarchy:

1. **Primary (`.btn.primary` / `.btn-primary`):** At most one primary CTA per section/form (e.g., Save, Check now, Connect this PC). Filled with `--accent-fill` gradient and `--on-accent` white text.
2. **Secondary (`.btn`):** Default neutral action (Export, Copy summary, Refine, Cancel, Reset zoom). `--panel` background with `--line-strong` border; `--raised` on hover.
3. **Destructive (`.btn.danger` / `.btn-danger`):** Outlined subtle danger tint for Delete / Revoke triggers. Inside confirmation dialogs, the final irreversible confirmation uses `.btn-danger-solid` (`--danger-fill` with white text).
4. **Tertiary / inline (`.text-btn`):** Low-emphasis link-styled button for inline toggles ("Clear", "Use all recordings", "Reset").

All interactive controls share `height: var(--control-h)` (`36px` desktop, `44px` on `pointer: coarse` touch devices) and `:focus-visible { outline: 2px solid var(--link); outline-offset: 2px; }`.

---

## 9. Iconography

- Exclusively Lucide 1.89.0 SVG paths defined in `ICONS` (`web/static/js/core.js`), rendered via `icon(name)` with `aria-hidden="true"`.
- Stroke width `1.6`, `18×18` default (`16×16` in stat card labels, `14×14` in inline badges/chips).
- Icons exist to reinforce scannability (navigation, metric families, directional deltas, warning/info states) — never decorate headings or list items purely for visual clutter.

---

## 10. Navigation patterns

Above 1100px, Glass starts with a floating 58px icon rail and Classic starts with an expanded 188px sidebar. Both remember their own collapsed state. At 1100px and below, both use a sliding drawer and a 56px top bar.

Grouped into logical sections with subtle uppercase labels (`.nav-group`):
- **Activity:** Overview, Live (permanent destination; static green indicator dot when recording), Sessions (`All | Matches | Play sessions` segmented view), Games
- **Performance:** Compare, Benchmarks, GPU, CPU, Servers
- **Integrations:** THE FINALS (only shown when configured/enabled)
- **Management (bottom of nav):** PCs, Settings

The PC controls (`.who`) sit in the Glass header or Classic sidebar footer. They include the global PC selector (when `multiPc()`), status indicator, last-recording timestamp and Appearance trigger. On `<= 1100px`, a compact PC indicator/selector remains visible in the top bar so active PC context is never hidden when the drawer is collapsed.

---

## 11. Cards, panels & container hierarchy

- **Flat over nested:** A `.panel` is a top-level content container. Avoid placing bordered `.panel` boxes inside other `.panel` boxes; separate subsections inside a panel with `1px solid var(--line)` dividers and vertical spacing instead.
- **Headline stat grids (`.stats`):** Use `.of6` (3×2) or `.of8` (4×2) for full balanced rows. Each card carries its semantic `--tone` accent on its icon and optional sparkline.

---

## 12. Metric presentation

- Distinguish **missing/unavailable** (`–` in `--muted`, with tooltip/explanation when helpful) from **measured zero** (`0` or `none`).
- Never present correlation as causation; use clear qualifiers ("likely", "estimated", "may be chance").
- On Compare, when like-for-like matching is active, headline KPIs MUST display the matched dataset so delta badges always match the prominent figure, with overall averages shown as secondary text (`Overall: …`).

---

## 13. Charts & data visualisation

All charts use ECharts 5.6.0 via `web/static/js/charts.js`:
- **Honest interpolation:** Continuous per-second telemetry uses subtle smoothing (`smooth: 0.25`) with `connectNulls: false` so missing seconds stay visible gaps. Discrete per-recording or per-run charts (Compare, Benchmarks) use straight segments (`smooth: false`) with visible point markers so same-day recordings never produce spline loops.
- **Colour + non-colour cues:** Series use `--s1`–`--s4` with distinct line styles (solid vs dashed for baselines/secondary lines) and explicit legend/tooltip labels so charts do not rely on colour alone.
- **Dynamic theming:** Theme switches call `rethemeCharts()` to update canvas colours without resetting zoom or data.
- **Accessibility:** Every chart container has `role="img"` and a descriptive `aria-label`.

---

## 14. Tables

- Desktop (`> 1100px`): `.table` panel with sortable headers (`aria-sort`), right-aligned tabular numbers, left-aligned text (`.l`), subtle hover highlight on clickable rows (`tr[data-href]`).
- Tablet & mobile (`<= 1100px`): responsive card grid with `.sortbar` dropdown + direction toggle, `data-label` attribute headers, and `.hide-sm` for low-priority columns on phones (`<= 700px`).
- Inside a panel: add `.in-panel` (`.table.in-panel`). It has no box of its own, and its rows become groups separated by `1px solid var(--line)` instead of cards.

---

## 15. Filters, segmented controls & forms

- Date range (`24h | 7d | 30d | 90d | All`) uses `.seg` (`role="group"`, `aria-pressed`).
- Sessions type filter (`All | Matches | Play sessions`) uses `.seg` with counts.
- Settings uses a two-column desktop layout (left: section title + concise description; right: grouped controls card), collapsing to single-column below `850px`.
- Always show explicit inline status feedback (`role="status"`) for Saving / Saved / Error states.

---

## 16. Dialogs & popovers

- **Confirmation dialogs:** Never use `window.confirm()` or `window.alert()`. Use the shared accessible `<dialog id="confirm-dialog">` via `confirmDialog({ title, message, confirmLabel, danger })` in `core.js`. Destructive dialogs focus Cancel by default and restore focus to the opener on close.
- **Appearance popover:** Non-modal light-dismiss `[popover="auto"]` beside the PC controls with a direct link to `#/settings`.

---

## 17. Status indicators

- **Recording / Live:** Static `--good` green dot (`box-shadow` halo, no distracting pulse animations).
- **Not recording:** Neutral `--inactive` dot with last-recording context. Historical recordings do not establish that a PC is currently connected; use “Not recording” unless a live connection is known.
- **Offline / Error:** `--bad` red dot with explicit status text.
- **Ratings (`.rating`):** Coloured dot + text label (`Smooth`, `Some lag`, `Rough`, `Clear`, `Watch`, `Avoid`) — never colour alone.

---

## 18. Empty, loading & error states

- **First-time / No PC connected:** Actionable onboarding panel (`addPcSteps()`) with the Windows installer and a link to create a scoped, revocable enrollment in Settings.
- **No data in range:** Concise explanation suggesting a longer date range or clearing active filters.
- **Live idle:** Clear connection state plus a compact summary of the most recent session so the page feels useful even between matches.
- **Loading / errors:** Delayed `aria-busy="true"` opacity fade on `<main>` (250ms delay prevents flash on fast loads); error states show a clear message and never silently fail.

---

## 19. Responsive breakpoints

- **Ultrawide (`> 1440px`):** `main` centered at `max-width: 1440px`.
- **Desktop (`1101px–1440px`):** Collapsible sidebar and fluid main grid.
- **Tablet (`701px–1100px`):** Top bar (`56px`) with slide-in nav drawer and persistent PC selector; tables switch to 4-column cards; Overview stacks vertically.
- **Mobile (`<= 700px`):** 2-column stat grids, 3-column table cards, `16px` inputs (prevents iOS zoom), `44px` touch targets on `pointer: coarse`.

---

## 20. Accessibility requirements (WCAG 2.2 AA)

- Minimum `4.5:1` contrast for all normal text and filled button labels; `3:1` for UI components and graphical objects.
- Full keyboard navigation: skip link, visible `:focus-visible` outlines, arrow/Tab support, Escape dismissal for popovers/drawers/dialogs, and focus restoration.
- Screen reader landmarks (`<header>`, `<nav>`, `<main>`, `<footer>`), polite live region (`#announce`) for route announcements, and `role="status"` for async form feedback.
- Respect `prefers-reduced-motion: reduce` by disabling transitions and animations.
- Live telemetry polling must never steal focus, reset scroll position, or clobber active form inputs or chart zoom state.

---

## 21. Integration styling (THE FINALS)

Game-specific integrations (e.g. `finals.css`) may introduce scoped brand accents and display typography under their root class (`.finals`), but must inherit PlayScope's surface tokens (`--panel-fill`, `--line`, `--line-strong`, `--r-lg`, `--shadow`, `--text`, `--muted`) and responsive table/breakpoint patterns so they feel native in both Dark and Light modes.
