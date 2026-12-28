#!/usr/bin/env python3
"""Install isolated reference dependencies, never application dependencies."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import urllib.request

HERE=Path(__file__).resolve().parent


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--install-python",action="store_true")
    p.add_argument("--install-r",action="store_true")
    p.add_argument("--python",default=shutil.which("python3.12") or sys.executable)
    args=p.parse_args()
    if not (args.install_python or args.install_r):
        p.error("Select --install-python and/or --install-r")
    if args.install_python:
        subprocess.run([args.python,"-m","venv",str(HERE/".venv")],check=True)
        python=HERE/".venv"/("Scripts/python.exe" if sys.platform=="win32" else "bin/python")
        subprocess.run([str(python),"-m","pip","install","-r",str(HERE/"requirements.txt")],check=True)
    if args.install_r:
        reference=HERE/".reference";reference.mkdir(exist_ok=True)
        lock=json.loads((HERE/"prismaread-lock.json").read_text())
        for name,digest in lock["files"].items():
            data=urllib.request.urlopen(f"https://raw.githubusercontent.com/IREA-CNR-MI/prismaread/{lock['commit']}/R/{name}",timeout=60).read()
            if hashlib.sha256(data).hexdigest()!=digest:
                raise ValueError("Pinned prismaread source hash mismatch: "+name)
            (reference/name).write_bytes(data)
        library=HERE/".Rlibrary";library.mkdir(exist_ok=True)
        script='args<-commandArgs(TRUE); .libPaths(c(args[[1]],.libPaths())); pkgs<-c("raster","hdf5r","jsonlite"); missing<-pkgs[!vapply(pkgs,requireNamespace,logical(1),quietly=TRUE)]; if(length(missing)) install.packages(missing,lib=args[[1]],repos="https://cloud.r-project.org"); if(!all(vapply(pkgs,requireNamespace,logical(1),quietly=TRUE))) stop("R reference dependencies unavailable")'
        subprocess.run(["Rscript","--vanilla","-e",script,str(library)],check=True)


if __name__=="__main__": main()
