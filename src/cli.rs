//! Headless command line, modelled on `scrot` / `maim`.
//!
//! `pinsight shot` captures without creating a window, which is what a Linux
//! desktop without a tray (or any shell script / CI job) wants:
//!
//! ```text
//! pinsight shot                          # whole monitor → save dir, print path
//! pinsight shot --out shot.png           # whole monitor → shot.png
//! pinsight shot --region 10,20,640,480   # physical rectangle
//! pinsight shot --clipboard              # whole monitor → clipboard
//! pinsight shot --delay 3 --out s.png    # wait 3 s first
//! pinsight shot --monitor 1              # pick a monitor by id
//! pinsight pdf a.png b.png --out book.pdf  # images → one PDF (long ones paginate)
//! ```
//!
//! Everything here avoids `eframe`: no window, no GL context, so it works over
//! SSH/X11 forwarding and in headless-ish sessions where a GUI cannot start.

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};

use crate::capture;
use crate::pdf;
use crate::util::{self, PhysRect};

const USAGE: &str = "\
pinsight shot — capture without the GUI (scrot/maim style)

USAGE:
    pinsight shot [OPTIONS]

OPTIONS:
    --out <FILE>        write the PNG here (default: the configured save dir)
    --region X,Y,W,H    capture a physical-desktop rectangle
    --monitor <ID>      capture one monitor (see --list-monitors)
    --window <ID>       capture one top-level window (see --list-windows)
    --window-shadow <MODE>  off | system | synthetic (used with --window;
                        default follows Settings → Output → Window shadow)
    --clipboard         copy the image to the clipboard
    --max-kb <KB>       save as JPEG under this size (not with --out)
    --ocr               recognise text with Windows.Media.Ocr and print it
    --delay <SECONDS>   wait before capturing
    --filter <CODE>     apply an image adjustment (repeatable, applied in order)
    --workflow <CODES>  run an after-capture workflow (comma-separated codes,
                        see --list-workflow); overrides --out/--clipboard/--upload
    --list-monitors     print monitor ids and exit
    --list-windows      print window ids/titles and exit
    --list-filters      print the available --filter codes and exit
    --list-workflow     print the after-capture workflow action codes and exit
    -h, --help          show this help

NOTE:
    --ocr uses the offline engine built into Windows 10/11; the recognised
    text is printed to stdout and the saved image path (if any) to stderr.
    --filter codes: rotate90, rotate270, rotate180, fliph, flipv, gray,
    invert, blur:<sigma>, emboss, rotate:<degrees> (e.g. rotate:30).

OTHER COMMANDS:
    pinsight pdf <imgs...> --out book.pdf   images → one PDF
    pinsight gif                            GIF editor CLI
    pinsight voice                          record a voice note
    pinsight ai <image>                     analyse an image with the vision model
                                            configured in Settings → AI
    pinsight mcp-http [--port N] [--ocr]    serve the MCP tools over loopback HTTP
    pinsight healthcheck [--port N]         probe that HTTP endpoint (exit 0 = ok)
    pinsight update-check [--download]      check GitHub Releases for a build
                                            matching this machine

FLAGS:
    --mcp               serve the MCP tools over stdio, headless: no window, no
                        event loop, no display server (what an MCP client
                        launches in its `command`/`args`)
    --mcp --with-gui    the window *and* the stdio server in one process, so the
                        window-backed tools (capture, pins, status) work over
                        stdio
    -V, --version       print the version
";

/// Returns true when the arguments asked for the CLI and it ran.
pub fn maybe_run(args: &[String]) -> Option<Result<()>> {
    let (cmd, rest) = args.split_first()?;
    match cmd.as_str() {
        "shot" | "capture" | "screenshot" => Some(run(rest)),
        "ai" | "analyze" => Some(run_ai(rest)),
        "mcp-http" => Some(run_mcp_http(rest)),
        "pdf" | "export-pdf" => Some(run_pdf(rest)),
        "gif" => Some(run_gif(rest)),
        "voice" => Some(run_voice(rest)),
        "update-check" | "update" => Some(run_update_check(rest)),
        "healthcheck" => Some(run_healthcheck(rest)),
        "help" if args.len() == 1 => {
            print!("{USAGE}");
            Some(Ok(()))
        }
        _ => None,
    }
}

