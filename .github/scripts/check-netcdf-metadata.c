/* Exercise the native metadata-cache crash without depending on the Rust build. */
#include <netcdf.h>
#include <stdio.h>

#define CHECK(call)                                                             \
    do {                                                                        \
        int status = (call);                                                    \
        if (status != NC_NOERR) {                                               \
            fprintf(stderr, "%s: %s\n", #call, nc_strerror(status));              \
            return 1;                                                           \
        }                                                                       \
    } while (0)

int main(int argc, char **argv) {
    if (argc != 2) {
        fprintf(stderr, "Usage: check-netcdf-metadata FILE\n");
        return 1;
    }
    int file, variable;
    float missing = -7777.0f;
    CHECK(nc_open(argv[1], NC_WRITE, &file));
    CHECK(nc_inq_varid(file, "values", &variable));
    CHECK(nc_put_att_float(file, variable, "missing_value", NC_FLOAT, 1, &missing));
    CHECK(nc_sync(file));
    CHECK(nc_close(file));
    CHECK(nc_open(argv[1], NC_NOWRITE, &file));
    CHECK(nc_inq_varid(file, "values", &variable));
    float actual;
    CHECK(nc_get_att_float(file, variable, "missing_value", &actual));
    CHECK(nc_close(file));
    if (actual != missing) {
        fprintf(stderr, "Updated missing_value was not saved\n");
        return 1;
    }
    return 0;
}
