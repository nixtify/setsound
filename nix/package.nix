{
  lib,
  rustPlatform,
  pkg-config,
  wrapGAppsHook4,
  gtk4,
  gtk4-layer-shell,
  libpulseaudio,
  aws-lc,
}:
let
  manifest = (lib.importTOML ../Cargo.toml).package;
in
rustPlatform.buildRustPackage {
  pname = manifest.name;
  inherit (manifest) version;

  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.lock
      ../Cargo.toml
      ../data
      ../src
    ];
  };
  cargoLock.lockFile = ../Cargo.lock;

  nativeBuildInputs = [
    pkg-config
    wrapGAppsHook4
  ];
  buildInputs = [
    gtk4
    gtk4-layer-shell
    libpulseaudio
    # For covers from the web. Nixpkgs builds Rust programs against its own copy.
    aws-lc
  ];
  postInstall = ''
    id=io.github.nixtify.setsound
    install -Dm644 data/$id.desktop -t $out/share/applications
    install -Dm644 data/$id.svg -t $out/share/icons/hicolor/scalable/apps
    install -Dm644 data/$id.metainfo.xml -t $out/share/metainfo
    install -Dm755 $out/bin/setsound-panel -t $out/libexec
    rm $out/bin/setsound-panel
  '';

  # Only the window needs the surroundings of GTK. The command behind the shortcut stays small and fast.
  dontWrapGApps = true;
  postFixup = ''
    wrapGApp $out/libexec/setsound-panel
  '';

  meta = {
    inherit (manifest) description;
    homepage = manifest.repository;
    license = lib.licenses.gpl3Plus;
    mainProgram = "setsound";
    platforms = lib.platforms.linux;
  };
}
