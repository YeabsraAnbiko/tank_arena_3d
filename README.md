# Tank Arena 3D

A Rust + [macroquad](https://macroquad.rs) 3D port of the LÖVE2D Tank Arena.
Runs on Linux, Windows and Android with the same code.

**Controls**

Chase view (default) - "drive" scheme:
| Action | Keyboard / mouse | Touch |
|---|---|---|
| Drive | W/A/S/D or arrows: tank goes that way on screen (W away, S toward you, A left, D right) | left stick |
| Aim turret + camera | mouse, or Q/E | drag right side |
| Fire | left click / Space (auto-fire, 5-round magazine) | FIRE button |
| Boost | Shift (stamina bar) | BOOST button |
| Reload | R | RELOAD button |
| Pause | Esc / P | - |
Dotted line previews your shot including bounces.

Map view (classic): tap = fire, hold = drive.
Other keys: C toggle view, M mute, F fullscreen; menu 1/2/3/S/H/Enter.
Settings has an aim-sensitivity slider.
and drive · release = spin again. Desktop extras: Space = tap/hold, C = switch
camera, Esc = back.

**Features:** textured meadow that fills the whole screen, brick walls, sky, trees and hills ·  3D arena with chase or map camera · bouncing bullets (2 bounces) ·
5-round magazine with reload · friendly-fire immunity between teammates ·
random crates (repair, reload, nitro, rapid fire, shield) · practice vs 3 bots ·
LAN multiplayer 1v1 / 2v2 / 4v4 with auto-discovery on WiFi or a phone hotspot,
auto team balance, rematch without reconnecting · player names shown in-game ·
volume settings · How to Play · elimination banner and spectating ·
fully touch-driven UI including an on-screen keyboard (no physical keyboard needed).

## Build: Linux

```bash
sudo apt install build-essential pkg-config libasound2-dev libx11-dev libxi-dev libxcursor-dev libxrandr-dev libgl1-mesa-dev
cargo run --release
# binary: target/release/tank_arena_3d
```
(Fedora: `sudo dnf install alsa-lib-devel libX11-devel libXi-devel mesa-libGL-devel`.)

## Build: Windows

Easiest is natively on Windows: install Rust (rustup, MSVC toolchain), then

```powershell
cargo build --release
# target\release\tank_arena_3d.exe  (single file, nothing else to ship)
```

Cross-compiling from Linux/zsh instead:

```bash
sudo apt install mingw-w64
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
# target/x86_64-pc-windows-gnu/release/tank_arena_3d.exe
```
Allow the game through Windows Firewall (private networks) the first time you host.

## Build: Android (APK)

Using the Docker image maintained for macroquad (no local Android SDK needed):

Crates come from the local `vendor/` folder, so the container downloads none.
Keep this in `.cargo/config.toml` in the project root:

```toml
[source.crates-io]
replace-with = "vendored-sources"

[source.vendored-sources]
directory = "vendor"
```

Run `cargo vendor` on your computer first, and again whenever dependencies
change.

The `notfl3/cargo-apk` image ships an older Rust than the dependencies need, so
build a local image with a newer one. Download the compiler once (about 150 MB;
`wget -c` resumes if the connection drops), then build the image from it:

```bash
mkdir -p toolchain && cd toolchain
for f in rustc-1.97.0-x86_64-unknown-linux-gnu \
         rust-std-1.97.0-x86_64-unknown-linux-gnu \
         rust-std-1.97.0-aarch64-linux-android \
         rust-std-1.97.0-armv7-linux-androideabi; do
  until wget -c https://static.rust-lang.org/dist/$f.tar.xz; do sleep 10; done
done
cd ..
docker build -t tank-apk -f Dockerfile toolchain
```

Then, from the project root:

```bash
docker run --rm --network none -e CARGO_NET_OFFLINE=true \
  -v "$(pwd)":/root/src -w /root/src -v tank-apk-keys:/root/.android tank-apk \
  cargo quad-apk build --release
# APK: target/android-artifacts/release/apk/tank_arena_3d.apk
adb install -r target/android-artifacts/release/apk/tank_arena_3d.apk
```
The release APK is debug-signed, which is fine for sideloading. For the Play
Store, sign it with your own keystore (see the cargo-quad-apk docs).

## Playing over LAN

1. Everyone joins the same WiFi (or the host's phone hotspot).
2. One player taps **HOST LAN GAME**. Others tap **JOIN LAN GAME**: the host is
   found automatically and you land in the lobby. The host can switch 1v1/2v2/4v4
   and tap **START**.
3. If auto-discovery is blocked by the network, tap **ENTER IP MANUALLY** and type
   the IP shown on the host's lobby screen. UDP port **22122** must be reachable.

## Tests

```bash
cargo test        # simulation rules + LAN protocol over loopback + settings
```

## Layout

| file | what |
|---|---|
| `src/sim.rs` | headless rules: tanks, bullets, pickups, AI, snapshots |
| `src/net.rs` | UDP host/client, discovery, teams, rematch |
| `src/gfx.rs` | 3D models, procedural pixel-art ground, particles, cameras |
| `src/ui.rs` | touch UI + on-screen keyboard |
| `src/audio.rs` | embedded sound effects and music |
| `src/settings.rs` | name / volume / camera settings (file next to the game) |
| `src/main.rs` | screens and game loop |

Settings are saved to `tank_arena_3d_settings.txt` in the working directory when
writable (on Android the defaults are used if the app folder is read-only).

Font: `assets/fonts/font.ttf` is Press Start 2P (SIL Open Font License 1.1, license text embedded in the font file).

## Arena, tanks and the garage
- The arena is now 1440x800 (was 960x640) with a brick wall, ponds (tanks cannot enter, bullets fly over), mud (slows tanks), crate stacks, trees, concrete blocks, sandbags, rocks and a central watch tower. The layout is fixed and mirrored left/right.
- Four tank classes, picked in the **GARAGE** (menu button or `G`): Standard, Scout (fast, 2 armour), Heavy (slow, 5 armour), Gunner (8 rounds, rapid fire). Your choice is saved and sent to the host in LAN games; bots use a mix of classes.
- How to Play is paged (PREV / NEXT, or the arrow keys).

## Touch options (Settings)
- **Touch aim:** drag the right side, or a floating right stick.
- **Touch move:** LEFT STICK (twin-stick), or AIM + DRIVE BUTTON: you only aim; the tank turns to where you aim and moves forward while you hold DRIVE (REV backs up).
- Settings are saved immediately. On Android they live in the app's private storage, so they survive restarts.


## Capture the Flag tournament

Pick **CTF VS BOTS** on the menu for a solo run, or switch the host lobby to **GAME: CTF** for LAN play.
Bots fill every empty slot (they are replaced as people join). Steal the enemy flag and bring it to your own
base while your flag is safe at home. Destroyed tanks respawn after 4 s. Purple mystery boxes hold one item at
a time (bomb mine, shield, spread shot), used with **V** or the ITEM button. The 4 minute tournament keeps the
score secret and reveals it, with a scoreboard, at the end.

CTF is played in the **Foundry** arena: machine gates guard each base and fire single straight shots every 2.6 s (the barrel glows first). Gate shots never hurt the gate's own team; shields block them. The arena has no fence, just a painted boundary line.

Three arenas, chosen on the menu (key A) or by the host in the lobby: **Meadow** (the original), **Foundry** and **Facility** (a steel bunker with a grated corridor and turret bays). Foundry and Facility have machine gates that work in every game mode.

## Lighting

Surfaces are shaded with a physically based model (GGX specular, Fresnel, roughness and metalness per part) lit by a sun plus sky/ground light, and the sun casts real shadows from a shadow map (`src/pbr.rs`). Turn shadows off in Settings on slower phones. If the GPU rejects the shaders the game falls back to the old flat shading.

## Feel

- **Mass and inertia:** tanks ease up to speed and coast to a stop instead of snapping; a heavy tank is slower to start and stop than a scout (`sim::inertia`).
- **Follow-through:** the hull pitches and rolls on springs when accelerating, braking, turning, firing or taking a hit; the turret recoils on every shot; the chase camera pulls back, widens and shakes with speed, shots and hits.
- **Cues in the world:** ammo, reload and boost rings are painted on the ground behind your tank; damaged tanks smoke; boosting shows exhaust flames and dust; bullets leave a fading streak.
- **Motion blur:** a radial / sideways blur while boosting or whipping the view round (Settings: BLUR ON/OFF).
