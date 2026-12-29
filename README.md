# Cinephile

Cinephile is a Windows app for cataloging movies, series, documentaries, and docuseries across local folders and offline backup drives. Browse in English or Brazilian Portuguese and open a selected file in VLC, MPC-HC, or MPC-BE.

[Download Cinephile for Windows](https://github.com/LeandroRochAlg/cinephile/releases/latest) · [Contribute](CONTRIBUTING.md)

![Cinephile library in grid view with six classic films and two library folders](docs/library.webp)

## Windows setup

- **Windows installer** `cinephile-windows-x86_64-setup.exe` installs for the current user and adds Cinephile to the Start menu and Windows Installed apps.
- **Portable executable** `cinephile-windows-x86_64.exe` runs from any writable folder. The portable ZIP includes the same executable and documentation.

1. Install [FFmpeg](https://ffmpeg.org/download.html) so Cinephile can run `ffprobe`. On Windows, `winget install --id Gyan.FFmpeg --exact` installs it. Reopen Cinephile afterward, or enter the full path to `ffprobe.exe` in **Settings**.
2. Open Cinephile from the Start menu or run the portable executable. If the [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) is unavailable, Cinephile opens [the local library](http://127.0.0.1:8725) in your browser.
3. In **Settings**, add each library folder using its full path. Give it a label and choose **Active** or **Backup**. A folder marked as a backup is read in place and cached for browsing while it is disconnected.
4. Install [VLC](https://www.videolan.org/vlc/) or [MPC-HC](https://github.com/clsid2/mpc-hc/releases) if needed. The **Local tools** section accepts custom paths for portable VLC, MPC-HC, and MPC-BE installations.

The installer and portable executable share the same local settings and catalog. Close the portable app before switching to the installed copy. Uninstalling the application keeps the catalog and settings. The app listens on the IPv4 loopback address. Choose **System**, **Light**, or **Dark** in Settings. The system option follows your Windows appearance preference.

## Library and metadata

- Use **Scan folders** after adding or moving files. Cinephile reads media and sidecars in place and reuses successful probes for unchanged files. It lists featurettes, trailers, and samples with their titles when the folder identifies a parent title.
- Open a series, choose its season, and open an episode to inspect its available versions. Episode names come from filenames and, for matched series, TMDB season information. Each title shows the combined size of its displayed files and associated sidecars. Windows drive usage appears once per volume, even when multiple library folders use it.
- Choose a version or episode to see the file path, size, duration, container, aggregate and per-track bitrate, dimensions, codec, frame rate, bit depth, HDR signaling, and audio layout. Fields depend on the container and its streams. Windows supplies the icons of installed VLC and MPC players.
- The track list distinguishes embedded streams and external files. It records whether a language came from a container tag, a track title, a filename, or a text-subtitle sample. Untagged audio and image subtitles can be undetermined. Dub, commentary, forced subtitle, and accessibility labels depend on track tags and names. Cinephile lists ambiguous companion files under **Unmatched tracks**. Folder and episode associations do not establish timing compatibility with a particular release.
- Use **Find title** to pick a match from Wikidata or TMDB. **Find title information** prefers an exact title and year. For TMDB, it can also accept a unique exact title within one year or a unique title when the year is unknown. The result includes a review list for uncertain matches. TMDB fills missing artwork and credits while preserving existing edits.
- TMDB uses an optional [API Read Access Token](https://developer.themoviedb.org/docs/authentication-application), which can be saved in Settings or supplied as `CINEPHILE_TMDB_TOKEN`. Cinephile sends the search title to the selected provider when you request a lookup. Letterboxd links come from Wikidata or [Letterboxd's documented TMDB shortcut](https://letterboxd.com/about/film-data/). Entries without a direct link offer a Letterboxd search.

## Download progress

Enable the [qBittorrent Web UI](https://github.com/qbittorrent/qBittorrent/wiki/WebUI-API-(qBittorrent-5.0)) on a loopback address and enter its URL and credentials in **Settings → Downloads**. Cinephile reads per-file progress for indexed items through that connection. Recognized incomplete filename suffixes, such as `.!qB` and `.part`, show indeterminate progress when a percentage is unavailable. Scan the folders after starting a new file so it appears in the library.

## Updates and data

Release builds check GitHub Releases on startup by default. Choose **Check at startup and ask**, **Install automatically**, or **Off** in Settings. With a newer Windows release available, **Update and restart** downloads and verifies the executable against GitHub's SHA-256 digest before replacing it. Cinephile keeps the previous executable during restart and restores it if the new process fails to launch or exits during startup.

Settings, metadata edits, and the scan cache are stored under `%LOCALAPPDATA%\Cinephile`. Updates replace the executable independently of these files. Back up `settings.json` and `metadata.json` to move the configuration and edits to a new PC. `index.json` can be rebuilt by scanning the same folders. Windows encrypts saved credentials for the current Windows user. To view a saved TMDB token, use **Show token** in the desktop app and approve the Windows prompt. The prompt asks for consent or administrator credentials according to Windows policy. Re-enter credentials after moving the settings to another PC.

Updates require access to the repository's releases. For a private repository, launch with `CINEPHILE_GITHUB_TOKEN` set to a GitHub token with read access to the repository contents. Manual downloads from private releases require signing in with an account that can access the repository.

GitHub applies [request limits](https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api). Unauthenticated checks share the IP address budget. The release checker reports when that budget is exhausted.

## Development

Build with stable Rust and Cargo. On Windows, the standard MSVC Rust installation and Visual Studio C++ Build Tools are supported. Run the local app with `cargo run --locked`. Use `--browser` for a browser window, `--no-browser` for a headless server, or `--version` to print the installed version.

| Environment variable | Purpose |
| --- | --- |
| `CINEPHILE_HOME` | Use a different directory for settings, metadata, and the index. |
| `CINEPHILE_PORT` | Use a different loopback port. The default is `8725`. |
| `CINEPHILE_FFPROBE` | Use a particular `ffprobe` executable. |
| `CINEPHILE_TMDB_TOKEN` | Supply a TMDB API Read Access Token for lookups. |
| `CINEPHILE_GITHUB_TOKEN` | Give the updater access to a private GitHub repository. |
| `CINEPHILE_RELEASE_REPOSITORY` | Set the GitHub `owner/repo` update channel at build time. Windows x64 builds without this variable skip release checks. |

Run checks with `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, and `cargo test --locked`.

Windows CI runs the checks on pull requests and on `main`. The release workflow builds the installer and portable packages on demand. It publishes them on a `v<version>` tag that matches `Cargo.toml`. See [CONTRIBUTING.md](CONTRIBUTING.md) to submit a change.

The [Flagcdn](https://flagcdn.com/) locale images depict the public-domain [Brazilian](https://commons.wikimedia.org/wiki/File:Flag_of_Brazil.svg) and [U.S.](https://commons.wikimedia.org/wiki/File:Flag_of_the_United_States.svg) flags.
Interface icons come from [Microsoft Fluent System Icons](https://github.com/microsoft/fluentui-system-icons) under the [MIT license](web/icons-LICENSE.txt).

The screenshot shows a sample library with public-domain artwork from Wikimedia Commons. [A Trip to the Moon](https://commons.wikimedia.org/wiki/File:Le_Voyage_dans_la_lune.jpg), [The Cabinet of Dr. Caligari](https://commons.wikimedia.org/wiki/File:Das_Cabinet_des_Dr._Caligari.JPG), [The General](https://commons.wikimedia.org/wiki/File:The_General_(1926)_-_Movie_Poster.png), [The Kid](https://commons.wikimedia.org/wiki/File:The_Kid_(1921)_poster.jpg), [Safety Last!](https://commons.wikimedia.org/wiki/File:Safety_last_poster.jpg), [Sherlock Jr.](https://commons.wikimedia.org/wiki/File:Sherlock_jr_poster.jpg).
