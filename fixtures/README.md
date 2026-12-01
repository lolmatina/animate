# Fixtures

Hand-written files used by the tests.

- `*.json`: valid files. `crates/core/tests/golden.rs` samples each animation at 0, ¼, ½, ¾ and 1 of its duration and compares the resolved state (world transforms, world opacity, paints; clip nodes are marked `clip`) with `<name>.golden`.
- `<name>.draw.golden`: the draw commands `crates/render/tests/draw_golden.rs` records for each valid file at the start, middle and end of each animation (paths, transforms, paints, layers, clips; every frame is clipped to the artboard).
- `crates/format/tests/roundtrip.rs` writes every valid file with the `editor` feature's serializer and checks that reading it back gives the same file.
- The browser snapshot page (`tests/browser`) draws `artboard-overflow` on a canvas wider than its artboard, so content outside the artboard would show if it were not clipped.
- `invalid/*.json`: files the loader must reject. `<name>.golden` holds the expected error message.

After an intended change, regenerate the golden files and review the diff:

```sh
UPDATE_GOLDEN=1 cargo test -p animate-core -p animate-render
```

On Windows PowerShell: `$env:UPDATE_GOLDEN=1; cargo test -p animate-core -p animate-render; Remove-Item Env:UPDATE_GOLDEN`.
