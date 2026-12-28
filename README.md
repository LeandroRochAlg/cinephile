# Cinephile

Cinephile is a local Rust catalog for movies, series, documentaries, and docuseries. It groups copies and episodes across configurable folders, including offline backups. Browse in English or Brazilian Portuguese and open a selected file in VLC, MPC-HC, MPC-BE, or the system player.

## Windows setup

1. Download `cinephile-windows-x86_64.zip` from [GitHub Releases](https://github.com/LeandroRochAlg/cinephile/releases) and extract it into a folder you can write to.
2. Install [FFmpeg](https://ffmpeg.org/download.html) so Cinephile can run `ffprobe`. On Windows, `winget install --id Gyan.FFmpeg --exact` installs it. Reopen Cinephile afterward, or enter the full path to `ffprobe.exe` in **Settings**.
3. Run the Cinephile executable to open its Windows window. If the [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) is unavailable, Cinephile opens [the local library](http://127.0.0.1:8725) in your browser.
4. In **Settings**, add each library folder using its full path. Give it a label and choose **Active** or **Backup**. A folder marked as a backup is read in place and cached for browsing while it is disconnected.
5. Install [VLC](https://www.videolan.org/vlc/) or [MPC-HC](https://github.com/clsid2/mpc-hc/releases) if needed. The **Local tools** section accepts custom paths for portable VLC, MPC-HC, and MPC-BE installations.

The executable and interface are packaged together. The app listens on the IPv4 loopback address. Close the Windows window or use **About → Quit Cinephile** to stop it. Choose **System**, **Light**, or **Dark** in Settings. The system option follows your Windows appearance preference.

## Library and metadata

- Use **Scan folders** after adding or moving files. Cinephile reads media and sidecars in place and reuses successful probes for unchanged files. It lists featurettes, trailers, and samples with their titles when the folder identifies a parent title.
- Choose a version or episode to see the file path, size, duration, container, aggregate and per-track bitrate, dimensions, codec, frame rate, bit depth, HDR signaling, and audio layout. Fields depend on the container and its streams. Cinephile samples frames for HDR10+ when a release name indicates it and shows Dolby Vision profiles when the stream identifies them.
- The track list distinguishes embedded streams and external files. It records whether a language came from a container tag, a track title, a filename, or a text-subtitle sample. Untagged audio and image subtitles can be undetermined. Dub, commentary, forced subtitle, and accessibility labels depend on track tags and names. Cinephile lists ambiguous companion files under **Unmatched tracks**. Folder and episode associations do not establish timing compatibility with a particular release.
- Use **Find title** to pick a match from Wikidata or TMDB. **Find title information** fills entries with known years when there is one exact title-and-year match. With TMDB selected, it also fills missing posters on titles already matched. Use **Edit information** to correct titles and categories, add a cover URL, or supply a direct Letterboxd link. Artwork is shown when a local `poster`, `cover`, or `folder` image or a provider poster is available.
- TMDB uses an optional [API Read Access Token](https://developer.themoviedb.org/docs/authentication-application), which can be saved in Settings or supplied as `CINEPHILE_TMDB_TOKEN`. Cinephile sends the search title to the selected provider when you request a lookup. Letterboxd links come from Wikidata or [Letterboxd's documented TMDB shortcut](https://letterboxd.com/about/film-data/). Entries without a direct link offer a Letterboxd search.

## Updates and data

Release builds check GitHub Releases on startup by default. Choose **Check at startup and ask**, **Install automatically**, or **Off** in Settings. With a newer Windows release available, **Update and restart** downloads and verifies the executable against GitHub's SHA-256 digest before replacing it. Cinephile keeps the previous executable during restart and restores it if the new process fails to launch or exits during startup.

Settings, metadata edits, and the scan cache are stored under `%LOCALAPPDATA%\Cinephile`. Updates replace the executable independently of these files. Back up `settings.json` and `metadata.json` to move the configuration and edits to a new PC. `index.json` can be rebuilt by scanning the same folders. The settings file can contain a TMDB token.

Updates require access to the repository's releases. For a private repository, launch with `CINEPHILE_GITHUB_TOKEN` set to a GitHub token with read access to the repository contents. Manual downloads from private releases require signing in with an account that can access the repository.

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

The Windows workflow builds the executable on demand. It publishes the Windows executable and ZIP on a `v<version>` tag that matches `Cargo.toml`. Use two spaces for indentation. Keep commit subjects in English and use `type: action to achieve an outcome`.

The [Flagcdn](https://flagcdn.com/) locale images depict the public-domain [Brazilian](https://commons.wikimedia.org/wiki/File:Flag_of_Brazil.svg) and [U.S.](https://commons.wikimedia.org/wiki/File:Flag_of_the_United_States.svg) flags.
Interface icons come from [Microsoft Fluent System Icons](https://github.com/microsoft/fluentui-system-icons) under the [MIT license](web/icons-LICENSE.txt).
