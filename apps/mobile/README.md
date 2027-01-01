# Drydock Mobile (Phase 2)

Reserved directory for Phase 2 mobile applications reusing `drydock-core` and `drydock-byok`. Mobile implementation begins only after the Windows 11 desktop app (Milestones M1 through M5) is stable and verified.

## Planned Platform Scope

### Android
- Local storage analysis and duplicate/download cleanup via `MANAGE_EXTERNAL_STORAGE` (direct APK sideloading or justified Play distribution).
- Optional Shizuku / ADB-over-Wi-Fi backend for deeper cache clearing and workload tuning beyond standard app permissions.

### iOS
- Respects Apple's strict application sandbox: no third-party app can crawl the raw filesystem, clear other apps' caches, or toggle system gaming flags.
- Focused on Photos library cleanup (duplicates, large videos, blurry shots via PhotoKit), user-picked Files folders, and acting as a paired remote companion to monitor and trigger approved actions on desktop Drydock machines.
