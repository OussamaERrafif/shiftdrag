use anyhow::{anyhow, ensure, Context, Result};
use shiftdrag::{
    engine::{Cancel, Engine, Options},
    preferences::Preferences,
};
use std::{fs, path::PathBuf, time::Instant};

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let root = std::path::absolute(PathBuf::from(
        args.next().context("Provide a fixture directory")?,
    ))?;
    let label = args.next().context("Provide a label for this run")?;
    let label = label.to_str().context("Use a UTF-8 benchmark label")?;
    ensure!(
        !label.is_empty()
            && label
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || "-_".contains(character)),
        "Use only letters, numbers, dashes, and underscores in the label"
    );
    let settings = Preferences {
        output_folder: root
            .join("output")
            .join(label)
            .to_string_lossy()
            .into_owned(),
        ..Preferences::default()
    };
    let engine = Engine::new(
        settings,
        &[PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../build")],
    );
    let mut lines = vec!["case,repeat,milliseconds,bytes".to_owned()];
    for (case, fixture, operation) in [
        ("image-jpeg", "photo.png", "to:jpg"),
        ("image-rotate", "photo.png", "rotate"),
        ("video-convert", "clip.mp4", "to:mp4"),
        ("video-mute", "clip.mp4", "mute"),
    ] {
        let input = root.join(fixture);
        for index in 0..3 {
            let start = Instant::now();
            let outcome = engine.execute(
                std::slice::from_ref(&input),
                operation,
                &Options::new(),
                &Cancel::default(),
                |_| {},
            );
            let time = start.elapsed().as_millis();
            let output = outcome
                .outputs
                .first()
                .ok_or_else(|| anyhow!("{}", outcome.error.unwrap_or_default()))?;
            let bytes = fs::metadata(output)?.len();
            lines.push(format!("{case},{index},{time},{bytes}"));
        }
    }
    let csv = lines.join("\n") + "\n";
    fs::write(root.join(format!("{label}.csv")), &csv)?;
    print!("{csv}");
    Ok(())
}