/// `pinsight healthcheck [--port N]` — probe the MCP HTTP endpoint.
///
/// The Docker image uses it as its `HEALTHCHECK`: a container that is running
/// but whose listener died should not report healthy. Exits 0 when `GET
/// /health` answers with the server name, 1 otherwise (and prints the URL it
/// tried, so a failed check says which port it looked at).
fn run_healthcheck(args: &[String]) -> Result<()> {
    const USAGE: &str = "\
pinsight healthcheck — probe the loopback MCP HTTP endpoint

USAGE:
    pinsight healthcheck [--port N] [--url URL]

EXITS:
    0  the endpoint answered as PinSight
    1  no answer, or the wrong service
";
    let cfg = crate::config::Config::load_or_warn();
    let mut port = cfg.mcp_http_port;
    let mut url: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--port" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| anyhow!("--port needs a number"))?;
                port = v.parse().context("--port expects a number 1-65535")?;
            }
            "--url" => {
                i += 1;
                url = Some(
                    args.get(i)
                        .ok_or_else(|| anyhow!("--url needs a value"))?
                        .clone(),
                );
            }
            "-h" | "--help" => {
                print!("{USAGE}");
                return Ok(());
            }
            other => {
                return Err(anyhow!(
                    "unknown argument `{other}` (try `pinsight healthcheck --help`)"
                ));
            }
        }
        i += 1;
    }
    let endpoint = url.unwrap_or_else(|| format!("http://127.0.0.1:{port}/health"));
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .build()
        .context("could not build the HTTP client")?;
    let text = client
        .get(&endpoint)
        .send()
        .map_err(|e| anyhow!("{endpoint} did not answer: {e}"))?
        .text()
        .unwrap_or_default();
    // The body names the service, so a different program on the port is not
    // mistaken for a healthy PinSight.
    let parsed: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| anyhow!("{endpoint} answered with non-JSON: {e}"))?;
    if parsed.get("server").and_then(|v| v.as_str()) != Some("pinsight") {
        return Err(anyhow!("{endpoint} answered, but it is not PinSight"));
    }
    println!("{endpoint} ok");
    Ok(())
}

/// `pinsight update-check [--download]` — run the same GitHub release check the
/// GUI uses and print the result, so the updater can be verified (and used from
/// scripts) without opening the window.
fn run_update_check(args: &[String]) -> Result<()> {
    let download = args.iter().any(|a| a == "--download" || a == "-d");
    let cfg = crate::config::Config::load_or_warn();
    let report = crate::update::fetch(&cfg).map_err(|e| anyhow!("{e}"))?;
    let target = report.available().or_else(|| report.newest());
    match &target {
        Some(rel) if report.available().is_some() => {
            println!("new version {} (current {})", rel.version, report.current);
            println!("page: {}", rel.html_url);
        }
        Some(rel) => println!(
            "up to date (current {}); latest release {}",
            report.current, rel.version
        ),
        None => println!("up to date (current {}); no releases found", report.current),
    }
    let asset = target.and_then(|rel| rel.asset.clone());
    match &asset {
        Some(a) => println!("asset: {} ({})", a.name, crate::update::human_size(a.size)),
        None => println!("asset: none for {}", crate::update::platform_key()),
    }

    if download {
        let Some(asset) = asset else {
            return Err(anyhow!("no downloadable asset for this platform"));
        };
        println!("downloading…");
        let checksums = target.and_then(|rel| rel.checksums.clone());
        let job =
            crate::update::start_download(cfg, asset, checksums, crate::update::download_dir());
        match job.rx.recv() {
            Ok(Ok(path)) => println!("downloaded: {}", path.display()),
            Ok(Err(e)) => return Err(anyhow!("{e}")),
            Err(e) => return Err(anyhow!("{e}")),
        }
    }
    Ok(())
}

/// Parse `--delay` seconds into a value safe for `Duration::from_secs_f32`.
/// That constructor panics on NaN, infinities, negatives, and values beyond
/// the u64-second range — unacceptable in a headless CLI where a bad argument
/// must produce a clean stderr message, never an abort.
/// The upper bound is 24 h, well past any sane "wait before capture" use.
fn parse_delay(value: &str) -> Result<f32> {
    let seconds: f32 = value.parse().context("--delay expects a number")?;
    if !seconds.is_finite() || !(0.0..=86_400.0).contains(&seconds) {
        return Err(anyhow!(
            "--delay must be a finite number of seconds between 0 and 86400 (got `{value}`)"
        ));
    }
    Ok(seconds)
}

