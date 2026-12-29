# Contributing to Drydock

Thank you for contributing to Drydock. Because this software inspects user files and modifies OS configuration, safety and predictability take priority over cleverness or speed of shipping.

## Prerequisites

- **Rust:** Stable toolchain (`rustup`, `rustc`, `cargo`).
- **Node.js:** Current LTS release and `npm` (for `apps/desktop` starting in Milestone M5).
- **Windows Build Tools (v1 primary target):** MSVC C++ Build Tools and WebView2 Runtime (required by Tauri v2).
- **GitHub CLI (`gh`):** For opening and reviewing pull requests.

## Sequential Build Discipline

On machines with limited RAM (16 GB or less, such as the primary 11.4 GB dev laptop), run builds and tests **sequentially**:

- Finish `cargo test` for one crate group before launching another Cargo or Node build.
- Avoid running `cargo build` and `npm run build` in parallel.

## Repository Rules

1. **Branch and PR workflow:** Branch from `main` using `<type>/<short-slug>` (`feat`, `fix`, `docs`, `chore`, `refactor`). Make small, atomic conventional commits. Open a pull request, review your own diff (`gh pr diff`), fix issues, and verify builds and tests pass.
2. **Language boundaries:** Core scanning, probes, policy enforcement, rollback, keyring storage, and agent orchestration belong in Rust (`crates/drydock-*`). UI belongs in TypeScript + React 19 + Tailwind CSS (`apps/desktop`).
3. **Plain, complete writing and code:**
   - Do not use em-dashes (U+2014) or en-dashes (U+2013) anywhere in code, docs, UI strings, commit messages, or PR descriptions. Use hyphens, colons, or periods.
   - Do not commit unfinished stubs or deferred-work markers. Ship complete behavior with explicit error handling.
   - Write direct, specific prose without hype or filler adjectives.
4. **Living Markdown:** Whenever behavior, architecture, commands, or safety rules change, update the affected `.md` files (`README.md`, `ARCHITECTURE.md`, `SAFETY_MODEL.md`, `ROADMAP.md`, or crate READMEs) in the same PR.

## Safety Review Checklist

Every pull request that touches `crates/drydock-actions`, `crates/drydock-agents`, or `crates/drydock-byok` must satisfy all of these checks:

- [ ] No mutating code path bypasses the deterministic Policy Gate in `drydock-actions`.
- [ ] All target paths are canonicalized before Policy Gate evaluation (no symlink/junction escapes).
- [ ] Default file removal uses Recycle Bin or timed quarantine, never direct permanent unlink.
- [ ] Pre-action state is written to the SQLite rollback journal and JSONL audit log before mutating the system.
- [ ] New Tier 3 script lint rules include unit tests for both blocked and allowed patterns.
- [ ] API keys, tokens, and `.env` contents are never written to logs, errors, SQLite, or LLM payloads.
- [ ] Automated tests pass for both success paths and rejection/rollback paths.

## Reporting Security Issues

If you discover a Policy Gate bypass, path-traversal bug, prompt-injection escape, or credential leak, do not post exploit details in public issues if they put active users at risk. Open a private security advisory on GitHub or contact the maintainer (`konethegreat`).
