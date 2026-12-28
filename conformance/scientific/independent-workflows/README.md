# Independent workflow contract 1

Strict third-party references cover CF calendars, native spectra, EnMAP ENVI
archive windows and PRISMA HCO L1 VNIR/SWIR windows. Mandatory evidence uses
small independently generated fixtures; authorized real products are supplemental.

The first cftime comparison exposed unsupported timezone-qualified epochs and
millisecond inputs. These are now implemented and covered by independent cftime
comparisons and named Rust regressions for model-calendar boundaries, fractional
values, malformed offsets and nonfinite times. No reference assertion was removed
to make the comparison pass. A pass establishes only this catalog's scoped
workflows, not complete CF or mission certification.

See [setup and methods](../../independent/workflows/README.md) and
[traceability](requirements.json). No reference dependency enters normal builds.