fn run(args: &[String]) -> Result<()> {
    let mut out: Option<PathBuf> = None;
    let mut region: Option<PhysRect> = None;
    let mut monitor_id: Option<u32> = None;
    let mut window_id: Option<u32> = None;
    let mut window_shadow: Option<crate::window_shadow::Mode> = None;
    let mut clipboard = false;
    let mut cli_max_kb: Option<usize> = None;
    let mut delay = 0.0_f32;
    let mut ocr = false;
    let mut upload = false;
    let mut list = false;
    let mut list_windows = false;
    let mut list_filters = false;
    let mut list_workflow = false;
    let mut filters: Vec<crate::filters::Filter> = Vec::new();
    let mut workflow: Vec<String> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" | "-o" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| anyhow!("--out needs a file path"))?;
                out = Some(PathBuf::from(value));
            }
            "--region" | "-r" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| anyhow!("--region needs X,Y,W,H"))?;
                region = Some(parse_region(value)?);
            }
            "--monitor" | "-m" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| anyhow!("--monitor needs an id"))?;
                monitor_id = Some(value.parse().context("--monitor expects a number")?);
            }
            "--clipboard" | "-c" => clipboard = true,
            "--max-kb" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| anyhow!("--max-kb needs a size in KiB"))?;
                let kb: usize = value
                    .parse()
                    .context("--max-kb expects a positive integer")?;
                if kb == 0 {
                    return Err(anyhow!("--max-kb must be greater than zero"));
                }
                cli_max_kb = Some(kb);
            }
            "--ocr" => ocr = true,
            "--upload" => upload = true,
            "--delay" | "-d" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| anyhow!("--delay needs seconds"))?;
                delay = parse_delay(value)?;
            }
            "--filter" | "-f" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| anyhow!("--filter needs a code"))?;
                let f = crate::filters::Filter::from_code(value).ok_or_else(|| {
                    anyhow!("unknown filter `{value}` (try `pinsight shot --help`)")
                })?;
                filters.push(f);
            }
            "--list-monitors" => list = true,
            "--window" | "-w" => {
                i += 1;
                let value = args.get(i).ok_or_else(|| anyhow!("--window needs an id"))?;
                window_id = Some(value.parse().context("--window expects a number")?);
            }
            "--window-shadow" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| anyhow!("--window-shadow needs a mode"))?;
                window_shadow =
                    Some(crate::window_shadow::Mode::from_code(value).ok_or_else(|| {
                        anyhow!("unknown window-shadow mode `{value}` (off|system|synthetic)")
                    })?);
            }
            "--list-windows" => list_windows = true,
            "--list-filters" => list_filters = true,
            "--list-workflow" => list_workflow = true,
            "--workflow" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| anyhow!("--workflow needs comma-separated codes"))?;
                workflow.extend(
                    value
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty()),
                );
            }
            "-h" | "--help" => {
                print!("{USAGE}");
                return Ok(());
            }
            other => {
                return Err(anyhow!(
                    "unknown argument `{other}` (try `pinsight shot --help`)"
                ));
            }
        }
        i += 1;
    }

    if out.is_some() && cli_max_kb.is_some() {
        return Err(anyhow!(
            "--max-kb cannot be combined with --out (which writes a lossless PNG); \
             omit --out to use the configured output folder"
        ));
    }

    if list {
        for monitor in capture::monitors()? {
            println!(
                "{}\t{}x{}+{}+{}\t{}",
                monitor.id,
                monitor.rect.w,
                monitor.rect.h,
                monitor.rect.x,
                monitor.rect.y,
                monitor.name
            );
        }
        return Ok(());
    }

    if list_windows {
        for w in capture::list_windows() {
            println!(
                "{}\t{}x{}+{}+{}\t{}\t{}",
                w.id, w.rect.w, w.rect.h, w.rect.x, w.rect.y, w.app, w.title
            );
        }
        return Ok(());
    }

    if list_filters {
        for f in crate::filters::Filter::PANEL {
            println!("{}", f.code());
        }
        // Parameterised codes are not in the fixed panel; document them too.
        println!("blur:<sigma>");
        println!("rotate:<degrees>");
        return Ok(());
    }

    if list_workflow {
        use crate::automation::{ExtraFormat, WorkflowAction};
        for a in [
            WorkflowAction::Save,
            WorkflowAction::CopyImage,
            WorkflowAction::Upload,
            WorkflowAction::CopyLink,
            WorkflowAction::Notify,
        ] {
            println!("{}", a.code());
        }
        for f in [
            ExtraFormat::Jpeg,
            ExtraFormat::Webp,
            ExtraFormat::Bmp,
            ExtraFormat::Tiff,
            ExtraFormat::Gif,
        ] {
            println!("save:{}", f.as_str());
        }
        return Ok(());
    }

    if delay > 0.0 {
        std::thread::sleep(Duration::from_secs_f32(delay));
    }

    let captured = match region {
        Some(rect) => capture::grab_physical_rect(rect)?,
        None => {
            if let Some(id) = window_id {
                let cfg = crate::config::Config::load_or_warn();
                let mode = window_shadow.unwrap_or(cfg.window_shadow);
                crate::window_shadow::grab(id, mode, cfg.window_shadow_padding)?
            } else {
                let info = match monitor_id {
                    Some(id) => capture::find_monitor(id)?,
                    None => capture::monitor_at_cursor()?,
                };
                capture::grab_monitor(&info)?
            }
        }
    };
    let image = if filters.is_empty() {
        captured
    } else {
        crate::filters::apply_chain(&captured, &filters)
    };

    if ocr {
        let words = crate::ocr::recognize(image.clone())
            .context("OCR failed (Windows.Media.Ocr is Windows 10/11 only)")?;
        // stdout carries only the recognised text so it can be piped or
        // redirected cleanly; any saved path is reported on stderr below.
        println!("{}", crate::ocr::words_to_text(&words));
    }

    // An explicit --workflow takes over the whole after-capture stage: run the
    // normalised chain on a worker-free synchronous path (CLI is headless) and
    // print the resulting paths/links, one per line, for shell consumption.
    if !workflow.is_empty() {
        let config = crate::config::Config::load_or_warn();
        let mut params = crate::autorun::RunParams::from_config(&config);
        if let Some(dir) = &out {
            params.save_dir = dir
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(&config.save_dir)
                .to_path_buf();
        }
        if params.upload.backend == crate::config::UploadBackend::Local
            && params.upload.local.folder.as_os_str().is_empty()
        {
            params.upload.local.folder = config.save_dir.join("uploaded");
        }
        let actions = crate::automation::WorkflowAction::parse_all(&workflow);
        if actions.is_empty() {
            anyhow::bail!("--workflow contained no valid codes (see --list-workflow)");
        }
        let plan = crate::automation::plan(&actions);
        let report = crate::autorun::execute(&image, &plan, &params, None);
        for path in &report.saved {
            println!("{}", path.display());
        }
        if let Some(link) = &report.link {
            println!("{link}");
        }
        for err in &report.errors {
            eprintln!("pinsight: {err}");
        }
        return Ok(());
    }

    if upload {
        let config = crate::config::Config::load_or_warn();
        let mut upload_cfg = config.upload.clone();
        if upload_cfg.backend == crate::config::UploadBackend::Local
            && upload_cfg.local.folder.as_os_str().is_empty()
        {
            upload_cfg.local.folder = config.save_dir.join("uploaded");
        }
        let url = crate::upload::upload_image(&image, &upload_cfg).context("upload failed")?;
        // stdout stays machine-readable: the shareable link, nothing else.
        println!("{url}");
        return Ok(());
    }

    if clipboard {
        let mut board = arboard::Clipboard::new().context("opening the clipboard")?;
        board
            .set_image(util::to_arboard(&image))
            .context("writing the image to the clipboard")?;
    }

    // Like maim: with neither --out nor --clipboard, still produce a file so a
    // shell script can capture the printed path.
    if out.is_some() || !clipboard {
        let path = match out {
            Some(path) => {
                util::save_png_to(&image, &path)?;
                path
            }
            None => {
                let config = crate::config::Config::load_or_warn();
                util::save_image(
                    &image,
                    &config.save_dir,
                    &util::SaveOptions {
                        template: config.name_template.clone(),
                        quality: config.image_quality,
                        max_kb: cli_max_kb,
                        // A size target implies a lossy format (PNG cannot be
                        // compressed down to an arbitrary byte budget).
                        format: if cli_max_kb.is_some() {
                            util::ImageFormat::Jpeg
                        } else {
                            config.image_format
                        },
                        title: String::new(),
                        decorations: config.decorations.clone(),
                    },
                )?
            }
        };
        if ocr {
            // Keep stdout (the text) machine-readable; report the file on stderr.
            eprintln!("{}", path.display());
        } else {
            // stdout stays machine-readable: one absolute path, nothing else.
            println!("{}", path.display());
        }
    }
    Ok(())
}

