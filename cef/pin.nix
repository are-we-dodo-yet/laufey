let
  makefile = builtins.readFile ../Makefile;
  field = name: builtins.head (builtins.match ".*\n${name} := ([^\n]+)\n.*" makefile);
in
{
  version = field "CEF_VERSION";
  fullVersion = field "CEF_FULL_VERSION";
  hashes = {
    linux64 = "sha256-wLrHLPC8FeSZQNXll2jGyD9aC4g+euAbAlvzu2lj2wc=";
    linuxarm64 = "sha256-5fgXik+lk1Wg+25zCebnAoNSrEZTzJ63iGqUeUHgQ8E=";
    macosarm64 = "sha256-U/aH4aZiggw1LOuITjQt3PX/FhC8FmxK4J8eDLsnjZ0=";
    macosx64 = "sha256-hFKpX9jZD9zXBFDvwQrUam3DSxm769bylNan2MR17fY=";
  };
}
