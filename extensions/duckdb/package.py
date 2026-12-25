#!/usr/bin/env python3
"""Makes a file DuckDB loads out of the library cargo built.

DuckDB reads the last 512 bytes of an extension to learn what it is:
which platform it was built for, which version of the C interface it
needs, and a signature. This writes them. The signature is left empty,
so DuckDB loads the file only when it was started to allow unsigned
extensions.

    package.py <built library> <laicai.duckdb_extension> [platform]
"""

import shutil
import sys

# The C interface the entry point in src/lib.rs asks for.
INTERFACE = "v1.2.0"


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    built, packaged = sys.argv[1], sys.argv[2]
    platform = sys.argv[3] if len(sys.argv) > 3 else "linux_amd64"
    if len(platform.encode()) > 32:
        sys.exit(f"{platform}: a platform's name is 32 bytes at most")
    shutil.copyfile(built, packaged)
    with open(packaged, "ab") as out:
        # A WebAssembly custom section named duckdb_signature, 512 bytes
        # long: eight fields of 32 bytes, last first, then the signature.
        out.write(b"\x00\x93\x04\x10duckdb_signature\x80\x04")
        for field in ["", "", "", "C_STRUCT", "0.1.0", INTERFACE, platform, "4"]:
            out.write(field.encode().ljust(32, b"\x00"))
        out.write(b"\x00" * 256)


if __name__ == "__main__":
    main()