fn run_pdf(args: &[String]) -> Result<()> {
    const PDF_USAGE: &str = "\
pinsight pdf — bundle screenshots into a PDF (scrot/maim style)

USAGE:
    pinsight pdf <IMAGE...> [--out FILE]

    Images become one PDF page each. Tall captures (long screenshots) are split
    across several portrait pages so the text stays readable. Transparency is
    flattened over white.

OPTIONS:
    <IMAGE...>        one or more image files (png/jpg/webp/bmp/tif/gif)
    --out <FILE>      output PDF (default: the first image with a .pdf extension)
    -h, --help        show this help
";
    let mut inputs: Vec<PathBuf> = Vec::new();
    let mut out: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" | "-o" => {
                i += 1;
                let value = args.get(i).ok_or_else(|| anyhow!("--out needs a path"))?;
                out = Some(PathBuf::from(value));
            }
            "-h" | "--help" => {
                print!("{PDF_USAGE}");
                return Ok(());
            }
            other => {
                if other.starts_with('-') {
                    return Err(anyhow!(
                        "unknown argument `{other}` (try `pinsight pdf --help`)"
                    ));
                }
                inputs.push(PathBuf::from(other));
            }
        }
        i += 1;
    }
    if inputs.is_empty() {
        return Err(anyhow!("no input images — try `pinsight pdf --help`"));
    }
    let out = match out {
        Some(path) => path,
        None => {
            let mut fallback = inputs[0].clone();
            fallback.set_extension("pdf");
            fallback
        }
    };
    pdf::export_paths(&inputs, &out)?;
    // Machine-readable: the produced file path on stdout.
    println!("{}", out.display());
    Ok(())
}

