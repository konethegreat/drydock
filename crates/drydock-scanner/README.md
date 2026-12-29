# drydock-scanner

High-speed, local-first disk scanner and bloat signature matcher.

## Responsibilities

- Traverse local volumes into a compact arena-allocated tree (contiguous node vector, `u32` indices, interned extensions, shared UTF-8 string pool).
- Implement platform-native fast paths behind one trait:
  - Windows (NTFS): `$MFT` direct parsing when elevated, parallel `GetFileInformationByHandleEx` (`FileIdBothDirectoryInfo`) fallback without admin rights.
  - macOS (APFS): `getattrlistbulk` batch traversal with clone/space-sharing awareness.
  - Linux (ext4/btrfs/ZFS): `getdents64` + `statx` with mount-boundary guards and `(dev, ino)` hardlink deduplication.
- Match known regenerable bloat locally (GPU shader caches, browser caches, `node_modules`, Cargo `target`, Python virtual environments, Windows Update leftovers, Docker/WSL VHDX images, orphaned installers).
- Return compact summaries (`get_storage_overview`, `inspect_directory`, `find_known_caches`) so raw full-drive listings never need to be sent to an LLM.

## Boundaries

- **Side effects:** Read-only filesystem inspection only. Cannot delete, move, or alter files.
- **Dependencies:** `drydock-core` plus platform filesystem crates.

## Test Strategy (M1)

- Fixture directory tree tests for nested bloat categories, symlinks/junctions, hardlink deduplication, and permission-denied subtrees.
- Benchmark tracking scan latency and peak RAM on a realistic local directory tree.
