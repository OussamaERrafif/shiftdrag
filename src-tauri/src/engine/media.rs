use super::{args, integer, number, run_process, Cancel, Engine, Options};
use crate::catalog::{extension, kind, Kind};
use anyhow::{anyhow, bail, Context, Result};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

impl Engine {
    pub(super) fn media_operation(
        &self,
        input: &Path,
        output: &Path,
        id: &str,
        options: &Options,
        cancel: &Cancel,
    ) -> Result<()> {
        let ffmpeg = self.engines.ffmpeg.as_deref();
        let ext = extension(output);
        let audio = kind(input) == Kind::Audio || id == "audio" || ext == "mp3";
        let mut command = args(&["-nostdin", "-v", "error"]);
        if matches!(id, "trim" | "frame") {
            command.extend(args(&["-ss", &number(options, "start", 0.0).to_string()]));
        }
        command.push("-i".into());
        command.push(input.into());
        if id == "trim" {
            command.extend(args(&[
                "-t",
                &number(options, "duration", 10.0).to_string(),
            ]));
        }
        if matches!(id, "strip" | "mute")
            && matches!(extension(input).as_str(), "mp4" | "mov" | "mkv")
        {
            let mut fast = command.clone();
            fast.extend(args(&["-map", "0", "-c", "copy"]));
            if id == "strip" {
                fast.extend(args(&["-map_metadata", "-1"]));
            } else {
                fast.push("-an".into());
            }
            fast.push(output.into());
            if run_process(ffmpeg, &fast, cancel).is_ok() {
                return Ok(());
            }
            cancel.check()?;
            if output.exists() {
                fs::remove_file(output)?;
            }
        }
        match id {
            "strip" => command.extend(args(&["-map_metadata", "-1"])),
            "channels" => {
                command.extend(args(&["-ac", &integer(options, "channels", 1).to_string()]))
            }
            "normalize" => command.extend(args(&["-af", "loudnorm=I=-16:TP=-1.5:LRA=11"])),
            "cropvideo" => {
                let filter = format!(
                    "crop={}:{}:{}:{}:exact=1",
                    integer(options, "width", 640),
                    integer(options, "height", 360),
                    integer(options, "x", 0),
                    integer(options, "y", 0)
                );
                command.extend(args(&["-vf", &filter]));
            }
            "redactvideo" => {
                let filter = format!(
                    "drawbox=x={}:y={}:w={}:h={}:color=black:t=fill",
                    integer(options, "x", 0),
                    integer(options, "y", 0),
                    integer(options, "width", 200),
                    integer(options, "height", 100)
                );
                command.extend(args(&["-vf", &filter]));
            }
            "speed" => {
                let speed = number(options, "speed", 1.0);
                if self.has_audio(input, cancel)? {
                    let filter = format!("[0:v]setpts=PTS/{speed}[v];[0:a]atempo={speed}[a]");
                    command.extend(args(&[
                        "-filter_complex",
                        &filter,
                        "-map",
                        "[v]",
                        "-map",
                        "[a]",
                    ]));
                } else {
                    command.extend(args(&["-vf", &format!("setpts=PTS/{speed}")]));
                }
            }
            "bleep" => {
                let start = number(options, "start", 0.0);
                let end = start + number(options, "duration", 1.0);
                let filter = format!(
                    concat!(
                        "[0:a]volume=enable='between(t,{start},{end})':volume=0[base];",
                        "sine=frequency=1000:sample_rate=48000,volume=0.25,afade=t=in:st={start}:d=0.01,",
                        "volume=enable='not(between(t,{start},{end}))':volume=0[tone];",
                        "[base][tone]amix=inputs=2:duration=first:normalize=0[a]"
                    ),
                    start = start,
                    end = end,
                );
                command.extend(args(&["-filter_complex", &filter, "-map", "[a]"]));
            }
            _ => {}
        }
        match id {
            "visualize" => command.extend(args(&[
                "-filter_complex",
                "[0:a]showwaves=s=1280x720:mode=line:colors=0xF36B32:rate=30,format=yuv420p[v]",
                "-map",
                "[v]",
                "-map",
                "0:a:0",
                "-c:v",
                "libx264",
                "-preset",
                &self.preferences.video_preset,
                "-c:a",
                "aac",
                "-shortest",
            ])),
            "splitvideo" => {
                let duration = number(options, "duration", 30.0);
                fs::create_dir(output)?;
                command.extend(args(&[
                    "-c:v",
                    "libx264",
                    "-preset",
                    &self.preferences.video_preset,
                    "-c:a",
                    "aac",
                    "-pix_fmt",
                    "yuv420p",
                    "-force_key_frames",
                    &format!("expr:gte(t,n_forced*{duration})"),
                    "-f",
                    "segment",
                    "-segment_time",
                    &duration.to_string(),
                    "-reset_timestamps",
                    "1",
                ]));
                command.push(output.join("clip-%03d.mp4").into());
                run_process(ffmpeg, &command, cancel)?;
                return Ok(());
            }
            "frame" => command.extend(args(&["-frames:v", "1"])),
            _ if audio => {
                command.push("-vn".into());
                match ext.as_str() {
                    "mp3" => command.extend(args(&["-c:a", "libmp3lame", "-q:a", "2"])),
                    "m4a" => command.extend(args(&[
                        "-c:a",
                        "aac",
                        "-b:a",
                        if id == "compress" { "128k" } else { "192k" },
                    ])),
                    "opus" => command.extend(args(&["-c:a", "libopus"])),
                    _ => {}
                }
            }
            _ if ext == "gif" => {
                command.extend(args(&["-vf", "fps=12,scale=640:-1:flags=lanczos", "-an"]))
            }
            _ => {
                if matches!(ext.as_str(), "mp4" | "mov" | "mkv") {
                    command.extend(args(&[
                        "-c:v",
                        "libx264",
                        "-preset",
                        &self.preferences.video_preset,
                        "-crf",
                        if id == "compress" { "29" } else { "22" },
                        "-pix_fmt",
                        "yuv420p",
                        "-c:a",
                        "aac",
                    ]));
                } else if ext == "webm" {
                    command.extend(args(&[
                        "-c:v",
                        "libvpx-vp9",
                        "-crf",
                        "32",
                        "-b:v",
                        "0",
                        "-c:a",
                        "libopus",
                    ]));
                }
                if id == "mute" {
                    command.push("-an".into());
                }
            }
        }
        command.push(output.into());
        run_process(ffmpeg, &command, cancel)?;
        Ok(())
    }