fn run_gif(args: &[String]) -> Result<()> {
    const GIF_USAGE: &str = "\
pinsight gif — edit an animated GIF (scrot/maim style)

USAGE:
    pinsight gif <trim|crop|text|mp4> <INPUT> [OPTIONS]

OPERATIONS:
    trim        keep frames [--start N]..[--end N] (end 0 = last)
    crop        cut a rectangle --x --y --w --h
    text        burn --text onto every frame (--font N, --pos 0..4)
    mp4         convert to H.264 MP4 (needs ffmpeg)

OPTIONS:
    --out <FILE>      output path (default: <input>-out.gif|mp4)
    --speed <1..30>   GIF quality (1 fast, 30 best; default 10)
    --pos <0..4>      0 top-left 1 top-right 2 bottom-left 3 bottom-right 4 center
    -h, --help        show this help

EXAMPLES:
    pinsight gif trim clip.gif --start 2 --end 20
    pinsight gif crop clip.gif --x 10 --y 10 --w 200 --h 120
    pinsight gif text clip.gif --text \"Hello\" --font 48 --pos 3
    pinsight gif mp4 clip.gif
";
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        print!("{GIF_USAGE}");
        return Ok(());
    }
    let op = args[0].as_str();
    let rest = &args[1..];
    let mut input: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut start = 0u32;
    let mut end = 0u32;
    let mut x = 0u32;
    let mut y = 0u32;
    let mut w = 0u32;
    let mut h = 0u32;
    let mut text = String::new();
    let mut font = 32u32;
    let mut pos = 3u8;
    let mut speed = 10i32;
    // Consume the value that follows a flag. A free fn (not a closure) so it
    // does not capture `i`, which would block the `i += 1` at the loop's end.
    fn take<'a>(rest: &'a [String], i: &mut usize) -> Result<&'a String> {
        *i += 1;
        rest.get(*i)
            .ok_or_else(|| anyhow!("missing value after `{}`", rest[*i - 1]))
    }
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--out" | "-o" => {
                out = Some(PathBuf::from(take(rest, &mut i)?));
            }
            "--start" => {
                start = take(rest, &mut i)?
                    .parse()
                    .context("--start expects a number")?;
            }
            "--end" => {
                end = take(rest, &mut i)?
                    .parse()
                    .context("--end expects a number")?;
            }
            "--x" => {
                x = take(rest, &mut i)?
                    .parse()
                    .context("--x expects a number")?;
            }
            "--y" => {
                y = take(rest, &mut i)?
                    .parse()
                    .context("--y expects a number")?;
            }
            "--w" => {
                w = take(rest, &mut i)?
                    .parse()
                    .context("--w expects a number")?;
            }
            "--h" => {
                h = take(rest, &mut i)?
                    .parse()
                    .context("--h expects a number")?;
            }
            "--text" => {
                text = take(rest, &mut i)?.clone();
            }
            "--font" => {
                font = take(rest, &mut i)?
                    .parse()
                    .context("--font expects a number")?;
            }
            "--pos" => {
                pos = take(rest, &mut i)?.parse().context("--pos expects 0..4")?;
            }
            "--speed" => {
                speed = take(rest, &mut i)?
                    .parse()
                    .context("--speed expects a number")?;
            }
            other => {
                if other.starts_with('-') {
                    return Err(anyhow!(
                        "unknown argument `{other}` (try `pinsight gif --help`)"
                    ));
                }
                if input.is_none() {
                    input = Some(PathBuf::from(other));
                } else {
                    return Err(anyhow!(
                        "unexpected argument `{other}` (try `pinsight gif --help`)"
                    ));
                }
            }
        }
        i += 1;
    }
    let input = input.ok_or_else(|| anyhow!("missing input GIF (try `pinsight gif --help`)"))?;
    if !input.exists() {
        return Err(anyhow!("input not found: {}", input.display()));
    }
    let out = match out {
        Some(p) => p,
        None => {
            let mut o = input.clone();
            let stem = o
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            o.set_file_name(format!("{stem}-out"));
            o.set_extension(if op == "mp4" { "mp4" } else { "gif" });
            o
        }
    };
    match op {
        "trim" => crate::gifedit::trim(
            &input,
            &out,
            start as usize,
            if end == 0 { None } else { Some(end as usize) },
            speed,
        )?,
        "crop" => crate::gifedit::crop(&input, &out, x, y, w, h, speed)?,
        "text" => {
            let position = match pos {
                0 => crate::gifedit::TextPos::TopLeft,
                1 => crate::gifedit::TextPos::TopRight,
                2 => crate::gifedit::TextPos::BottomLeft,
                3 => crate::gifedit::TextPos::BottomRight,
                _ => crate::gifedit::TextPos::Center,
            };
            crate::gifedit::add_text(
                &input,
                &out,
                &crate::gifedit::TextOptions {
                    text,
                    font_size: font,
                    color: [255, 255, 255],
                    position,
                },
                speed,
            )?;
        }
        "mp4" => crate::gifedit::to_mp4(&input, &out)?,
        other => {
            return Err(anyhow!(
                "unknown operation `{other}` (try `pinsight gif --help`)"
            ));
        }
    }
    // Machine-readable: the produced file path on stdout.
    println!("{}", out.display());
    Ok(())
}

