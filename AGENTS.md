# Vmotion v2 Repository

This is a native Rust + C++20 GPU programmable video, AE motion graphics, multi-track NLE, AI music DAW, and 3D modeling workstation (`vmotion` CLI/MCP + `vmotion-studio` native desktop app). The application never calls AI models; external agents author `video.tsx` / `.vmotion.json` / `.vmmusic.json` / `.vm3d.json` and operate the CLI or Compact 15-Tool MCP.

- To create videos *with* Vmotion (not develop it), follow the Agent Skill in `skills/vmotion/SKILL.md`: edit project files first, CLI second, Compact MCP last.
- Keep source, tests, documentation, SDK typings (`sdk/index.d.ts`), and editable showcase projects (`projects/`) under Git. Do not commit `target/`, `release/`, `fonts/`, `node_modules/`, `studio-ui/dist/`, caches, logs, or exported media.
- Editor (`vmotion-studio`), CLI (`vmotion`), and MCP (`vmotion mcp`) share `vmotion-service` (`ProjectSession`, candidate checks, atomic `ProjectJournal` transactions, shared undo, stable-ID overrides, and Canvas Inbox).
- All animation, audio synthesis, speed-ramp integration, and GPU passes must support deterministic random seeking (`determinism_max_diff == 0`).
- Standard verification commands:
  - `cd studio-ui; npm run typecheck; npm run build`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
  - `powershell -ExecutionPolicy Bypass -File scripts/package.ps1`
  - `powershell -ExecutionPolicy Bypass -File scripts/verify-release.ps1`
- Keep Compact MCP startup strictly compact (`<= 15` tools, `< 4,096` bytes) with on-demand `schema_reference`.
- Legacy V1 history is archived under Git tag `v1-archive`.
