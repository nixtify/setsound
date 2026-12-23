self:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.programs.setsound;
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
  };

  config = lib.mkIf cfg.enable {
    environment.systemPackages = [ cfg.package ];
  };
}
