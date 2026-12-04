# Roadmap

What might come next for PlayScope. Nothing here is promised, and the order isn't fixed. Finished work moves to the [changelog](CHANGELOG.md).

## Planned

### Friends sending their stats to your server

Friends could choose to send their matches to your dashboard from their own homes, through Cloudflare Tunnel. The tunnel could be an optional part of the Docker setup, so no router ports need opening.

- Off by default for the server, and each friend opts in on their own PC.
- The app uploads over plain HTTP straight to InfluxDB today. This needs HTTPS, and an upload address that can be reached without exposing the database.
- Each friend gets their own upload token, which can be cancelled without affecting anyone else.
- The dashboard has no login, so it needs one before it can be opened from outside. Uploads could come first, with the dashboard staying on the home network.
- Friends can see what is sent before they agree, and can stop at any time. Decide how their existing matches get deleted.

### Single-player games

Record games such as Microsoft Flight Simulator and GTA V, for FPS, frame times, temperatures and tuning.

- A match starts when PlayScope sees steady online game traffic. Offline play needs another way to start and stop, such as the game running in front.
- Chosen per game, so launchers and tools aren't recorded by accident.
- Shown as play sessions, without lag, packet loss or server ratings.
- Games from outside Steam, including the Xbox app and Epic, need to be recognised too.

### More detail for The Finals

Work with [finals.id](https://finals.id) to add the map and mode to each match, and possibly the result, then filter and compare by them. Map and mode affect FPS, so this would make driver and tuning comparisons fairer.

- First find out what finals.id can share, whether it has an API, and whether its owners are happy for PlayScope to use it.
- Match its records to PlayScope's by player and start time, and leave the map and mode empty when it isn't clear.
- Optional, and set up separately for each player. PlayScope should never ask for a game account's password.
- If it can't provide this, choosing the map and mode by hand after a match is the fallback.

### More stats

Record more about the display and the game's settings, starting with FreeSync.

- Show whether FreeSync is supported, whether it is turned on, and whether it was working during the match. These are three different things, and the last is the hardest to find out.
- Include G-Sync and other variable refresh rate displays where possible.
- Record resolution, refresh rate, HDR, V-Sync and frame rate limits, to compare matches fairly.
- Show how much of a match was spent inside the display's FreeSync range.

### Stutter detection

Count the stutters in each match and say what probably caused them: the graphics card, or the CPU or game. Today the dashboard charts the longest frame each second, but doesn't count stutters or look for a cause.

- The Windows app would check each frame as it arrives from PresentMon, and count those that took much longer than the ones around them.
- A stutter is put down to the GPU or CPU only if that part's busy time jumped in the same frame. Otherwise the cause is shown as unclear.
- Matches already recorded can get an estimate from their second-by-second data, marked as one.
- Show stutters on the match page, and compare them between drivers, tuning profiles and PCs.
- Keep them separate from lag spikes, which come from the connection.

### In-game overlay

Show FPS, 1% low, temperatures, ping and packet loss over the game, with a choice of what appears and where. The aim is to need less software, not more.

- Try PlayScope's own overlay first: a see-through window on top of the game, with nothing else to install. It may not show over games in exclusive full screen.
- RTSS (RivaTuner Statistics Server) is the other option, and works in more games. But it is another program to install, and it hooks into the game to draw, which some anti-cheat software objects to. It would only be for people who choose it.
- Off by default, and measured to make sure it doesn't cost FPS.

### Game thumbnails

Show each game's artwork on the dashboard, in the match lists, sessions and Live page.

- Steam games can be looked up by their Steam app ID, which the Windows app can already find on the PC but doesn't send.
- The server would download and keep the pictures, so the web page still loads nothing from other sites. It needs a setting to turn this off.
- Games without artwork get a plain placeholder, or a picture you choose.

### Themes

- A light theme for the dashboard, which is only dark today, and an option to follow the device.
- A choice of accent colours, with charts still readable in each.
- The same choices in the Windows app.

### A better-looking Windows app

Improve the design of the main window, settings and first-time setup. The main window is a fixed size today, so look at resizing and high-DPI screens as well.

### Linux

Record games on Linux gaming PCs, including Steam Deck and Windows games running through Proton. The dashboard already runs on Linux.

- Network events, frame rate and sensors all come from Windows-only tools today, so each needs a Linux replacement.
- A first version could cover Steam games and network quality, with FPS and sensors after that.

## Maybe

### SwiftBot

Connect to [SwiftBot](https://github.com/johnwatso/SwiftBot), a Discord bot app for Mac. It could post a summary after a play session, answer a command such as "how was my last match?", or warn a channel when a server is having a bad night. Posting would be opt-in for each person. A small, documented read-only API on the dashboard would let other tools do the same.

## Other ideas

Not planned yet, but they fit with the above.

- **Notes and tags on matches**, such as "new router" or "DLSS on", to filter and compare by.
- **Before and after:** point out when FPS, temperatures or packet loss changed after a driver update or tuning change.
- **Export and delete from the dashboard:** download matches as CSV, and remove a match, a PC or a friend's data.
- **Tuning details for NVIDIA and Intel cards.** Only AMD cards are covered today.
- **Code signing for the installer**, so Windows stops warning about it.

## Always

- PlayScope itself stays out of games: no reading their memory, injecting code or altering traffic.
- It should need as little extra software as possible.
- Your data stays on your own machines unless you choose to send it somewhere.
- The basic setup stays one command and one installer. Everything above is optional.
