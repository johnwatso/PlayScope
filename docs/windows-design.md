# Windows app design guide

First version, for the PlayScope Windows app (`app/`). [DESIGN.md](../DESIGN.md) covers the web dashboard and stays the reference for it.

The default window in 0.18.0 uses [Smooth](https://github.com/fursonek/smooth) for the compositor, motion and painting. The five pages share the recorder’s view data and form actions. Raven still hosts the tray, form state and compatibility layout. Standard Windows dialogs handle text input, list selection and confirmations.

- `app/window/src/views.rs` draws the pages, bar and status pill. `win.rs` handles input, animation, resizing and the Windows screenshot checks.
- `app/src/fields.rs` reads the visible controls and dispatches changes to the same handlers as the compatibility layout. `editor.rs` hosts native editors.
- Windows CI uses the `pictures` feature to replace the recorder entry point with fixture data, exercise the controls and save screenshots. The installer and portable releases use the default build.
- At narrow widths only the current page keeps its label. Pending edits put Discard and Save in the two outer panels. The app version is in Settings. The pill opens connection details and shows live readings.
- Use `SPI_GETSCREENREADER` for the automatic sidebar choice. Raven also counts ordinary UI Automation listeners. Preserve the high-contrast fallback and support explicit `--classic` and `--glass` launches. If blur fails, retry Glass with the solid background before using the compatibility window.

## Original design notes

The following notes describe the 0.17.0 compatibility layout and the original design brief. “Today” and “new look” refer to that point in development. Problems fixed since then say so.

Two labels mark the rest. **[Raven]** means it comes from Raven today and has to be written again for the new look. **[Guess]** means it is a suggestion or was not checked, and needs an answer.

"Today" was read from `app/src/appearance.rs`, `ui.rs`, `tuning_ui.rs` and `overlay.rs` at version 0.17.0, and from the preview pictures in this folder. The app was not run on Windows for it. Sizes are in logical pixels, before Windows display scaling.

## Principles

1. **Lead with the reading.** The number or state the person opened the window for is the largest thing on the page. Explanations are smaller and muted.
2. **Stay quiet beside a game.** The window is often on a second screen during a match. Nothing pulses, flashes or moves unless something changed.
3. **Belong on Windows.** Use the system font, follow the Windows light or dark mode, and respect its animation setting.
4. **One value, one place.** Colours, text sizes, spacing and rounding come from shared values, not from numbers typed into a page.
5. **Same product as the dashboard.** The two can look different, but a colour, word or state must mean the same in both.

## Colour

### Rules

- Name colours by purpose: window, sidebar, card, raised, line, text, muted, accent, good, warn, bad, quiet. A page never contains its own colour value.
- Every colour has a dark and a light value. Check both, in every accent.
- Text needs at least 4.5:1 contrast on every surface it can appear on. A surface with something showing through it must meet this over the lightest and darkest things that can be behind it.
- Good, warn and bad keep their meaning in every accent, and always come with words, a shape or an icon.
- The accent marks what is selected, what can be pressed and the main action. It never means "good".
- Add a surface or text colour together with its contrast test in `appearance.rs`.

### Today

Surfaces and text:

| Purpose | Dark | Light | Used for |
| :--- | :--- | :--- | :--- |
| Window | `#121518` | `#F3F4F6` | Behind everything |
| Sidebar | `#191D21` | `#EBEDF0` | Navigation |
| Card | `#1D2227` | `#FFFFFF` | Cards and settings rows |
| Raised | `#2B3033` | `#F4F5F7` | Hover, save bars, the naming preview |
| Line | `#30383F` | `#DCE0E5` | Card outlines and dividers |
| Text | `#F0F2F5` | `#1B1F24` | Main text |
| Muted | `#A5ABB4` | `#56606D` | Labels and explanations |

States:

| State | Dark | Light | Used for |
| :--- | :--- | :--- | :--- |
| Good | `#43D69A` | `#167448` | Recording, ready, connected, no lag spikes |
| Warn | `#E5B75A` | `#8A5A00` | Lag spikes, something to fix |
| Bad | `#F07575` | `#BB303B` | Cannot record, upload problem, 1% packet loss or more |
| Quiet | `#969CA8` | `#5F6B7C` | Not connected, play session |

Accents:

| Accent | Dark | Light |
| :--- | :--- | :--- |
| Green (default) | `#43D69A` | `#167448` |
| Blue | `#8CBCF5` | `#165EAC` |
| Purple | `#C2A7FF` | `#7040B5` |
| Rose | `#F6A4C3` | `#A72E60` |

- Text on an accent button is black in dark mode and white in light mode.
- Selected navigation and status badges use the accent or state colour mixed into the window colour: 13% in dark mode, 8% in light mode.
- A warning card is amber `#E8B23B` over a card, at 14% opacity in dark mode and 18% in light mode.
- Tests in `appearance.rs` hold the text, muted, state and accent colours to 4.5:1 on the window, sidebar, card and raised surfaces, in every accent and both modes. Text and muted are also tested on the warning card.
- Lines have about 1.3:1 contrast with a card. They only group things, so never rely on one to show that something can be pressed.
- Games without artwork get their initials in `#EBEDF2` on one of five fixed dark colours, the same in both modes.

Known problems:

- The default green accent is the same colour as good. A selected page and a healthy state look alike. John chose blue as the new default, used since 0.18.0. Green stays as a choice.
- An accent already saved in `push.ini` should stay when the default changes. Someone who has never saved settings gets blue.
- The Tuning chart never sets a colour, so its dots are the library's blue in every accent. **[Raven]** Fixed in 0.18.0: the dots use the accent.

## Type

### Rules

- Use the Windows system font. Don't ship a typeface.
- Use two weights: semibold for headings and readings, regular for everything else.
- Choose text by role from the table below. Don't add a size to make one page fit.
- 12 is the smallest text in the window.
- Numbers that update in place must not move what is beside them. Keep a fixed width or right-align them.
- Write in sentence case. Show a missing reading as `–`, never as `0`.
- Let explanations wrap. If a name has to be shortened, give the full name in a tooltip.

### Today

The font is Segoe UI, with Segoe UI Semibold from the Windows fonts folder for headings. If that file is missing, headings are regular. Font loading is **[Raven]**.

The pages use 15 sizes: 12, 13, 14, 15, 16, 17, 18, 20, 21, 22, 23, 24, 26, 28 and 32.

| Role | Today | Suggested **[Guess]** |
| :--- | :--- | :--- |
| Main reading (live FPS, last session) | 32 | 32 |
| Page title, live game name | 28 (26 on Tuning until 0.18.0) | 28 |
| Secondary reading (totals, temperatures, scores) | 22, 23, 24 | 24 |
| Section heading, main name on a card | 17, 18, 20, 21 | 18 |
| Card heading, game name | 14, 15, 16 | 16 |
| Body, controls, navigation | 14 | 14 |
| Supporting text, table values | 13 | 13 |
| Labels, table headings, notes | 12 | 12 |

The suggested column takes the app from 15 sizes to 7. Since 0.18.0 the compatibility layout's sizes, spacing and rounding are named values in `appearance.rs`, and 26 is gone.

## Spacing and layout

### Rules

- Use steps of 4: 4, 8, 12, 16, 20, 24, 28. Use 2 only between a heading and the line under it.
- Space inside a group is smaller than space between groups.
- Every page has the same margins, so the title doesn't move when the page changes.
- The window must work at its minimum size with nothing cut off, in both modes.
- When space is short, drop labels before controls, and keep a tooltip for each dropped label.

### Today

| Where | Value |
| :--- | :--- |
| Default window | 900 × 640 |
| Minimum window | 720 × 540 |
| Sidebar | 184 wide inside its padding. Icons only when the window is under 880 wide |
| Page margins (left, top, right, bottom) | 28, 22, 28, 24 on Overview and Activity. 28, 24, 28, 28 on Video archive and Settings. 26, 20, 26, 24 on Tuning |
| Between blocks on a page | 18 on Overview and Activity. 14 elsewhere |
| Card padding (sides, top and bottom) | 16, 12 for most. 22, 18 for the last session. 20 all round for empty states. 16, 14 on Tuning |
| Inside a card | 8 to 16 |
| Between buttons in a row | 8 |

Suggested **[Guess]**: page margins of 28, 24, 28, 28 everywhere, 16 between blocks, and card padding of 16, or 20 for the main card on a page.

Known problem: when the sidebar shrinks to icons, `ui.rs` hides every page label except Tuning's. Fixed in 0.18.0.

## Rounding, outlines and depth

### Rules

- Use few radii, and make them follow size: small things get small corners.
- Something inside a rounded container has a smaller radius than the container.
- Fully round ends are for status badges and the overlay, so that they read as status and not as buttons.
- Lines are 1 thick. Thicker marks are only for the selected page and keyboard focus.
- Don't put a card inside a card. Separate parts with a line or space.

### Today

| Radius | Used for |
| :--- | :--- |
| 1, 2, 3 | Amber result squares and the bar beside the selected page |
| 4 | Settings groups. Also buttons and fields **[Raven]** |
| 6 | Game artwork, the naming preview |
| 8 | Stat, game, warning, archive and Tuning cards. Also menus and dialogs **[Raven]** |
| 12 | The last session, live chart, setup and empty-state cards |
| 18 | Status badges, which makes their ends round |

The pages have no shadows, gradients or transparency apart from the warning card's tint. Depth comes from the surface colours and a 1-pixel outline.

Suggested **[Guess]**: 4 for controls, 6 for artwork, 8 for cards inside a page section, 12 for a page's main card, and fully round for status.

## Controls

### Rules

- **Buttons.** At most one primary button in a section or dialog. Everything else is a normal button, or a flat one for navigation and links. Name the action: "Test connection", not "OK".
- **Anything that deletes or carries risk.** Ask first, say what will happen, and make the safe choice the primary button. Never use the primary style for the risky one.
- **Switches** are for settings that take effect at once. If a setting waits for Save, say so beside it.
- **Unsaved changes** show a bar at the bottom of the page with Discard and Save. It stays until one is chosen.
- **Settings rows** have the name and a short explanation on the left and the control on the right.
- **Rows that open** show their details directly below, and the whole row is the target.
- **Targets** are at least 32 high. Navigation is 44.
- **Keyboard.** Everything works without a mouse, in reading order, with a visible focus mark. Shortcuts follow the order pages are shown in.
- **Screen readers.** Every control has a name, including those that show only an icon.
- **Icons** are outlines in the Lucide style, drawn in the colour of the text beside them. An icon alone needs a tooltip.
- **Empty pages** say what will appear and offer the next step if there is one.

### Today

- Primary is used for Save, Start tuning, Finish and review, and the safe answer in both warning dialogs ("Keep it off", "Cancel").
- Text fields are 34 high. Buttons are 32 high **[Raven]**.
- Icons are drawn from a 24 grid with a 1.75 line, at 16, 18, 20, 22, 26 or 44.
- The selected page has a tinted background and a 3 × 18 accent bar.
- Button, field, switch, menu, scrollbar and focus drawing, their hover and pressed states, and their screen-reader names all come from Raven's Windows 11 style. **[Raven]** A replacement has to supply every one of these.
- Ctrl+1 to Ctrl+3 follow the sidebar, but Ctrl+4 opens Settings and Ctrl+5 opens Tuning, the reverse of the order shown. In Glass, all five follow the bar.
- Windows high contrast is not handled in the app's own code. How the window looks with it on is unknown. **[Guess]**

## Charts

### Rules

- A missing second is a gap in the line, never a zero or a join.
- Label the time axis so that "now" is clear, and start a frame rate axis at zero.
- Separate points, such as benchmark runs, are dots without a line.
- Set every series colour from the shared colours.
- Give the same information in words near the chart.

### Today

- The live chart covers 2 minutes with now on the right, as a 2-pixel line with a 10% fill. It can't be panned or zoomed. Its height follows the window, from 80 to 300.
- Its colour is good, not the accent and not a metric colour.
- Tuning scores are dots on an axis that doesn't start at zero, which suits small differences between scores.
- Drawing and pointing at values are **[Raven]**.

## Motion

### Rules

- Move something only to show what changed or where it went. New readings replace old ones without animation.
- Anything the person starts responds at once. The animation follows and never delays the next click.
- Something that closes doesn't bounce.
- When Windows has animation effects turned off, everything appears in its final place.
- Nothing animates in the background during a match.

### Today

- The app adds one animation of its own: a fade when the page changes.
- The app asks Windows at startup whether animations are off. Changing that setting later may need a restart. **[Guess]**
- Movement in switches, menus and progress bars is **[Raven]**.

## In-game overlay

The overlay is drawn with Windows' own drawing functions, not Raven, so leaving Raven doesn't affect it.

### Rules

- Readability over any game comes first. It doesn't follow the theme or accent.
- Its width doesn't change as numbers do.
- It never takes clicks or the keyboard, and never animates.
- Leave out readings the PC doesn't have, except FPS, which shows `–`.

### Today

- A black pill at 90% opacity with round ends, in one of five positions. Top centre is the default.
- Segoe UI Semibold, 17 pixels on a 1080p screen and the same share of taller ones, never under 13. Units are two thirds of that, never under 10.
- Values are white. Labels are CPU `#6EA8FF`, GPU `#B4B8C0`, FPS `#5FE3A1`, PING `#3CBFA3` and LOSS `#E9A94B`.
- LOSS appears only from 0.1%.

Here GPU is grey and FPS is green, but on the dashboard FPS is blue. See the questions at the end.

## Compared with the dashboard

### Should match

These carry meaning, so a difference needs a reason. A suggestion that would change something is a **[Guess]** unless it says decided.

| | Dashboard | App today | Suggestion |
| :--- | :--- | :--- | :--- |
| Default accent | Blue | Green | **Decided:** blue in both, so that accent and good differ |
| Accent choices | Blue, purple, rose | Green, blue, purple, rose | **Decided:** green stays a choice in the app |
| Good, dark | `#4CC38A` | `#43D69A` | One value |
| Warn, dark | `#E0A53A` | `#E5B75A` | One value |
| Warn, light | `#936000` | `#8A5A00` | One value |
| Good and bad, light. Bad, dark | `#167448`, `#BB303B`, `#F07575` | The same | Keep |
| Frame rate colour | Blue `#5B97F7` | Good green in the chart and overlay | Use the dashboard's metric colour in the chart |
| Ping colour | `#3CBFA3` | The same in the overlay, plain text in the window | Keep |
| Lag spikes | Orange `#EC8F65` | Warn amber | Choose one |
| Missing reading | `–` | `–` | Keep |
| Theme default | Follows the device | Follows Windows | Keep |
| Contrast | 4.5:1 for text | 4.5:1, tested | Keep |
| Icons | Lucide, 1.6 line | Lucide style, 1.75 line | One line width |
| Button levels | Primary, secondary, destructive, inline | Primary, normal, flat. No destructive style | Add a destructive style |
| Reduced motion | Respected | Respected | Keep |

### Can differ

| | Dashboard | App today | Why |
| :--- | :--- | :--- | :--- |
| Surfaces | Blue-violet, with a slight gradient on panels | Neutral grey, flat | The app sits among Windows apps |
| Font | The browser's system font | Segoe UI | Same idea on each platform |
| Page title | 28, weight 650 | 28 semibold | Close enough to look the same |
| Rounding | 8 and 12 | 1 to 18 | Controls follow the platform. Cards could share 8 and 12 |
| Control height | 36, or 44 for touch | 32 to 34 | Windows' own size, used with a mouse |
| Layout | Four screen widths | Sidebar shrinks under 880 | The app is always a desktop window |

## The new look

### Decided

John chose these on 29 December 2026, from preview pictures drawn with sample data:

- **Smooth's style:** tinted glass panels that float, larger rounding, softer cards and springy motion.
- **A bottom bar instead of the sidebar.** Pages are chosen from a floating bar at the bottom of the window.
- **Recording status in a pill at the top.** It is on every page, and opens to show live readings.
- **Smooth's drawing code instead of Raven.** Text boxes, lists, menus and charts have to be written for PlayScope.
- **Blue as the default accent.** The preview still showed green.

The rules above apply to all of it. Where a "Today" section describes the sidebar, status bar, flat surfaces or Raven's controls, it describes what will be replaced.

### Layout

As the preview showed it:

- The bar has three parts: this PC, the five pages, and the dashboard with its connection state.
- The page in use has a filled background and a short accent line under its name. This is not colour alone, so keep both.
- "Video archive" is shortened to "Videos" in the bar. Use one name in the bar, page title and documentation. **[Guess]**
- The closed pill shows a state dot and words, such as "Ready to record" or "Recording 12:34". Open, it adds the game, four readings and **View live**.
- The page keeps space at the bottom so the bar never hides its last row, and space at the top so the pill never covers a title.

Still to design:

- The bar at the minimum window width of 720. If labels go, each page needs a tooltip and a screen-reader name.
- Where the version number, upload details and **Check connection** go, now that the sidebar and status bar are leaving.
- How the pill shows a warning or an error, and whether that state also stays visible on the page.
- Where the Discard and Save bar sits above the bottom bar.
- Opening and closing the pill from the keyboard. Escape should close it.

### Values

None of these are final. The preview was drawn by Raven, not by Smooth's code.

| | Preview | Smooth | Notes |
| :--- | :--- | :--- | :--- |
| Large panels | 22 to 26 | 24 to 28 | The open pill is one of these |
| Cards | 16 to 18 | 16 | |
| Buttons and fields | 12 to 14 | Up to 14 | |
| Switches | Raven's | 42 × 24 | |
| Glass tint | 65% | Adjustable | Too clear for small text, see below |
| Text | Today's sizes | Mostly 11.5 to 13.5 | Keep 12 as the smallest |
| Font | A substitute | Segoe UI Variable | Windows 10 doesn't have it, so fall back to Segoe UI |
| Icons | Lucide style | Segoe Fluent Icons | Keep Lucide, to match the dashboard **[Guess]** |
| Motion | Pill opens on a spring | Opening overshoots slightly, closing doesn't. Fades of 80 to 150 ms | Smooth's "calm" setting has no overshoot and suits a match better **[Guess]** |

Once a value is agreed, put it in the shared values and move it into the matching section above.

### Limits

- **Contrast over glass.** Text has to pass over the brightest and darkest wallpaper. Today's muted text on the dark window colour at 70% opacity has 2.9:1 contrast when white is behind it, and 6.0:1 at 90%. Use nearly solid glass, or put a more solid layer under text.
- **Smooth's state colours don't all pass.** On its solid light surface, calculated for a violet accent, good is 2.9:1, warn 4.4:1 and bad 4.3:1. Its faintest text is 4.1:1 in dark mode and 3.2:1 in light mode. Keep PlayScope's own colours.
- **Transparency off.** When Windows transparency effects are off, every panel needs a solid colour that passes the same tests.
- **Cost during a game.** Live blur uses the graphics card that the game is using. Measure it with a game running before choosing it. A solid or once-blurred background is the safer start. **[Guess]**
- **Overlay.** The in-game overlay stays black. Glass would be harder to read over a game.
- **Licence.** Smooth is GPL 3 and PlayScope is MIT. Only its `motion`, `shapes` and `compose` parts can be reused, under MIT or Apache 2.0, with their licence notices kept. Its buttons, switches, fields and pages are GPL, so write PlayScope's own and don't copy them.

## What has to replace Raven

These come from Raven today. The new look isn't ready to ship until each has an answer:

- Drawing and behaviour of every control, including lists, combo boxes with search, number boxes, expanders, dialogs and tooltips
- Keyboard focus, tab order and shortcuts
- Names and values for screen readers
- Sharp drawing at every display scale, and when moved between screens
- Text input, selection and input methods for other languages
- Charts
- A preview without Windows. `app/preview` draws the pages with Raven, and Smooth's drawing code runs only on Windows

The colours and their tests in `appearance.rs` don't depend on Raven and can move as they are.

## Checking a change

1. Run the `appearance` and `overlay` tests listed in [Building PlayScope](development.md).
2. Draw the pages with `scripts/preview-ui.sh` and look at dark and light, each accent, and the minimum window size.
3. On Windows, check keyboard focus, 100% and 150% scaling, and animation effects turned off.
4. Update this guide in the same push if a value or rule changed.

## Open questions

1. Should frame rate and lag spikes have the same colours in the app, overlay and dashboard?
2. Should the dashboard move towards the new look later, or stay as it is? [DESIGN.md](../DESIGN.md) asks for thin lines, 8 and 12 rounding and flat panels.
3. Should the accent be able to follow the wallpaper, as Smooth's does? It could end up the same colour as good, warn or bad.
4. Which versions of Windows must the new look support? Smooth needs Windows 11.
