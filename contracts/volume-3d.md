# 3D projection contract

- The axes, volume, range controls, and tooltips use the same selected slice,
  pinned index, camera, and coordinate system. Dragging to rotate updates the
  volume as well as the axes. Panning moves them together.
- All three scene axes share the camera-facing corner of the visible volume and
  flip to the user-facing side as the view rotates. Scene axes, ticks, and
  labels remain composited above the volume so voxels do not hide them.
- The volume and axes use the same perspective camera: a face closer to the
  viewer appears larger than an equal-sized distant face. Projected axis marks,
  voxel positions, and visible-region crop bounds stay aligned under rotation,
  pan, and zoom.
- The first volume preview starts loading immediately. Adaptive resolution
  (the default) uses native voxels when the selection fits the exact loader and
  a bounded sampled preview otherwise. Fixed resolution requests a selected
  percentage of native voxels regardless of zoom, bounded by the compiled
  ceiling; a percentage below native forces sampled loading.
- Zoomed refinement reads only the requested visible region. New refinement
  starts after 150 ms without zoom input; another zoom cancels obsolete work.
  Rotation and pan are not held by the zoom delay.
- While a new ray trace loads, keep a compatible prior image visible. Zooming
  out uses a wider, lower-resolution image outside the refined crop when one is
  available. After the new ray trace completes, the entire visible part of the
  selected volume has coverage.
- Finer voxels replace coarse voxels only inside the finer data's bounds.
  Coarse voxels remain visible elsewhere; a late coarse result must not cover
  an available finer result.
- Ordinary and special values occupy their native voxel positions and are
  composited through the volume with the selected opacity. Near voxels retain
  full brightness and distant voxels dim according to the depth setting.
- Hover identifies the outermost visible voxel along the pointer's perspective
  ray, using the same finest-layer precedence and visibility as rendering. It
  reports source indexes and a source-read value with units, not a blended ray
  color. Sampled previews identify the sampled source position. No tooltip may
  cover the figure while a mouse button is held or the camera is being moved;
  exports and stale or reduced-resolution rasters also suppress hover details.

## Regression sequence

Use a small volume with known front, back, and special-value voxels. Rotate,
zoom in until a crop refines, zoom out before it completes, and pan. Check the
image while loading and after it settles: axes and volume move together, no
newly visible region is cut away after rendering, and fine data stays visible
over coarse data only within its bounds. Compare equal-sized near and far faces
and confirm the near face projects larger without separating from its axis box.
Hover a known front voxel, hide its value class, and check the next visible
voxel. Hold each of the left, right, and middle buttons, including Shift+left
translation: the tooltip disappears on press, stays absent during motion, and
returns only after release and a current render.
