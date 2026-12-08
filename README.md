# imgViewerRust

Native macOS image viewer. Open a photo, then use the arrow keys to move through the rest of the folder. Scroll to zoom, drag to pan.

```sh
./scripts/bundle-macos.sh
```

The script writes `dist/ImgViewer.app`. Copy that bundle to `/Applications`.

The binary matches the Mac you build it on. This tree builds for Intel (`x86_64`) on this machine. An Apple Silicon Mac needs its own build.
