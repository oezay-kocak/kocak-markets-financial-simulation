# Windows x64 build

Use a Windows x64 Rust toolchain with its C/C++ linker and resource compiler, Node.js, pnpm 11.25.0 and PowerShell. The portable archive builder also uses Python 3.11 or newer. These tools are build prerequisites only.

The source input is Cargo.toml, Cargo.lock, crates/, src/, public/, src-tauri/{Cargo.toml,Tauri.toml,build.rs,src,icons,capabilities,tests/demo_smoke.js}, the frontend manifests and lockfile, .npmrc, tsconfig.json and index.html. Start with this source, the release scripts and notices in a fresh writable directory.

1. Run ./build-windows.ps1. The script verifies the official DuckDB 1.4.4 archive, installs locked frontend dependencies, compiles TypeScript and builds the release desktop executable with two Cargo jobs. To use a previously downloaded archive, pass -DuckDbArchive followed by its path. The checked GNU x64 build uses the matching GNU linker, GCC and windres on PATH. When invoking Cargo through a configured GNU toolchain, carry its linker flags and include paths into the build environment. For private builds set Rust --remap-path-prefix and GCC -ffile-prefix-map for the local build tree.
2. Keep the supplied QUICK-START.txt and rc-notices/ with the build input. Run python -B package-rc.py from the build root. The script expects a GNU x64 output containing the WebView2 loader DLL. It creates private-candidate/ and extracts the verified ZIP into a new fresh-unpack-rc2-verified/ directory. The executable uses DuckDB from its resource directory, next to the executable.
3. From fresh-unpack-rc2-verified, invoke kocak-desktop.exe --headless-acceptance ABSOLUTE_NEW_TEST_DIRECTORY open, then repeat with resume and the same test directory. Each command must finish with exit code 0, passed=true and native_window_visible=false in its respective report. Compare saved worldId and step between reports. The test uses an isolated WebView profile and save directory. Distribute only the verified ZIP and its SHA-256.

The fixed smoke test uses the normal React window and native commands. The test mode is opt-in. A normal launch opens the desktop application.

Run node test-market-display.mjs after installing frontend dependencies to check formatting and delayed chart responses. The release-source snapshot omits historical lab integrations and large replay fixtures. Some Rust unit tests reference those private test fixtures and require the development tree. The release build and packaged acceptance check use the source inputs listed above.
