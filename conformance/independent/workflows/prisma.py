"""Compare actual normalized L1 reads against pinned prismaread conversions."""
import json
import os
import sys
from pathlib import Path
import h5py
import numpy as np
from common import HERE, Check, array_check, execute, read_h5jive, sha256, summary

FIXTURES = ["prisma_l1_radiance", "prisma_l1_band_order", "prisma_l1_native_coordinates"]


def fixture(directory):
    path=directory/"prisma.he5"
    with h5py.File(path,"w") as f:
        f.attrs["Processing_Level"]=np.bytes_("1")
        for detector,suffix,bands,base in [("VNIR","Vnir",66,400),("SWIR","Swir",173,1000)]:
            wavelengths=base+np.arange(bands,dtype=float)*4
            wavelengths[[0,-1]]=0
            wavelengths=wavelengths[::-1].copy()
            f.attrs["List_Cw_"+suffix]=wavelengths
            f.attrs["List_Fwhm_"+suffix]=np.full(bands,4.0)
            f.attrs["ScaleFactor_"+suffix]=10.0
            f.attrs["Offset_"+suffix]=2.0
            cube=(np.arange(3*bands*5).reshape(3,bands,5)%60000).astype("<u2")
            cube[0,:,0]=0
            cube[1,:,2]=65535
            d=f.create_dataset(f"/HDFEOS/SWATHS/PRS_L1_HCO/Data Fields/{detector}_Cube",data=cube,compression="gzip")
            d.attrs["_FillValue"]=np.uint16(65535)
            lat=50-np.arange(3)[:,None]*.001+np.zeros((3,5))
            lon=10+np.arange(5)[None,:]*.001+np.zeros((3,5))
            for role,values in [("Latitude",lat),("Longitude",lon)]:
                f.create_dataset(f"/HDFEOS/SWATHS/PRS_L1_HCO/Geolocation Fields/{role}_{detector}",data=values.astype("<f4"))
    return path


def verify_product(reader,path,directory,checks):
    lock=json.loads((HERE/"prismaread-lock.json").read_text())
    reference=HERE/".reference"
    for name,digest in lock["files"].items():
        if not (reference/name).is_file() or sha256(reference/name)!=digest:
            raise ValueError("Pinned prismaread source missing/changed; run setup.py --install-r")
    before=sha256(path)
    plan=dict(input=str(path.resolve()),reference=str(reference),output=str(directory),result=str(directory/"prismaread.json"),row=0,column=0,height=2,width=3)
    plan_path=directory/"prismaread-plan.json"
    plan_path.write_text(json.dumps(plan))
    env=dict(os.environ)
    env["R_LIBS_USER"]=str(HERE/".Rlibrary")
    execute(["Rscript","--vanilla",HERE/"prisma_reference.R",plan_path],env=env,log=directory/"prismaread.log")
    actual_reference=json.loads((directory/"prismaread.json").read_text())
    with h5py.File(path,"r") as f:
        for detector,suffix in [("VNIR","Vnir"),("SWIR","Swir")]:
            ref=actual_reference["results"][detector]
            raw_waves=np.asarray(f.attrs["List_Cw_"+suffix]).ravel()
            ordering=np.flatnonzero(raw_waves>0)
            ordering=ordering[np.argsort(raw_waves[ordering])]
            selected=np.atleast_1d(ref["wavelengths"])
            bands=[int(np.flatnonzero(raw_waves[ordering]==w)[0]) for w in selected]
            root=f"/PRISMA/HCO/{detector}"
            windows=[dict(path=root+"/data",start=[b,0,0],count=[1,2,3]) for b in bands]
            windows += [dict(path=root+"/"+role,start=[0,0],count=[2,3]) for role in ["latitude","longitude"]]
            out=read_h5jive(reader,dict(input=str(path),windows=windows))["results"]
            for i,b in enumerate(bands):
                source=f[f"/HDFEOS/SWATHS/PRS_L1_HCO/Data Fields/{detector}_Cube"]
                stored=source[0:2,ordering[b],0:3].reshape(-1)
                nodata=source.attrs.get("_FillValue")
                missing=np.zeros(len(stored),bool) if nodata is None else stored==nodata
                checks["prisma_l1_radiance"].check(f"{detector}/{b}: stored-space mask",out[i]["missing"]==missing.tolist())
                array_check(checks["prisma_l1_radiance"],f"{detector}/{b}: prismaread physical radiance",np.asarray(out[i]["values"],float)[~missing],np.asarray(ref["values"][i],float).reshape(-1)[~missing],rtol=2e-6,atol=2e-6)
            wave=read_h5jive(reader,dict(input=str(path),windows=[dict(path=root+"/wavelength",start=[0],count=[len(ordering)])]))["results"][0]
            array_check(checks["prisma_l1_band_order"],detector+": acquired wavelengths",wave["values"],raw_waves[ordering])
            for i,role in enumerate(["latitude","longitude"]):
                array_check(checks["prisma_l1_native_coordinates"],detector+": "+role,out[len(bands)+i]["values"],ref[role],rtol=0,atol=1e-8)
    checks["prisma_l1_radiance"].check("source bytes unchanged",sha256(path)==before)
    return dict(sha256=before,bytes=path.stat().st_size),actual_reference["versions"]


def run(reader,directory,args):
    checks={name:Check() for name in FIXTURES}
    inputs=[]
    for index,path in enumerate([fixture(directory)]+([args.input.resolve(strict=True)] if args.input else [])):
        sub=directory/str(index);sub.mkdir(exist_ok=True)
        identity,versions=verify_product(reader,path,sub,checks);inputs.append(identity)
    lock=json.loads((HERE/"prismaread-lock.json").read_text())
    tools={"Rscript":versions["R"],"prismaread":"1.0.0@"+lock["commit"],**versions,"h5py":h5py.__version__}
    return summary("prismaread-json",tools,checks,products=inputs,scope="Pinned original prismaread L1 VNIR/SWIR functions; HCO selected bands/native windows, orientation permutations undone, no joining/reprojection/quality masking; float32 converter-output tolerance. Not all swaths or mission certification.")
