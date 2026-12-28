{
  pkgs,
  inputs,
  ...
}:
{
  overlays = [
    inputs.rust-overlay.overlays.default
    inputs.nsh.overlays.default
  ];

  languages.rust = {
    enable = true;
    toolchainFile = ./rust-toolchain.toml;
  };

  # Keep builds on stable; rustfmt needs nightly for the shared style options.
  env.RUSTFMT = "${pkgs.rust-bin.nightly."2026-11-08".rustfmt}/bin/rustfmt";

  packages = [
    # Skip nsh-cli sandbox tests until nsh-nix skips the two npm-fetching checks added in v0.11.1.
    (pkgs.nsh.override { doCheck = false; })
    pkgs.stdenv.cc
    pkgs.taplo
  ];

  scripts.rust-check = {
    description = "Check TOML/Rust formatting, Clippy, tests (SQLite & Turso backends), and docs";
    exec = ''
      set -e
      cd "$DEVENV_ROOT"
      taplo format --check
      cargo fmt --all -- --check
      cargo clippy --all-targets -- -D warnings
      cargo clippy --no-default-features --features nsh,turso --all-targets -- -D warnings
      cargo test
      cargo test --no-default-features --features sqlite
      cargo test --no-default-features --features turso
      cargo test --no-default-features --features nsh,turso
      cargo test --features nsh-core/declarations
      cargo doc --no-deps
    '';
  };
}
