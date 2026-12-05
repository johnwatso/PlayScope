# What the numbers mean

The dashboard also has a **What the numbers mean** page, linked at the bottom of every page.

## Lag spikes

A lag spike is a second in which the game server sent nothing for at least 100 ms, and for at least three times its usual interval. These don't count:

- the first and last 15 seconds of a match
- moments when the server changes how often it sends
- moments when a frame hung on the PC in the same second, which are shown as the PC freezing (this needs PresentMon)

Each match is rated:

| Rating | Lag spikes | or packet loss |
| --- | --- | --- |
| Rough | one a minute or more | 1% or more |
| Some lag | one every four minutes or more | 0.1% or more |
| Smooth | fewer | less |

The 100 ms limit is a judgement, not a measurement of what you feel. Matches without second-by-second data have no rating. The Windows app's own window, its CSV files and the `stall` fields in InfluxDB use a looser rule, any gap of 50 ms or more (90 ms when the server sends slowly), so their counts are higher.

## Frame stutters

A stutter is an unusually slow frame, separate from a network lag spike. The Windows app counts each slow frame, so one hitch can include several stutters. This is a heuristic: a lasting drop in FPS can count until the recent baseline catches up.

After 30 valid frames on the active swap chain, each frame is compared with the median of up to 120 preceding frames. It counts only if it exceeds all three limits: **20 ms**, **2.5 times the median**, and **the median plus 8 ms**. A new swap chain or restarted frame capture starts the warmup again. All frames PresentMon reports are counted; frame generation may affect the count and has not yet been checked against real gameplay captures.

A likely **GPU** or **CPU / game** cause needs that part’s busy time in the same frame to exceed its own recent median by both **1.5 times** and **4 ms**. Only that part must jump. Both, neither, or missing busy-time data means **Cause unclear**. The label is evidence of a possible cause, not proof.

Checked capture time is the sum of the judged frame intervals, with each interval capped at one second so a long pause cannot claim minutes of coverage. It is recorded to millisecond precision; older coverage fields are used only when that is unavailable.

The match page shows counts and a timeline. **Compare** shows stutters per hour of checked capture time, with the coverage beside each rate. Missing capture is never treated as zero, and a shorter measured window can make a rate less representative. Detector version 1 is recorded with the data so later rules can be kept separate.

Older matches can show **Slow seconds (estimate)**. The dashboard compares each second’s longest frame against recent average frame times (up to five preceding seconds, needing at least three), using the same three frame-time limits. Gaps or missing frame data reset that baseline. This counts seconds containing a long frame, cannot count individual stutters or identify their cause, and is kept separate from measured counts in comparisons. Matches without enough data show **Not recorded**.

## Packet loss and ping

Packet loss is worked out from gaps in the traffic: `estimated missing ÷ (received + estimated missing) × 100`. The game doesn't confirm it, and a gap alone doesn't prove what caused it.

Ping is one small ICMP request about every five seconds during a match, sent by the Windows app. It isn't the game's own ping, and some servers don't answer.

## Latency

PresentMon's click-to-photon figure covers mouse clicks, and its all-input figure covers keyboard and mouse. [Controllers can't be measured](https://github.com/GameTechDev/PresentMon/issues/366). Display latency is separate and isn't a substitute. See [PresentMon's definitions](https://github.com/GameTechDev/PresentMon/blob/main/README-ConsoleApplication.md).

## Sessions and comparisons

A gap of 45 minutes starts a new session. Change this with `SESSION_GAP_MIN` on the server.

**Compare** sets drivers, tuning profiles or PCs side by side for one game. Map, mode and graphics settings aren't recorded, so a difference isn't proof of a cause. Filter by region, profile or driver to keep conditions similar.

## Tuning profiles

The dashboard works out each match's profile from the graphics card settings the Windows app recorded:

| Profile | When |
| --- | --- |
| stock | the driver says it is on factory settings |
| undervolt | the voltage is below the default, or automatic undervolting is on |
| overclock | the maximum GPU or memory frequency is above the default, or automatic overclocking is on |
| overclock + undervolt | both |
| preset, higher or lower power limit, custom tuning | something else was changed |

Matches without these settings have no profile. Versions up to 0.6.0 sent a label instead, and one chosen by hand is kept. Live voltage and installed tuning tools are never used to guess. The profile covers the graphics card only, and doesn't mean the tuning is stable or faster.

## Server regions

Locations come from the address lists published by [Google Cloud](https://www.gstatic.com/ipranges/cloud.json) and [Vultr](https://docs.vultr.com/vultr-ip-space), refreshed daily and kept for offline use. Lookups happen on your own machines, so server addresses aren't sent anywhere. A location is where the server is hosted, which may not match the game's name for the region. Other hosts show as unknown.

**Network** starts with regions, because many games give you a new server almost every match. A region is called out only if it meets all of these:

- at least 3 matches, 30 minutes and 2 sessions
- at least 60 lost packets an hour, and 3 times as many as the best region for that game
- still true with its worst match left out

## Servers

Servers are listed by game and address. One is marked as a repeat problem after at least 3 matches, 15 minutes and 2 sessions, when two-thirds of its matches pass the limit. The limits start at 60 lag spikes or 60 lost packets an hour. You can change them on the page, and your browser remembers them.

### Server advice

PlayScope never blocks anything. Each piece of advice shows its evidence, for the dates you have chosen:

| Advice | Needs |
| --- | --- |
| Insufficient history | Fewer than 3 matches of 3 minutes or more with loss measured, 15 minutes in total, or 2 sessions |
| No repeated issues | Enough history, and no repeated loss |
| Watch | Repeated loss, but not enough to suggest blocking |
| Consider blocking | All of the conditions below |

**Consider blocking** needs:

- at least 5 matches and 30 minutes with loss measured as a percentage, covering at least 80% of the recorded time
- two-thirds of those matches at 1% loss or more, across at least 3 sessions
- cleaner servers in at least 2 sessions, and in two-thirds of the sessions that can be compared

A cleaner server is another address for the same game within 90 minutes, with the same tuning and graphics driver. It must have at most 0.2% loss, and be better by at least 3 times and 0.5 percentage points. If servers in one session disagree, that session doesn't count. If other servers were bad too, the problem isn't blamed on this one.

Matches from before packet totals were recorded can lead to **Watch** at 60 lost packets an hour, but not to **Consider blocking** or **No repeated issues**. Ping, lag spikes and FPS never cause advice. One address can host many games and its quality can change, so the advice describes your own connections only.
