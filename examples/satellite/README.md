# GOME-2 Band 3 sample

`gome2_band3_20130106_gome.nc` contains a modified extract of a Metop-B
GOME-2 Level 1B product observed on 6 January 2013, orbit 32260. The source
product recorded in the file is `20130106101404Z_32260_gome.nc`. The sample
keeps all 625 scan lines and 32 ground pixels, along with Band 3 geolocation,
pixel bounds, scan direction, and 64 consecutive radiance channels starting at
source channel 480.

It also includes the per-pixel `delta_time` values with the source time
reference and coverage attributes, sub-satellite latitude, longitude, and
altitude, scanner angle, and solar/satellite zenith and azimuth angles. The
angle variables use the middle (index 1) of the three source angle samples.
Satellite altitude values are stored in metres; the source attribute labelled
them as kilometres even though the values are metres. Only selected scientific
metadata is copied from the source product; filesystem path attributes are
omitted.

H5Jive's Globe view uses these fields for the **Satellite swath** animation
bubble in the bottom-left corner of the figure. Click the bubble to expand the
compact controls and readout. Playback and readouts use the stored real values,
while the satellite icon follows a compressed illustrative orbit distance so it
remains visible near the globe. The globe remains interactive for rotation and
zoom during playback and while paused.

It is a spectral subset, not a spatially downsampled copy or the complete
source product.

See the adjacent [data licence and attribution](LICENSE.md), which links to
the relevant articles of EUMETSAT's Data Policy.
