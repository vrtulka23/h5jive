#!/usr/bin/env python3
"""Remove duplicate LC_RPATH entries before signing a macOS release bundle."""

import collections
import re
import subprocess
import sys


def rpaths(binary):
    commands = subprocess.check_output(["otool", "-l", binary], text=True)
    return re.findall(
        r"\bcmd LC_RPATH\s+cmdsize \d+\s+path (.*?) \(offset \d+\)", commands
    )


for binary in sys.argv[1:]:
    for path, count in collections.Counter(rpaths(binary)).items():
        for _ in range(count - 1):
            subprocess.run(
                ["install_name_tool", "-delete_rpath", path, binary], check=True
            )
    paths = rpaths(binary)
    if len(paths) != len(set(paths)):
        raise RuntimeError(f"Duplicate LC_RPATH entries remain in {binary}")
