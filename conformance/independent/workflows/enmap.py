"""Compare archive-backed EnMAP reads with GDAL's independent ENVI driver."""
import io
import json
from pathlib import Path
import zipfile
import numpy as np
from common import Check, array_check, execute, read_h5jive, sha256, summary

FIXTURES = ["enmap_stored_windows", "enmap_calibrated_windows", "enmap_pixel_centers"]


def fixture(directory):
    values = np.arange(3 * 4 * 7, dtype="<i2").reshape(3,4,7) + 10
    values[:,0,0] = -999
    name = "ENMAP01-CONFORMANCE-SPECTRAL_IMAGE"
    header = "ENVI\nsamples = 7\nlines = 4\nbands = 3\ndata type = 2\ninterleave = bsq\nbyte order = 0\ndata ignore value = -999\ndata gain values = {2,0.125,3}\ndata offset values = {-5,10,2}\nwavelength = {450,550,850}\nwavelength units = nm\nmap info = {Geographic Lat/Lon, 1, 1, 10, 50, 0.01, 0.01, WGS-84, units=Degrees}\n"
    path = directory / "enmap.zip"
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as z:
        z.writestr("product/"+name+".HDR", header)
        z.writestr("product/"+name+".BSQ", values.tobytes())
    return path


def verify_product(reader, path, directory, checks):
    before = sha256(path)
    with zipfile.ZipFile(path) as z:
        members = z.namelist()
    images = [n for n in members if n.upper().endswith((".BSQ", ".BIL", ".BIP"))]
    if not images:
        raise ValueError("EnMAP product has no ENVI spectral cubes")
    comparisons = 0
    for member in images:
        source = "/vsizip/" + path.resolve().as_posix() + "/" + member
        info = json.loads(execute(["gdalinfo", "-json", source]))
        width, height = info["size"]
        root = "/" + Path(member).stem
        for band in sorted({0,len(info["bands"])//2,len(info["bands"])-1}):
            for row, col in [(0,0), (max(0,height//2-1),max(0,width//2-1)), (max(0,height-2),max(0,width-3))]:
                h,w = min(2,height-row),min(3,width-col)
                windows = [dict(path=root+"/data",start=[band,row,col],count=[1,h,w],encoding=e) for e in ["stored","physical"]]
                windows += [dict(path=root+"/derived/"+axis,start=[row,col],count=[h,w]) for axis in ["longitude","latitude"]]
                actual = read_h5jive(reader,dict(input=str(path),windows=windows))["results"]
                xyz = []
                for unscale in [False,True]:
                    destination = directory / "window.xyz"
                    execute(["gdal_translate","-q","-ot","Float64","-of","XYZ","-b",str(band+1),"-srcwin",str(col),str(row),str(w),str(h),*( ["-unscale"] if unscale else []),source,destination])
                    xyz.append(np.loadtxt(destination,ndmin=2))
                    destination.unlink()
                nodata = info["bands"][band].get("noDataValue")
                missing = np.zeros(h*w,dtype=bool) if nodata is None else xyz[0][:,2] == nodata
                for j,name in enumerate(FIXTURES[:2]):
                    c=checks[name]
                    c.check(f"window {comparisons}: shape",actual[j]["shape"]==[1,h,w])
                    c.check(f"window {comparisons}: native mask",actual[j]["missing"]==missing.tolist())
                    array_check(c,f"window {comparisons}: valid values",np.asarray(actual[j]["values"],float)[~missing],xyz[j][:,2][~missing],rtol=2e-7,atol=1e-8)
                # This adapter admits axis-aligned geographic or projected grids;
                # use GDAL's own coordinate transformation for projected centers.
                xy=xyz[0][:,:2]
                wkt=info.get("coordinateSystem",{}).get("wkt")
                if not wkt:
                    raise ValueError("EnMAP reference requires a declared georeference")
                transformed=execute(["gdaltransform","-s_srs",wkt,"-t_srs","EPSG:4326"],stdin="".join(f"{x:.17g} {y:.17g}\n" for x,y in xy))
                geographic=np.loadtxt(io.StringIO(transformed),ndmin=2)
                for j in range(2):
                    array_check(checks["enmap_pixel_centers"],f"window {comparisons}: coordinate {j}",actual[j+2]["values"],geographic[:,j],rtol=0,atol=1e-8)
                comparisons+=1
    checks["enmap_stored_windows"].check("input bytes unchanged",sha256(path)==before)
    return dict(sha256=before,bytes=path.stat().st_size,windows=comparisons)


def run(reader,directory,args):
    tools={name:execute([name,"--version"]).strip() for name in ["gdalinfo","gdal_translate","gdaltransform"]}
    checks={name:Check() for name in FIXTURES}
    products=[verify_product(reader,fixture(directory),directory,checks)]
    if args.input:
        products.append(verify_product(reader,args.input.resolve(strict=True),directory,checks))
    return summary("enmap-json",tools,checks,products=products,scope="Selected archive-backed ENVI stored/calibrated windows, masks and centers; not XML interpretation, L1B RPCs or whole-product certification.")
