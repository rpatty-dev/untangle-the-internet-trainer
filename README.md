# Untangle The Internet Trainer (cheats & mod menu)

A small, free, open-source **trainer for Untangle The Internet** (Steam demo). Add data (bytes) in MB, GB, TB or PB, unlock the game's hidden **developer admin panel** (fly, walk speed, max upgrades, clean all), **plug in the cable you're holding** and **zip-tie every cable** with one key.

Single-player only. Unofficial fan tool: not made by or affiliated with the developers.

![Rust](https://img.shields.io/badge/made%20with-Rust-orange) ![Windows](https://img.shields.io/badge/platform-Windows-blue) ![License: MIT](https://img.shields.io/badge/license-MIT-green)

## Features

| Feature | How |
|---|---|
| **Add data / money** | Type an amount, pick B / KB / MB / GB / TB / PB, press **Add**. Quick buttons: +100 MB, +10 GB, +1 TB, +1 PB |
| **Live balance** | Your current data balance, updated 4 times a second |
| **Admin panel unlock** | One click unlocks the game's built-in developer panel. Press **F10** in game for: fly through walls, walk speed, game speed, max upgrades, add bytes, clean all, connect all, complete sector, teleport |
| **Plug held cable** | Press **F6** while holding a cable: it goes straight into its correct ports |
| **Zip-tie all** | Press **F7**: every connected cable gets zip-tied, without using up your ties |

## How to install (Steam)

1. Download **UntangleTrainer.zip** from the [latest release](../../releases/latest).
2. Unzip it anywhere, for example to your Desktop. Keep `UntangleTrainer.exe` and `untangle_hook.dll` in the same folder.
3. In Steam, install **Untangle The Internet Demo** if you haven't yet.

## How to use

### Admin panel (optional, do this once)

1. **Close the game.**
2. Open `UntangleTrainer.exe` and click **Unlock** next to *Admin panel*.
   - The trainer finds the game through your Steam libraries. If it says *Game folder not found*, copy the trainer files into the game folder (in Steam: right-click the game → **Manage** → **Browse local files**) and run it from there.
   - A backup is saved as `GameAssembly.dll.orig`.
3. Start the game from Steam, load a save and press **F10**.

To undo: click **Lock again** with the game closed, or in Steam right-click the game → **Properties** → **Installed Files** → **Verify integrity of game files**.

### Cheats while playing

1. Start the game from Steam and load a save.
2. Open `UntangleTrainer.exe`. It finds the game by itself; the first scan takes about 10 seconds, then the dot turns green: **Attached**.
3. Add data with the **Add data** box. Press **F6** (plug held cable) or **F7** (zip-tie all) in game, or use the buttons in the trainer.

Keep the trainer open while you play: F6 and F7 only work while it runs.

## FAQ

**My antivirus flags it.** Trainers read and write another program's memory, and this one loads a small DLL into the game for F6/F7. Antivirus tools often flag that pattern. The full source is here: build it yourself if you prefer (see below).

**It says "Unsupported game version".** The admin unlock only patches the exact demo build it was made for (0.1.4111) and refuses anything else, so a game update can never be damaged. The data editor, F6 and F7 find the game's code by name and should survive updates.

**Does it work in multiplayer?** No. Use it in solo games. The admin panel itself says admin actions are solo only, and the game marks runs that used the admin panel so they don't count on leaderboards. Please don't use cheats to post leaderboard runs.

**Will it break my save?** It changes your in-game values like any cheat. Back up your saves first if you care about them:
`%USERPROFILE%\AppData\LocalLow\Loudbox Games\Untangle The Internet\UntangleTheInternet\saves`

## Build from source

Needs [Rust](https://rustup.rs) on Windows (x64).

```powershell
cargo build --release                      # trainer -> target\release\untangle-trainer.exe
cargo build --release --manifest-path hook\Cargo.toml   # F6/F7 hook -> hook\target\release\untangle_hook.dll
```

Put `untangle_hook.dll` next to the trainer exe.

## How it works

- **Data editor:** the trainer opens the game process (no injection), finds the IL2CPP class `HallState` by name in memory, follows `HallState.Instance.Bytes` (a Netcode `NetworkVariable<long>`) and reads or writes its value. Nothing is hard-coded to an address.
- **F6 / F7:** `untangle_hook.dll` is loaded with a Windows message hook on the game's window thread, so it runs on Unity's main thread. It calls the game's own methods through the exported IL2CPP API: `CableSystem.ConnectForTest` for the held cable, `ZipTies.HostDressThrough` for every cable.
- **Admin panel:** the game ships a developer panel that is switched off in public builds. The unlock changes 3 bytes so `AdminPanel.get_Allowed` returns true.

## Credits

Untangle The Internet is made by Loudbox Games. If you like the demo, wishlist or buy the full game on Steam.

Released under the MIT License.
