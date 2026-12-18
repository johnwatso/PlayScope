# What the numbers mean

The dashboard also has a **What the numbers mean** page, linked at the bottom of every page.

## GPU tuning

[Tuning measurements and limits](tuning.md#measurements-and-limits) explains configuration fingerprints, workload matching, medians, sample coverage, aligned FPS/W, estimated joules per frame and the evidence needed to call a change meaningful.

## Lag spikes

A lag spike is a second in which the game server sent nothing for at least 150 ms, and for at least four times its usual interval. These don't count:

- the first and last 15 seconds of a match
- moments when the server changes how often it sends
- moments when a frame hung on the PC in the same second, which are shown as the PC freezing (this needs PresentMon)

Each match is rated:

| Rating | Lag spikes | or packet loss |
| --- | --- | --- |
| Unstable | 90 an hour or more | 2% or more |
| Some lag | 30 an hour or more | 0.5% or more |
| Smooth | fewer | less |

PlayScope uses the worse of the two ratings. Matches shorter than three minutes or without usable second-by-second network data have no rating. The Windows app and its CSV and InfluxDB `stall` fields count any gap of at least 150 ms, so their counts can be higher than the dashboard’s filtered total.

## Display and sync

The recording page shows the game’s output settings from Windows, sampled during play. A summary uses the configuration seen in the most usable samples, and warns if the monitor, mode or colour state changed. Display probe counts show how much was sampled, including unavailable or minimized periods. These are samples, not a guarantee that no setting changed between them. Very long sessions with too many distinct settings show a limited-summary warning; their retained settings are not claimed to be the most frequent overall.

| Reading | What it means |
| --- | --- |
| Output resolution and refresh | The Windows output mode on the game’s monitor. This can differ from the game’s internal render resolution. |
| Game window | The window’s client area in physical pixels. Upscaling and render scale are not visible. |
| Windows HDR | The output is in HDR mode, reported by the newer Windows display API where available. This does not prove the game rendered HDR. |
| Windows Advanced Color | A separate legacy Windows reading that can mean HDR or wide colour on an SDR output. It is never substituted for HDR. |
| FreeSync supported | AMD’s display API reports FreeSync capability for the monitor. |
| FreeSync enabled at recording start | AMD’s display API reports it enabled. Changes to this setting during play are not sampled. |
| VRR active during gameplay | **Not measured.** Neither support, enabled status nor an FPS reading proves activity. G-Sync and other VRR status are also not recorded yet. |
| V-Sync request | The most common PresentMon SyncInterval in each captured second: 0 requests off, 1 or more requests on. On/off changes between seconds are shown as mixed. Unknown requests remain unknown. Driver overrides can change the effective behaviour. |
| Frame rate limit | **Not recorded.** A steady frame rate is not evidence of a configured cap. |

FreeSync support and enabled status need the AMD helper and an unambiguous monitor match. Identical panels, unavailable APIs, missing EDID or another GPU vendor leave readings unknown. FreeSync is queried read-only through [ADLX](https://gpuopen.com/manuals/adlx/adlx-sdk-references/adlx-interfaces/display/iadlxdisplayfreesync/). The newer HDR query is defined in [Microsoft’s Windows SDK headers](https://github.com/microsoft/win32metadata/blob/main/generation/WinSDK/RecompiledIdlHeaders/um/wingdi.h); older Windows versions can have only the Advanced Color reading.

### Time inside the FreeSync range

When a monitor advertises a usable FreeSync range, each eligible captured frame’s rate is compared with it. The collector sums the **frame time**, rather than counting frames or testing each second’s average FPS. The result shows the shares inside, below and above the range, plus how much captured frame time had a usable range. Missing coverage is not counted as outside the range. Long frame intervals contribute at most one second each.

The range comes from an AMD FreeSync block in the monitor’s EDID, or from its range-limits descriptor when AMD also confirms FreeSync support. It is the **monitor-advertised range**, not a driver override or a measurement of the panel’s current refresh. Only intervals with matching valid output readings at both boundaries are checked: the first interval, a detected monitor/mode change, and recovery from minimized or missing readings are skipped. With several monitors, each eligible interval uses its own monitor’s range. Mirrored displays stay unknown.

FPS inside the range does not prove FreeSync was working. Low frame rate compensation can keep VRR working below that range, and driver overrides can alter behaviour. Hardware validation with actual gameplay is still needed; software tests and a successful Windows build do not establish that a particular monitor/driver combination reports correctly.

The matched tabs in **Compare** label recordings by their most frequently sampled output configuration and only compare recordings with the same one ([comparisons](#comparisons)). Changed or missing settings remain visible. This does not hold graphics quality, maps, modes, internal resolution, effective V-Sync or frame caps constant.

## Frame stutters

A stutter is an unusually slow frame, separate from a network lag spike. The Windows app counts each slow frame, so one hitch can include several stutters. This is a heuristic: a lasting drop in FPS can count until the recent baseline catches up.

After 30 valid frames on the active swap chain, each frame is compared with the median of up to 120 preceding frames. It counts only if it exceeds all three limits: **20 ms**, **2.5 times the median**, and **the median plus 8 ms**. A new swap chain or restarted frame capture starts the warmup again. All frames PresentMon reports are counted; frame generation may affect the count and has not yet been checked against real gameplay captures.

A likely **GPU** or **CPU / game** cause needs that part’s busy time in the same frame to exceed its own recent median by both **1.5 times** and **4 ms**. Only that part must jump. Both, neither, or missing busy-time data means **Cause unclear**. The label is evidence of a possible cause, not proof.

Checked capture time is the sum of the judged frame intervals, with each interval capped at one second so a long pause cannot claim minutes of coverage. It is recorded to millisecond precision; older coverage fields are used only when that is unavailable.

The match page shows counts and a timeline. **Compare** shows stutters per hour of checked capture time, with the coverage beside each rate. Missing capture is never treated as zero, and a shorter measured window can make a rate less representative. Detector version 1 is recorded with the data so later rules can be kept separate.

Older matches can show **Slow seconds (estimate)**. The dashboard compares each second’s longest frame against recent average frame times (up to five preceding seconds, needing at least three), using the same three frame-time limits. Gaps or missing frame data reset that baseline. This counts seconds containing a long frame, cannot count individual stutters or identify their cause, and is kept separate from measured counts in comparisons. Matches without enough data show **Not recorded**.

## Key moments

The recording page checks per-second samples inside the recording. A moment can be a frame stutter, an estimated slow second on an older recording, a network spike, a likely PC freeze or a sharp FPS drop. FPS must fall to half or less of the median of the preceding five consecutive seconds with positive FPS. A missing sample resets that baseline.

PlayScope ranks moments by the longest flagged frame or network gap in milliseconds. Ties use the measured stutter count, then the relative FPS drop, then the earlier time. An FPS drop alone has no measured interruption duration, so it ranks after timed interruptions. The page keeps up to three moments, skipping samples within ten seconds of a higher-ranked moment.

A likely GPU or CPU / game label requires more than half the measured stutters in that second to point to the same component. A long frame and a packet gap in the same second can suggest a PC freeze. A network spike and a separate slowdown can also coincide. One-second timing alone cannot tell which happened first. Missing capture limits what PlayScope can detect.

## Match insights

Each match page starts with up to five short sentences worked out from that match's own figures. Each appears only when its data was recorded:

- Which part set the frame rate, from how much of each frame the CPU and GPU were busy for. Both at 85% or more is evenly matched; neither means something else, such as a frame rate cap, V-Sync or the game, limited FPS.
- A GPU hotspot of 100°C or more, or a CPU of 90°C or more.
- An unstable connection, in online matches only.
- Uneven frame times, when the 1% low is under half the average, or steady ones, at 70% or more.
- No frame stutters in at least three minutes of checked frames, or 30 or more an hour.
- An average FPS more than 10% above the refresh rate, and time below or inside the monitor's FreeSync range when at least half the frame time was checked.

These limits are judgements, not rules from the hardware makers.

## Packet loss and ping

Packet loss is worked out from gaps in the traffic: `estimated missing ÷ (received + estimated missing) × 100`. The game doesn't confirm it, and a gap alone doesn't prove what caused it.

Ping is one small ICMP request about every five seconds during a match, sent by the Windows app. It isn't the game's own ping.

Many game servers don't answer ping. When the first three of a match go unanswered, the app traces the route to the server once (as `tracert` does, IPv4 only) and pings the last public router before it for the rest of the match. That router is usually in the same data centre, so its ping is usually a few milliseconds below the server's. The dashboard marks these as estimated (~), uses them for a server only when none of its matches has a real ping, and leaves them out of the connection rating. If no router on the way answers either, ping stays **Not recorded**.

## Latency

PresentMon's click-to-photon figure covers mouse clicks, and its all-input figure covers keyboard and mouse. [Controllers can't be measured](https://github.com/GameTechDev/PresentMon/issues/366). Display latency is separate and isn't a substitute. See [PresentMon's definitions](https://github.com/GameTechDev/PresentMon/blob/main/README-ConsoleApplication.md).

## Sessions and comparisons

A gap of 45 minutes starts a new session. Change this with `SESSION_GAP_MIN` on the server.

### Comparisons

**Before and after** uses the median for each metric, giving each recording with that reading equal weight. Percentages use the first median as the baseline and stay blank when it is zero or missing. FPS and latency get an improvement or regression label only when each side has at least three readings, their ranges do not overlap and the medians differ by at least 8%. This is a descriptive rule. Other changes can explain the difference.

The other tabs in **Compare** set one driver, tuning profile, PC or game version of a game against a baseline, like-for-like. Each one's recordings are split by everything else that affects performance: the PC, tuning profile, driver, output settings, game version and whether it was an online match or a play session (leaving out the thing being compared; PCs are matched on output settings, game version and recording type only, since each PC has its own driver and tuning). Only groups both sides have are compared. Each side is averaged within a group, weighted by recording length, and the groups are combined using the same weight for both sides: half the harmonic mean of the two sides' playing time in that group, so a group counts for little unless both sides played it. Without this, a driver mostly used on a faster PC or at a lower resolution would look faster. Recordings with no counterpart are left out and listed. **Use all recordings** shows the plain averages instead.

A change is marked better or worse only when it is larger than the usual variation between recordings: twice the standard error of the difference, from how much each recording's value varies around its group's average. That needs at least two more recordings than groups. Average FPS, 1% and 0.1% lows, PC latency and measured stutters are judged this way; other changes stay grey. Higher FPS and lower PC latency and stutter rates count as better; GPU clock, voltage and power are only shown as different. Fewer than 3 recordings or 20 minutes on either side is flagged as **Not much data**.

Map, mode, graphics settings and frame caps aren't recorded, so recordings are averages over whatever was played and a difference is a guide, not proof of a cause.

## Tuning profiles

The Windows app reads the graphics card's driver settings when a match starts and labels the match from them:

| Profile | When |
| --- | --- |
| Stock | the driver says it is on factory settings |
| UV | the voltage is below the default, or automatic undervolting is on |
| OC | the maximum GPU or memory frequency or the power limit is above the default, or automatic overclocking is on |
| OC + UV | both |
| Preset, Lower power limit, Custom | something else was changed |

On NVIDIA cards only the power limit is known, so their matches are **OC** when it was raised, **Lower power limit** when it was lowered, and otherwise have no profile.

Matches from Windows apps before 0.13.0 are labelled by the dashboard in the same way, from the settings they recorded. Matches without these settings have no profile: labels chosen by hand or sent by versions up to 0.6.0 aren't used, because they weren't read from the card. Live voltage and installed tuning tools are never used to guess. The profile covers the graphics card only, and doesn't mean the tuning is stable or faster.

## Server regions

Locations come from the address lists published by [Google Cloud](https://www.gstatic.com/ipranges/cloud.json) and [Vultr](https://docs.vultr.com/vultr-ip-space), refreshed daily and kept for offline use. A location is where the server is hosted, which may not match the game's name for the region.

Servers on other networks, such as The Finals' servers that Embark runs itself, are placed by the dashboard using [DB-IP](https://db-ip.com)'s free city database (CC BY 4.0). The dashboard downloads the whole database once a month, about 85 MB, and keeps a 100 MB copy in its data folder. These are estimates, shown as **Estimated by DB-IP** on a match. They also apply to matches recorded before the dashboard had them. When the Windows app can't place a server, it sends the server's address to your dashboard in its regular check-in and shows the answer as "Playing in …". Without a dashboard, those servers show as unknown.

Lookups happen on your own machines, so server addresses aren't sent to anyone else.

**Network** starts with regions, because many games give you a new server almost every match. A region is called out only if it meets all of these:

- at least 3 matches, 30 minutes and 2 sessions
- at least 60 lost packets an hour, and 3 times as many as the best region for that game
- still true with its worst match left out

## Servers

Servers are listed by game and address. The **Worth monitoring** filter includes servers with repeated lag or packet loss after at least 3 matches, 15 minutes and 2 sessions, when two-thirds of its matches pass the limit. The limits start at 60 lag spikes or 60 lost packets an hour. You can change them on the page, and your browser remembers them.

### Server advice

PlayScope never blocks anything. Each piece of advice shows its evidence, for the dates you have chosen:

| Advice | Needs |
| --- | --- |
| Collecting data | Fewer than 3 matches of 3 minutes or more with loss measured, 15 minutes in total, or 2 sessions |
| No repeated issues | Enough history, and no repeated loss |
| Worth monitoring | Elevated loss with limited evidence about the cause |
| Explore alternatives | All of the conditions below |

**Explore alternatives** needs:

- at least 5 matches and 30 minutes with loss measured as a percentage, covering at least 80% of the recorded time
- two-thirds of those matches at 1% loss or more, across at least 3 sessions
- cleaner servers in at least 2 sessions, and in two-thirds of the sessions that can be compared

A cleaner server is another address for the same game within 90 minutes, with the same tuning and graphics driver. It must have at most 0.2% loss, and be better by at least 3 times and 0.5 percentage points. If servers in one session disagree, that session doesn't count. If other servers were bad too, the problem isn't blamed on this one.

Matches from before packet totals were recorded can lead to **Worth monitoring** at 60 lost packets an hour, but not to **Explore alternatives** or **No repeated issues**. Ping, lag spikes and FPS never cause advice. One address can host many games and its quality can change, so the advice describes your own connections only.
