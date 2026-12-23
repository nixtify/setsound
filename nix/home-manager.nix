self:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.programs.setsound;
  toml = pkgs.formats.toml { };
in
{
  options.programs.setsound = {
    enable = lib.mkEnableOption "setsound";
    package = lib.mkOption {
      type = lib.types.package;
      # Built with the system's own packages, so nothing is downloaded twice.
      default = pkgs.callPackage "${self}/nix/package.nix" { };
      defaultText = lib.literalMD "setsound, built with the system's packages";
      description = "The setsound package to install.";
    };
    settings = lib.mkOption {
      inherit (toml) type;
      default = { };
      example.sound.loud = true;
      description = ''
        Contents of `~/.config/setsound/config.toml`. Leave this empty to change settings inside
        setsound, because it cannot write to a file that is managed by Nix.
      '';
    };
  };

  config = lib.mkIf cfg.enable {
    home.packages = [ cfg.package ];
    xdg.configFile."setsound/config.toml" = lib.mkIf (cfg.settings != { }) {
      source = toml.generate "setsound.toml" cfg.settings;
    };
  };
}
