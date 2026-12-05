{
  lib,
  rustPlatform,
  pkg-config,
  makeWrapper,
  stdenv,
  libxkbcommon,
  libGL,
  wayland,
  xorg,
  gtk3,
  atk,
  gdk-pixbuf,
  pango,
  cairo,
  openssl,
  fontconfig,
  freetype,
  libiconv,
  src ? lib.cleanSource ../..,
}:

let
  cargoToml = builtins.fromTOML (builtins.readFile (src + "/Cargo.toml"));
  version = cargoToml.package.version;

  runtimeLibs = lib.optionals stdenv.isLinux [
    libxkbcommon
    libGL
    wayland
    xorg.libX11
    xorg.libXcursor
    xorg.libXi
    xorg.libXrandr
    xorg.libxcb
    gtk3
    atk
    gdk-pixbuf
    pango
    cairo
    openssl
    fontconfig
    freetype
  ];
in
rustPlatform.buildRustPackage {
  pname = "markdown-studio";
  inherit version src;

  cargoLock = {
    lockFile = src + "/Cargo.lock";
  };

  # GUI integration and system-font rendering tests require fonts/display outside the Nix sandbox.
  doCheck = false;

  nativeBuildInputs = [
    pkg-config
  ] ++ lib.optionals stdenv.isLinux [
    makeWrapper
  ];

  buildInputs =
    runtimeLibs
    ++ lib.optionals stdenv.isDarwin [
      libiconv
    ];

  postInstall =
    ''
      ln -s markdown_studio $out/bin/markdown-studio
    ''
    + lib.optionalString stdenv.isLinux ''
      wrapProgram $out/bin/markdown_studio \
        --prefix LD_LIBRARY_PATH : "${lib.makeLibraryPath runtimeLibs}"
      install -Dm644 ${src}/packaging/linux/markdown-studio.desktop \
        $out/share/applications/markdown-studio.desktop
      install -Dm644 ${src}/packaging/linux/markdown-studio.png \
        $out/share/icons/hicolor/256x256/apps/markdown-studio.png
    '';

  meta = with lib; {
    description = "Ultra-fast native desktop Markdown reader, WYSIWYG studio editor, and document exporter";
    homepage = "https://github.com/abdullahgharib/markdown-studio";
    license = licenses.agpl3Plus;
    mainProgram = "markdown-studio";
    platforms = platforms.linux ++ platforms.darwin;
  };
}