fn run_voice(args: &[String]) -> Result<()> {
    const VOICE_USAGE: &str = "\
pinsight voice — record a microphone voice note to WAV (needs ffmpeg)

USAGE:
    pinsight voice [--out FILE] [--seconds N]

OPTIONS:
    --out <FILE>      output WAV (default: voice-note.wav)
    --seconds <N>     stop after N seconds (default: record until interrupted)
    -h, --help        show this help
";
    let mut out: Option<PathBuf> = None;
    let mut seconds: Option<u32> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" | "-o" => {
                i += 1;
                let v = args.get(i).ok_or_else(|| anyhow!("--out needs a path"))?;
                out = Some(PathBuf::from(v));
            }
            "--seconds" | "-s" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| anyhow!("--seconds needs a number"))?;
                seconds = Some(v.parse().context("--seconds expects a number")?);
            }
            "-h" | "--help" => {
                print!("{VOICE_USAGE}");
                return Ok(());
            }
            other => {
                return Err(anyhow!(
                    "unknown argument `{other}` (try `pinsight voice --help`)"
                ));
            }
        }
        i += 1;
    }
    let out = out.unwrap_or_else(|| PathBuf::from("voice-note.wav"));
    crate::voice::record(&out, seconds).context("voice recording failed")?;
    // Machine-readable: the produced file path on stdout.
    println!("{}", out.display());
    Ok(())
}

/// `pinsight ai <image> [--prompt "..."] [--model M] [--json]`
///
/// The headless twin of the overlay's AI pill: same settings, same request, so
/// the feature can be scripted and — importantly — verified without a display.
fn run_ai(args: &[String]) -> Result<()> {
    const AI_USAGE: &str = "\
pinsight ai — analyse an image with the vision model from Settings → AI

USAGE:
    pinsight ai <IMAGE> [OPTIONS]

OPTIONS:
    --prompt <TEXT>   question or instruction (default: the configured prompt)
    --model <ID>      override the configured model
    --provider <P>    override the protocol: openai | anthropic | google
    --no-ocr          do not attach the locally recognised text
    --json            print a JSON object instead of plain text
    -h, --help        show this help

The endpoint, key, protocol and image size come from config.json (Settings → AI).
The protocol is also guessed from the base URL when the config still says
`openai`: a Claude or Gemini URL is routed to its own API.
";
    let mut image: Option<PathBuf> = None;
    let mut prompt: Option<String> = None;
    let mut model: Option<String> = None;
    let mut provider_override: Option<crate::ai::Provider> = None;
    let mut include_ocr = true;
    let mut json_out = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--provider" => {
                i += 1;
                let raw = args
                    .get(i)
                    .ok_or_else(|| anyhow!("--provider needs a value (openai|anthropic|google)"))?;
                let lower = raw.trim().to_ascii_lowercase();
                if !matches!(
                    lower.as_str(),
                    "openai" | "anthropic" | "claude" | "google" | "gemini"
                ) {
                    return Err(anyhow!(
                        "unknown provider `{raw}` (expected openai | anthropic | google)"
                    ));
                }
                provider_override = Some(crate::ai::Provider::parse(&lower));
            }
            "--prompt" | "-p" => {
                i += 1;
                prompt = Some(
                    args.get(i)
                        .ok_or_else(|| anyhow!("--prompt needs text"))?
                        .clone(),
                );
            }
            "--model" | "-m" => {
                i += 1;
                model = Some(
                    args.get(i)
                        .ok_or_else(|| anyhow!("--model needs an id"))?
                        .clone(),
                );
            }
            "--no-ocr" => include_ocr = false,
            "--json" => json_out = true,
            "-h" | "--help" => {
                print!("{AI_USAGE}");
                return Ok(());
            }
            other if other.starts_with('-') => {
                return Err(anyhow!(
                    "unknown argument `{other}` (try `pinsight ai --help`)"
                ));
            }
            path => {
                image = Some(PathBuf::from(path));
            }
        }
        i += 1;
    }

    let path = image.ok_or_else(|| anyhow!("pinsight ai needs an image path"))?;
    let bytes = std::fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?;
    let img = image::load_from_memory(&bytes)
        .with_context(|| format!("cannot decode {}", path.display()))?
        .to_rgba8();

    let cfg = crate::config::Config::load_or_warn();
    let proxy = crate::update::proxy_url(&cfg);
    let prefs = cfg.ai.clone();
    if !prefs.is_configured() {
        return Err(anyhow!(
            "AI is not configured ({}). Enable it in Settings → AI, or set it in config.json.",
            prefs.blocked_reason().unwrap_or("unknown")
        ));
    }
    let ocr_text = if include_ocr && prefs.include_ocr {
        crate::ocr::recognize(img.clone())
            .map(|words| crate::ocr::words_to_text(&words))
            .ok()
            .filter(|t| !t.trim().is_empty())
    } else {
        None
    };
    let effective_model = model.unwrap_or_else(|| prefs.model.clone());
    let effective_prompt = prompt.unwrap_or_else(|| prefs.effective_prompt().to_string());
    let provider = provider_override.unwrap_or_else(|| prefs.protocol());
    let req = crate::ai::AiRequest {
        base_url: &prefs.base_url,
        api_key: &prefs.api_key,
        model: &effective_model,
        prompt: &effective_prompt,
        max_tokens: prefs.max_tokens,
        timeout_secs: prefs.timeout_secs,
        max_side: prefs.max_side,
        ocr_text: ocr_text.as_deref(),
        proxy: proxy.as_deref(),
        provider,
    };
    let answer = crate::ai::analyze(&img, &req).map_err(|e| anyhow!("{e}"))?;
    if json_out {
        println!(
            "{}",
            serde_json::json!({
                "answer": answer,
                "model": effective_model,
                "prompt": effective_prompt,
                "provider": provider.key()
            })
        );
    } else {
        println!("{answer}");
    }
    Ok(())
}

