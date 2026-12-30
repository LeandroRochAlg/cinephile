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

### Browse across folders

Add an **Active** source for a folder you use regularly and a **Backup** source for a drive you unplug. Cinephile reads files where they are, groups copies of the same title, and keeps indexed backup entries browsable when their drive is disconnected. Run **Scan folders** after adding or moving files. Successful probes are reused for unchanged files.

Switch between a list and a poster grid, search by title, file name, or director, and filter by source or resolution. Use the sidebar to browse films, series, documentaries, and docuseries. Sort by title, release year, file count, or occupied space. The sidebar shows Windows storage usage, grouping folders that resolve to the same volume.

### Choose a version or episode

Open a title to choose a file by source and resolution. For a series, pick a season and episode, then choose an available version. Cinephile reads episode names from filenames and can fill them from TMDB for matched series. It groups recognizable featurettes, trailers, and samples under their title when the folder identifies it.

Select **VLC**, **MPC-HC**, or **MPC-BE** to play the chosen file. The detail view shows its path and has a **Copy path** action.

![Season picker and episode list for a sample series](docs/series-episodes.webp)

### Inspect video, audio, and subtitles

Open a file's **Video**, **Audio**, or **Subtitles** tab to see its embedded streams and associated external tracks. The file details show size, duration, container, and bitrate. Track details can include resolution, codec, frame rate, bit depth, HDR, audio layout, and sample rate when reported by `ffprobe`.

Cinephile can identify languages from container tags, track titles, filenames, or text-subtitle samples. Dub, commentary, forced subtitle, and accessibility labels depend on track tags and names. Check **Unmatched tracks** for external files Cinephile could not confidently associate. Verify subtitle timing with the version you play.

![File inspector with two versions, a Letterboxd link, and embedded and external subtitle tracks](docs/media-tracks.webp)

### Find subtitles with OpenSubtitles

Open **Settings → Subtitle settings** to connect an OpenSubtitles.com account with your username and password. Add your preferred languages and drag the handles to reorder them, or use the up and down arrows with a handle focused. Sign-in is required for search and downloads. Select a video version or episode, then choose **Find subtitles**. Cinephile searches with the selected video's fingerprint and available title information. Results identify file matches and indicate when the edition is unverified. Click outside the subtitle dialog to return to the screen underneath it.

Save an SRT, ASS, SSA, or WebVTT subtitle alongside the video or open it with VLC or MPC. Cinephile uses its local storage when it cannot write to the video folder. If the video is already playing, copy the saved subtitle path and load it from the player.

![Subtitle search with sample results for The General, showing a file match, release information, and playback actions](docs/subtitle-search.webp)

### Match titles with TMDB or Wikidata

Use **Find title** to search for a match and confirm the entry yourself. To look up many titles, use **Find title information** and review uncertain matches afterward. Cinephile prefers an exact title and year. TMDB can also match a unique exact title within one year or a unique title when the year is unknown.

Wikidata is available without an account. To use TMDB, enter an [API Read Access Token](https://developer.themoviedb.org/docs/authentication-application) in **Settings → Title information** or set `CINEPHILE_TMDB_TOKEN`. Cinephile sends the search title to the selected provider when you request a lookup. TMDB fills missing artwork and credits while preserving your edits. Use **Edit information** to correct fields or add artwork and links yourself.

![Find title dialog with TMDB selected and The General shown as a candidate match](docs/title-matching.webp)

The title details link to the matched metadata source when one is available. **Open in Letterboxd** uses a saved link, a link from Wikidata, or [Letterboxd's TMDB shortcut](https://letterboxd.com/about/film-data/) for a matched film. Cinephile offers **Search on Letterboxd** when it has no direct link.

## Download progress

Enable the [qBittorrent Web UI](https://github.com/qbittorrent/qBittorrent/wiki/WebUI-API-(qBittorrent-5.0)) on a loopback address. In **Settings → Downloads · qBittorrent**, select **How to connect qBittorrent** for the setup steps available from Cinephile v0.2.2. Enter the Web UI address and credentials, then scan after a new file appears in an indexed folder. Cinephile shows the progress of indexed files in the library and in the file inspector. It shows an indeterminate indicator for recognized incomplete files such as `.!qB` or `.part` when a percentage is unavailable.

![Library list filtered to one source, with active and backup sources in the sidebar and an in-progress qBittorrent file](docs/sources-and-downloads.webp)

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
| `CINEPHILE_OPENSUBTITLES_API_KEY` | Supply the Cinephile OpenSubtitles consumer key during a local run or build. Release builds receive the application key from the matching repository secret. Subtitle search and download require signing in to an OpenSubtitles account. |
| `CINEPHILE_GITHUB_TOKEN` | Give the updater access to a private GitHub repository. |
| `CINEPHILE_RELEASE_REPOSITORY` | Set the GitHub `owner/repo` update channel at build time. Windows x64 builds without this variable skip release checks. |

Run checks with `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, and `cargo test --locked`.

Windows CI runs the checks on pull requests and on `main`. The release workflow builds the installer and portable packages on demand. It publishes them on a `v<version>` tag that matches `Cargo.toml`. See [CONTRIBUTING.md](CONTRIBUTING.md) to submit a change.

The [Flagcdn](https://flagcdn.com/) locale images depict the public-domain [Brazilian](https://commons.wikimedia.org/wiki/File:Flag_of_Brazil.svg) and [U.S.](https://commons.wikimedia.org/wiki/File:Flag_of_the_United_States.svg) flags.
Interface icons come from [Microsoft Fluent System Icons](https://github.com/microsoft/fluentui-system-icons) under the [MIT license](web/icons-LICENSE.txt).

The screenshots use a sample library with synthetic media tracks, a simulated qBittorrent transfer, and an example TMDB search result. Film artwork is in the public domain and comes from Wikimedia Commons. [A Trip to the Moon](https://commons.wikimedia.org/wiki/File:Le_Voyage_dans_la_lune.jpg), [The Cabinet of Dr. Caligari](https://commons.wikimedia.org/wiki/File:Das_Cabinet_des_Dr._Caligari.JPG), [The General](https://commons.wikimedia.org/wiki/File:The_General_(1926)_-_Movie_Poster.png), [The Kid](https://commons.wikimedia.org/wiki/File:The_Kid_(1921)_poster.jpg), [Safety Last!](https://commons.wikimedia.org/wiki/File:Safety_last_poster.jpg), [Sherlock Jr.](https://commons.wikimedia.org/wiki/File:Sherlock_jr_poster.jpg).
