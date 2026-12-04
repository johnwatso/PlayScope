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

Record the map and mode of each match, and possibly the result, then filter and compare by them. Map and mode affect FPS, so this would make driver and tuning comparisons fairer.

- First find out whether Embark offers a permitted way to get this with an Embark ID. It may not.
- Signing in would be optional, and PlayScope should never ask for an Embark password.
- Reading the game's memory or traffic contents is ruled out, because of anti-cheat.
- If there is no permitted source, choosing the map and mode by hand after a match is the fallback.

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

- It stays out of games: no reading their memory, injecting code or altering traffic.
- Your data stays on your own machines unless you choose to send it somewhere.
- The basic setup stays one command and one installer. Everything above is optional.