/// `pinsight mcp-http [--port N]`
///
/// Serve the MCP tools over loopback HTTP without the GUI. Useful for verifying
/// the endpoint in a terminal, and for clients that want an always-on server
/// without a window. Runs until interrupted.
fn run_mcp_http(args: &[String]) -> Result<()> {
    const USAGE: &str = "\
pinsight mcp-http — serve the MCP tools over HTTP on 127.0.0.1

USAGE:
    pinsight mcp-http [--port N]

OPTIONS:
    --port <N>    TCP port (default: the configured port, 8712)
    -h, --help    show this help

The endpoint accepts JSON-RPC at POST http://127.0.0.1:<port>/mcp and reports
its state at GET /health. It binds to loopback only.
";
    let cfg = crate::config::Config::load_or_warn();
    let mut port = cfg.mcp_http_port;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--port" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| anyhow!("--port needs a number"))?;
                // Port 0 would let the OS pick an ephemeral port and print a
                // URL nobody can predict; reject it instead of surprising the
                // caller.
                let parsed: u16 = v.parse().context("--port expects a number 1-65535")?;
                if parsed == 0 {
                    return Err(anyhow!("--port must be between 1 and 65535"));
                }
                port = parsed;
            }
            "-h" | "--help" => {
                print!("{USAGE}");
                return Ok(());
            }
            other => {
                return Err(anyhow!(
                    "unknown argument `{other}` (try `pinsight mcp-http --help`)"
                ));
            }
        }
        i += 1;
    }
    // No GUI: UI commands have nobody to serve them. The receiver is dropped,
    // so a stray send fails at once instead of queueing up forever, and
    // `headless = true` below makes the UI-backed tools answer with a clear
    // message before they ever reach the channel.
    let (tx, _rx) = std::sync::mpsc::channel();
    // `headless = true`: tools that need the GUI fail at once with a clear
    // message instead of waiting out the UI reply timeout.
    let http = crate::mcp::start_http(
        tx,
        cfg.save_dir.clone(),
        port,
        crate::mcp::new_counter(),
        true,
        None,
    )
    .with_context(|| format!("cannot listen on 127.0.0.1:{port}"))?;
    println!("MCP HTTP endpoint: {}", http.url());
    println!("Authorization:     {}", http.auth_header());
    println!("health:            http://127.0.0.1:{}/health", http.port);
    println!("Ctrl+C to stop.");
    loop {
        std::thread::sleep(Duration::from_secs(3600));
    }
}