    fn probe(&self, input: &Path, select: &str, entries: &str, cancel: &Cancel) -> Result<String> {
        let mut arguments = args(&[
            "-v",
            "error",
            "-select_streams",
            select,
            "-show_entries",
            entries,
            "-of",
            "csv=p=0",
        ]);
        arguments.push(input.into());
        run_process(self.engines.ffprobe.as_deref(), &arguments, cancel)
    }

    fn has_audio(&self, input: &Path, cancel: &Cancel) -> Result<bool> {
        Ok(!self.probe(input, "a:0", "stream=index", cancel)?.is_empty())
    }

    pub(super) fn join_video(
        &self,
        files: &[PathBuf],
        output: &Path,
        cancel: &Cancel,
    ) -> Result<()> {
        if files.len() < 2 {
            bail!("Select at least two video files to join.");
        }
        let work = tempfile::tempdir()?;
        let size = self.probe(&files[0], "v:0", "stream=width,height", cancel)?;
        let (width, height) = size
            .split_once(',')
            .ok_or_else(|| anyhow!("Could not read the first video dimensions."))?;
        let width = (width.parse::<u32>()? / 2 * 2).max(2);
        let height = (height.parse::<u32>()? / 2 * 2).max(2);
        let filter = format!(
            "scale={width}:{height}:force_original_aspect_ratio=decrease,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2,setsar=1"
        );
        let mut list = String::new();
        for (index, path) in files.iter().enumerate() {
            let audio = self.has_audio(path, cancel)?;
            let mut command = args(&["-nostdin", "-v", "error", "-i"]);
            command.push(path.into());
            if !audio {
                command.extend(args(&["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo"]));
            }
            command.extend(args(&[
                "-map",
                "0:v:0",
                "-map",
                if audio { "0:a:0" } else { "1:a:0" },
                "-vf",
                &filter,
                "-r",
                "30",
                "-c:v",
                "libx264",
                "-preset",
                &self.preferences.video_preset,
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-ar",
                "48000",
                "-ac",
                "2",
                "-af",
                "apad",
                "-shortest",
            ]));
            let name = format!("clip-{index}.mp4");
            command.push(work.path().join(&name).into());
            run_process(self.engines.ffmpeg.as_deref(), &command, cancel)?;
            list.push_str(&format!("file '{name}'\n"));
        }
        let manifest = work.path().join("clips.txt");
        fs::write(&manifest, list)?;
        let mut command = args(&[
            "-nostdin", "-v", "error", "-f", "concat", "-safe", "1", "-i",
        ]);
        command.push(manifest.into());
        command.extend(args(&["-c", "copy"]));
        command.push(output.into());
        run_process(self.engines.ffmpeg.as_deref(), &command, cancel)?;
        Ok(())
    }

    pub(super) fn office_convert(
        &self,
        input: &Path,
        output: &Path,
        ext: &str,
        cancel: &Cancel,
    ) -> Result<()> {
        let work = tempfile::tempdir()?;
        let profile = url::Url::from_directory_path(work.path().join("profile"))
            .map_err(|_| anyhow!("Could not create a local LibreOffice profile."))?;
        let filter = if ext == "tsv" {
            "csv:Text - txt - csv (StarCalc):9,34,76"
        } else {
            ext
        };
        let command = [
            OsString::from(format!("-env:UserInstallation={profile}")),
            "--headless".into(),
            "--convert-to".into(),
            filter.into(),
            "--outdir".into(),
            work.path().into(),
            input.into(),
        ];
        run_process(self.engines.office.as_deref(), &command, cancel)?;
        let actual_ext = if ext == "tsv" { "csv" } else { ext };
        let stem = input
            .file_stem()
            .ok_or_else(|| anyhow!("The input does not have a filename."))?;
        let mut name = stem.to_os_string();
        name.push(format!(".{actual_ext}"));
        fs::copy(work.path().join(name), output)
            .with_context(|| format!("LibreOffice could not convert this file to {ext}."))?;
        Ok(())
    }
}
