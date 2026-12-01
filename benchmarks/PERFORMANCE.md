# Conversion benchmark

These medians are from three runs on the previous WPF build. The CSV files retain each measurement.

| Operation | Previous build | Updated build | Relative speed |
|---|---:|---:|---:|
| image-jpeg | 250 ms | 284 ms | 0.88× |
| image-rotate | 1361 ms | 953 ms | 1.43× |
| video-convert | 1780 ms | 876 ms | 2.03× |
| video-mute | 1396 ms | 145 ms | 9.63× |

Inputs: a deterministic 2400 × 1600 RGB noise PNG and a four-second 1280 × 720, 30 fps H.264 test clip. Engine construction is outside the timer; the first timed run includes JIT/startup work. No self-test suite or other benchmark ran concurrently.

To measure the Rust build, place the fixtures in one directory as `photo.png` and `clip.mp4`, then run:

```powershell
cargo run --release --locked --no-default-features --manifest-path src-tauri/Cargo.toml --example benchmark -- C:\path\to\fixtures tauri
```

The runner writes `tauri.csv` and stores converted files under `output/tauri` within the fixture directory.