fn parse_region(value: &str) -> Result<PhysRect> {
    let parts: Vec<&str> = value.split(',').map(|p| p.trim()).collect();
    if parts.len() != 4 {
        return Err(anyhow!("--region expects X,Y,W,H (got `{value}`)"));
    }
    let nums: Vec<i64> = parts
        .iter()
        .map(|p| p.parse::<i64>().context("--region expects four integers"))
        .collect::<Result<_>>()?;
    let x = i32::try_from(nums[0]).map_err(|_| anyhow!("--region x is out of i32 range"))?;
    let y = i32::try_from(nums[1]).map_err(|_| anyhow!("--region y is out of i32 range"))?;
    // Clamp dimensions: a hostile huge w/h would make grab_physical_rect
    // allocate w*h*4 bytes and abort the process. 16384 covers every real
    // display (mirrors the MCP tool's parse_region guard).
    const MAX_SIDE: i64 = 16_384;
    let w = (nums[2].clamp(1, MAX_SIDE)) as u32;
    let h = (nums[3].clamp(1, MAX_SIDE)) as u32;
    Ok(PhysRect { x, y, w, h })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_region() {
        let r = parse_region("10,20,640,480").unwrap();
        assert_eq!((r.x, r.y, r.w, r.h), (10, 20, 640, 480));
    }

    #[test]
    fn rejects_malformed_regions() {
        assert!(parse_region("10,20,640").is_err());
        assert!(parse_region("a,b,c,d").is_err());
        assert!(parse_region("10,20,0,0").is_ok(), "zero size clamps to 1");
    }

    #[test]
    fn region_dimensions_are_clamped_to_a_sane_maximum() {
        // A hostile huge size must not reach RgbaImage::new and abort (panic=abort).
        let r = parse_region("0,0,4294967295,4294967295").unwrap();
        assert_eq!((r.w, r.h), (16384, 16384));
        let r = parse_region("0,0,-50,-50").unwrap();
        assert_eq!((r.w, r.h), (1, 1));
    }

    #[test]
    fn ai_and_mcp_http_subcommands_are_claimed() {
        // `ai --help` / `mcp-http --help` print usage and return before any
        // network or bind, so they are safe to run in CI.
        assert!(maybe_run(&["ai".into(), "--help".into()]).unwrap().is_ok());
        assert!(
            maybe_run(&["mcp-http".into(), "--help".into()])
                .unwrap()
                .is_ok()
        );
        // `ai` with no image is a clear error, not a silent no-op.
        let err = maybe_run(&["ai".into()]).unwrap().unwrap_err();
        assert!(err.to_string().contains("image"), "{err}");
        // A bogus flag is rejected instead of being taken for a path.
        assert!(maybe_run(&["ai".into(), "--nope".into()]).unwrap().is_err());
        // Port 0 must be refused rather than binding an unpredictable port.
        let err = maybe_run(&["mcp-http".into(), "--port".into(), "0".into()])
            .unwrap()
            .unwrap_err();
        assert!(err.to_string().contains("65535"), "{err}");
    }

    #[test]
    fn only_claims_its_own_subcommands() {
        assert!(maybe_run(&["shot".into()]).is_some());
        assert!(maybe_run(&["pdf".into(), "a.png".into(), "b.png".into()]).is_some());
        assert!(maybe_run(&["--mcp".into()]).is_none());
        assert!(maybe_run(&[]).is_none());
    }

    #[test]
    fn list_options_print_codes_without_capturing() {
        // These short-circuit before any screen grab, so they are safe in CI.
        assert!(
            maybe_run(&["shot".into(), "--list-filters".into()])
                .unwrap()
                .is_ok()
        );
        assert!(
            maybe_run(&["shot".into(), "--list-workflow".into()])
                .unwrap()
                .is_ok()
        );
    }

    #[test]
    fn parse_delay_rejects_panicking_values() {
        assert_eq!(parse_delay("2.5").unwrap(), 2.5);
        assert_eq!(parse_delay("0").unwrap(), 0.0);
        assert!(parse_delay("inf").is_err());
        assert!(parse_delay("-inf").is_err());
        assert!(parse_delay("NaN").is_err());
        assert!(parse_delay("-1").is_err());
        assert!(parse_delay("1e20").is_err());
        assert!(parse_delay("86401").is_err());
        assert!(parse_delay("86400").is_ok());
        assert!(parse_delay("abc").is_err());
    }

    #[test]
    fn workflow_tokens_parse_into_a_normalised_plan() {
        let tokens: Vec<String> = ["save", "copy-link", "notify", "bogus"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let actions = crate::automation::WorkflowAction::parse_all(&tokens);
        let plan = crate::automation::plan(&actions);
        assert_eq!(plan[0], crate::automation::WorkflowAction::Save);
        assert!(plan.contains(&crate::automation::WorkflowAction::Upload));
        assert_eq!(
            plan.last(),
            Some(&crate::automation::WorkflowAction::Notify)
        );
    }
}
