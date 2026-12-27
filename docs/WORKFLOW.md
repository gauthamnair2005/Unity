# 3-Way Release & Isolation Strategy

Unity 7.8 uses a **3-tier development & release workflow** so you can experiment freely, test a full self-contained Unity 7.8 desktop locally, and publish only verified stable releases to GitHub—while keeping your host Ubuntu Unity desktop 100% untouched.

| Tier | Session in LightDM | Install Prefix | Systemd Target & Units | Compiz Profile | GitHub |
|---|---|---|---|---|---|
| **0. Host OS** | `Ubuntu Unity` (`unity.desktop`) | `/usr` | Host `unity-session.target` | `unity` | Untouched |
| **1. Bleeding Edge** | `Unity 7 Legacy` (`unity-legacy.desktop`) | `/opt/unity-legacy` | `unity-legacy-session.target` (`unity-legacy-*`) | `unity-legacy` | Local only — never pushed |
| **2. Local Unity 7.8** | `Unity 7.8` (`unity-7.8.desktop`) | `/opt/unity-7.8` | `unity-78-session.target` (`unity-78-*`) | `unity-7.8` | Built & tested locally in `~/Projects/Unity` |
| **3. Stable Unity 7.8** | `Unity 7.8` (GitHub release) | `/opt/unity-7.8` | `unity-78-session.target` (`unity-78-*`) | `unity-7.8` | Published to `github.com/gauthamnair2005/Unity` (`main` + tags) |

## Isolation Guarantees

- **Zero Shared Binaries or Settings Apps**: Unity 7.8 compiles and runs its own Compiz plugin (`libunityshell.so`), `unity-panel-service`, `unity-control-center` (and all 16 settings panels), `hud-service`, all 11 panel indicators, scope daemon, scope hosts, music player, Dash cleaner, and Home hierarchy shim from `/opt/unity-7.8`.
- **Dedicated Runtime Sockets & D-Bus Scopes**:
  - Bleeding Edge uses `$XDG_RUNTIME_DIR/unity-legacy-scopes.sock` and `com.canonical.Unity.Scope.Legacy.*`.
  - Unity 7.8 uses `$XDG_RUNTIME_DIR/unity-78-scopes.sock` and `com.canonical.Unity.Scope.Unity78.*`.
- **Clean Session Switching**: Logging into any of the three LightDM sessions stops lingering graphical units from the other sessions and resets Compiz/path environment variables on logout.

## Promotion Workflow

1. **Experiment in Tier 1 (Bleeding Edge)**: Prototype new ideas in your local `unity-legacy` tree (`/opt/unity-legacy`). Never push experimental code directly to GitHub.
2. **Integrate & Test in Tier 2 (Unity 7.8 Local)**: Port verified changes into `~/Projects/Unity`, rebuild into `/opt/unity-7.8` via `./scripts/build-all.sh`, log into **Unity 7.8** in LightDM, and verify everything end-to-end.
3. **Promote to Tier 3 (Stable on GitHub)**: Once verified in Tier 2, commit cleanly in `~/Projects/Unity`, tag a release (e.g. `git tag -a v7.8.0 -m "Unity 7.8.0"`), and `git push origin main --tags`.

---

> **AI-Assisted Development Note:** This workflow documentation and the Unity 7.8 project were developed with AI-generated assistance following a structured roadmap, deliberate prompts, and human-directed inputs, with thorough verification before every release promotion.
