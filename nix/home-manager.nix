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
    autostart = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = ''
        Whether setsound gets ready when you log in, so that the shortcut is instant from the first time on.
        Otherwise the first press starts it.
      '';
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
    systemd.user.services.setsound = lib.mkIf cfg.autostart {
      Unit = {
        Description = "Quick sound settings";
        PartOf = [ config.wayland.systemd.target ];
        After = [ config.wayland.systemd.target ];
      };
      Service.ExecStart = "${lib.getExe cfg.package} --background";
      Install.WantedBy = [ config.wayland.systemd.target ];
    };
  };
}
