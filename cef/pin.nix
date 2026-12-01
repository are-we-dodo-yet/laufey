let
  makefile = builtins.readFile ../Makefile;
  field = name: builtins.head (builtins.match ".*\n${name} := ([^\n]+)\n.*" makefile);
in
{
  version = field "CEF_VERSION";
  fullVersion = field "CEF_FULL_VERSION";
  hashes = {
    linux64 = "sha256-MVGkKMj2FOrWTXZLehHG8ll2Bv8RdCVZzh1Rof9TsS0=";
    linuxarm64 = "sha256-9ig8TEu1nrwK61WGPoLkHdDdVaiLtIFdVFtJgqHPGfw=";
    macosarm64 = "sha256-x2li9okxo6Q7sPmOyJvFDuiGGYTMM9HR4WCH6mstRKU=";
    macosx64 = "sha256-kf2OX8rLwycAdNRuJzoVTorrnYTnoKmeSgx/Y3So1Fc=";
  };
}
