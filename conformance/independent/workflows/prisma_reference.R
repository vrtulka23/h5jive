# Execute the pinned, unmodified prismaread L1 functions in a separate process.
args <- commandArgs(trailingOnly = TRUE)
plan <- jsonlite::fromJSON(args[[1]])
suppressPackageStartupMessages(library(raster))
for (name in c("pr_get_geoloc.R", "pr_rastwrite_lines.R", "pr_create_vnir.R", "pr_create_swir.R")) {
    source(file.path(plan$reference, name), local = .GlobalEnv)
}
f <- hdf5r::H5File$new(plan$input, mode = "r")
results <- list()
for (detector in c("VNIR", "SWIR")) {
    suffix <- if (detector == "VNIR") "Vnir" else "Swir"
    centers <- as.numeric(hdf5r::h5attr(f, paste0("List_Cw_", suffix)))
    widths <- as.numeric(hdf5r::h5attr(f, paste0("List_Fwhm_", suffix)))
    ordering <- order(centers)
    acquired <- sort(centers[centers > 0])
    selected <- unique(acquired[c(1, ceiling(length(acquired)/2), length(acquired))])
    out <- file.path(plan$output, paste0(detector, ".tif"))
    parameters <- list(f = f, proc_lev = "1", source = "HCO", out_format = "GTiff",
                       base_georef = FALSE, fill_gaps = FALSE, apply_errmatrix = FALSE,
                       ERR_MATRIX = FALSE, in_L2_file = NULL)
    parameters[[paste0("out_file_", tolower(detector))]] <- out
    parameters[[paste0("wl_", tolower(detector))]] <- centers[ordering]
    parameters[[paste0("order_", tolower(detector))]] <- ordering
    parameters[[paste0("fwhm_", tolower(detector))]] <- widths[ordering]
    parameters[[paste0("selbands_", tolower(detector))]] <- selected
    do.call(get(paste0("pr_create_", tolower(detector))), parameters)
    layers <- raster::brick(out)
    geo <- pr_get_geoloc(f, "1", "HCO", detector)
    row <- plan$row + seq_len(plan$height)
    col <- plan$column + seq_len(plan$width)
    values <- lapply(seq_along(selected), function(band) {
        # hdf5r reverses HDF5 dimension order; prismaread then flips rows.
        # Undo only those permutations. No resampling or reprojection.
        native <- base::t(raster::as.matrix(raster::flip(layers[[band]], 1)))
        as.numeric(t(native[row, col, drop=FALSE]))
    })
    results[[detector]] <- list(wavelengths = selected, values = values,
        latitude = as.numeric(t(geo$lat[row,col,drop=FALSE])),
        longitude = as.numeric(t(geo$lon[row,col,drop=FALSE])))
}
f$close_all()
jsonlite::write_json(list(results=results, versions=list(R=R.version.string,
    raster=as.character(packageVersion("raster")), hdf5r=as.character(packageVersion("hdf5r")),
    jsonlite=as.character(packageVersion("jsonlite")))), plan$result, auto_unbox=TRUE, digits=17)
