# Unity 7.8 Dash Scopes & Lenses Reference

All 10 online/hybrid scopes are **100% free, account-free, and require zero API keys**.

## Home Dash Display Hierarchy

Enforced deterministically by `scopes/unity-78-home-order.c` (`libunity-78-home-order.so`) and `com.canonical.Unity.Lenses` settings:

1. **Applications** (`applications.scope`) — local programs first
2. **Files & Folders** (`files.scope`) — local files second
3. **Reference / Wikipedia** (`reference.scope`) — shown immediately below local results whenever a Wikipedia article matches
4. **Photos / Pictures** (`photos.scope`)
5. **News** (`news.scope`)
6. **Rest**: AI Chat → Weather → Videos → Music → Shopping → Books → Recipes

Empty categories are automatically hidden by Unity Dash.

## Supported Scopes, Specifiers & Filters

| Scope | Specifiers | Backends (Account-Free) | Dash Filters | Tile Style |
|---|---|---|---|---|
| **Knowledge** | `wiki:`, `info:`, `calc:` | Wikipedia API, Wikidata, DuckDuckGo, local math evaluator | `Wikipedia`, `Quick Facts`, `Calculator` | Horizontal Cards |
| **Photos** | `photo:`, `photos:`, `image:` | Local `~/Pictures`, Wikimedia Commons | `Wikimedia Commons`, `My Photos` | Cover Grid |
| **News** | `news:`, `tech:`, `headline:` | Google News RSS (with publisher logos), Hacker News Algolia | `Top Headlines`, `Tech & Hacker News` | Horizontal Cards |
| **AI Chat** | `chat:`, `ai:`, `ask:`, `bot:` | Kilo Free Gateway + Pollinations.ai (raced concurrently) | `Concise`, `Detailed`, `Code / Terminal` | Horizontal Cards |
| **Weather** | `weather:`, `forecast:`, `temp:` | Open-Meteo Geocoding & Forecast, GeoJS IP fallback | — | Horizontal Cards |
| **Videos** | `yt:`, `youtube:`, `video:`, `movie:`, `tv:` | YouTube search, Apple TV store, TVMaze, local `~/Videos` | `YouTube`, `Movies Store`, `TV Shows`, `My Videos` | Cover Grid |
| **Music** | `music:`, `song:`, `play:`, `ytm:` | JioSaavn (full-length stream), Audius, iTunes Store, local `~/Music` | `Full Songs`, `Audius`, `Music Store`, `My Music`, `YouTube Music` | Cover Grid |
| **Shopping** | `shop:`, `amazon:`, `buy:`, `price:` | Public Amazon search, DuckDuckGo & Amazon suggestions | — | Horizontal Cards |
| **Books** | `book:`, `books:`, `ebook:` | Apple Books Store, Open Library | `Books Store`, `Open Library` | Cover Grid |
| **Recipes** | `recipe:`, `recipes:`, `cook:`, `food:` | TheMealDB (full 20 ingredients & steps on click) | — | Horizontal Cards |

## Lazy Click-Time Description Hydration

- **During Search**: Scopes fetch only titles, 1-line subtitles, and lightweight thumbnails (no full Wikipedia articles, YouTube descriptions, recipe instructions, 5-day forecasts, or book synopses are preloaded).
- **On Click (Preview)**: `unity-78-scope-host` requests `{"cmd": "detail", ...}` from `unity-78-scope-daemon`, which fetches and formats the full description cleanly at paragraph/sentence boundaries for the Dash Preview scroll pane—and **never retains** the detail entry after returning it.

## Provider Icon Resolution

When a web resource (especially News articles) has no thumbnail:
1. Extracts the real publisher domain (e.g. `<source url="https://www.reuters.com">` in Google News RSS, or external article host on Hacker News) and resolves its 128×128 logo via `faviconV2`.
2. For click-time News Previews, checks `<meta property="og:image">` / `twitter:image` to show the real article photo when available.
3. Falls back to 11 custom 128×128 vector badges in `scopes/icons/provider-*.svg`.

## In-Dash & Background Full-Song Playback

- `scopes/unity-78-music-player` exposes both `com.canonical.Unity.Lens.Music.PreviewPlayer` (GStreamer 1.0 `playbin`) and `org.mpris.MediaPlayer2.unitydashmusic`.
- Clicking **Play in Background** lets full songs keep playing after Dash closes, with Pause/Resume/Stop controls in the top-panel **Sound Indicator**.

## Zero-Disk-Cache Cleaner

- `scopes/unity-78-dash-cleaner` monitors `com.canonical.Unity.Scope.SetViewType` per D-Bus scope path.
- Switching lenses does **not** clear caches; closing the Dash triggers `scopes/unity-78-dash-clean`, which clears any stray files, sends `SIGUSR1` to `unity-78-scope-daemon` (wiping RAM + `gc.collect()`) and all scope hosts, and stops non-background audio while preserving active background Dash music until playback stops.

---

> **AI-Assisted Development Note:** The Unity 7.8 Dash scopes pipeline and this reference were developed with AI-generated assistance following a structured roadmap, careful prompts, and human review, and have been thoroughly tested and verified.
