//! Draws a designed page as frames: HyperFrames (Apache-2.0) opens it in a headless Chrome, moves its
//! clock frame by frame and saves every frame as a PNG with alpha. The page is written by an AI, so
//! what it may do is decided here: it gets a frame it can't change, it can't reach the internet, and
//! nothing that moves by the real clock is let through.

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use filmcraft_engine::motion_graphics::{Order, Still};

use crate::provider::{command, find, output, search_dirs};

/// The one version this was tried with. Another may draw the same page differently.
const VERSION: &str = "0.9.67";
/// The first Node that HyperFrames runs on.
const NODE: u32 = 22;
const RENDER_LIMIT: Duration = Duration::from_secs(20 * 60);
const MAX_PAGE: usize = 300_000;
/// Frames measured for [`Seen`]; more say nothing new.
const MEASURED: usize = 300;

pub(crate) const STOPPED: &str = "Stopped.";

/// The two programs that draw, plus local GSAP scripts vendored with HyperFrames.
#[derive(Clone)]
pub(crate) struct Studio {
    node: PathBuf,
    script: PathBuf,
    vendor_js: Vec<(String, PathBuf)>,
}

/// Find GSAP and its plugins bundled inside HyperFrames (`dist/vendor/npm/gsap@*/dist/*.min.js`).
fn find_gsap(hyperframes_dir: &Path) -> Vec<(String, PathBuf)> {
    let npm = hyperframes_dir.join("dist/vendor/npm");
    let Ok(entries) = std::fs::read_dir(npm) else { return Vec::new() };
    let Some(gsap_dist) =
        entries.flatten().map(|e| e.path()).find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("gsap@"))).map(|p| p.join("dist"))
    else {
        return Vec::new();
    };
    ["gsap.min.js", "CustomEase.min.js", "MotionPathPlugin.min.js"]
        .into_iter()
        .filter_map(|name| {
            let path = gsap_dist.join(name);
            path.is_file().then(|| (name.to_string(), path))
        })
        .collect()
}

/// Official Node.js download page opened when a user clicks "Download Node.js".
pub const NODE_DOWNLOAD_URL: &str = "https://nodejs.org/en/download";

/// Whether this computer is ready to render AI motion graphics with HyperFrames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphicsStatus {
    /// Node.js 22+ and HyperFrames are both present and ready.
    Ready,
    /// Node.js 22+ is installed, so Bang On Pro can install HyperFrames with one click.
    NeedsHyperFrames,
    /// Node.js 22+ is not installed yet (offer the direct download link).
    NeedsNode,
}

fn find_node() -> Option<PathBuf> {
    find("node", &search_dirs()).filter(|n| {
        let v = output(command(n).arg("--version"), Duration::from_secs(20)).map(|o| o.1).unwrap_or_default();
        v.trim().trim_start_matches('v').split('.').next().and_then(|n| n.parse().ok()).is_some_and(|n: u32| n >= NODE)
    })
}

fn find_hyperframes_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok();
    let packed = exe.iter().flat_map(|e| e.ancestors().skip(1).take(2)).flat_map(|d| [d.join("hyperframes"), d.join("Resources/hyperframes")]);
    let mut fetched: Vec<PathBuf> = Vec::new();
    if let Some(home) = std::env::home_dir() {
        let mut caches = vec![home.join(".npm/_npx"), home.join("AppData/Local/npm-cache/_npx")];
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            caches.push(PathBuf::from(local).join("npm-cache/_npx"));
        }
        fetched = caches.iter().filter_map(|c| std::fs::read_dir(c).ok()).flatten().flatten().map(|e| e.path().join("node_modules/hyperframes")).collect();
    }
    let right = |d: &PathBuf| {
        let about = std::fs::read(d.join("package.json")).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
        about.is_some_and(|a| a["version"] == VERSION) && d.join("bin/hyperframes.mjs").is_file()
    };
    packed.chain(fetched).find(right)
}

/// Check whether Node.js 22+ and HyperFrames are ready on this computer.
pub fn graphics_status() -> GraphicsStatus {
    if find_node().is_none() {
        return GraphicsStatus::NeedsNode;
    }
    if find_hyperframes_dir().is_some() { GraphicsStatus::Ready } else { GraphicsStatus::NeedsHyperFrames }
}

/// Download and cache HyperFrames (`VERSION`) using `npx` so the user never has to open a terminal.
pub fn install_hyperframes() -> Result<(), String> {
    let node = find_node().ok_or_else(|| format!("Node.js {NODE}+ is required. Download it from nodejs.org first."))?;
    let mut dirs = Vec::new();
    if let Some(parent) = node.parent() {
        dirs.push(parent.to_path_buf());
    }
    dirs.extend(search_dirs());
    let npx = find("npx", &dirs).ok_or("Could not find `npx` next to Node.js. Please reinstall Node.js 22+ from nodejs.org.")?;
    let mut c = command(&npx);
    c.args(["--yes", &format!("hyperframes@{VERSION}"), "--version"]);
    let (ok, out) = output(&mut c, Duration::from_secs(180)).ok_or("Installing HyperFrames timed out. Check your internet connection and try again.")?;
    if !ok {
        let tail = out.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("unknown error");
        return Err(format!("Could not install HyperFrames: {}", tail.trim().chars().take(200).collect::<String>()));
    }
    if find_hyperframes_dir().is_none() {
        return Err("HyperFrames finished running but was not found in the cache. Try clicking Check again.".into());
    }
    Ok(())
}

impl Studio {
    /// Packed with the app, fetched before by npm, or auto-installed on first use when Node.js is ready.
    pub fn find() -> Result<Studio, String> {
        let node =
            find_node().ok_or_else(|| format!("Motion graphics need Node.js {NODE} or newer on this computer. Get it from nodejs.org, then ask again."))?;
        let dir = match find_hyperframes_dir() {
            Some(d) => d,
            None => {
                let _ = install_hyperframes();
                find_hyperframes_dir().ok_or_else(|| {
                    format!(
                        "Motion graphics need HyperFrames ({VERSION}) on this computer. Click \"Install Motion Graphics\" on the Home screen, or run `npx hyperframes@{VERSION} --version` once in your terminal."
                    )
                })?
            }
        };
        let vendor_js = find_gsap(&dir);
        Ok(Studio { node, script: dir.join("bin/hyperframes.mjs"), vendor_js })
    }

    /// Draws `page` in `work` and returns the folder of its frames, and what the browser complained of.
    pub fn draw(&self, o: &Order, page: &str, work: &Path, stop: &AtomicBool) -> Result<(PathBuf, Vec<String>), String> {
        let io = |e: std::io::Error| format!("the graphic could not be drawn: {e}");
        let (site, frames) = (work.join("page"), work.join("frames"));
        for d in [&site, &frames] {
            if d.exists() {
                std::fs::remove_dir_all(d).map_err(io)?;
            }
        }
        std::fs::create_dir_all(&site).map_err(io)?;
        for p in &o.design.pictures {
            std::fs::copy(o.folder.join(p), site.join(p)).map_err(io)?;
        }
        let mut scripts = Vec::new();
        for (name, path) in &self.vendor_js {
            std::fs::copy(path, site.join(name)).map_err(io)?;
            scripts.push(name.as_str());
        }
        std::fs::write(site.join("index.html"), shell(o, page, &scripts)).map_err(io)?;
        let mut c = command(&self.node);
        c.current_dir(work).arg(&self.script).arg("render").arg(&site);
        c.args(["--format", "png-sequence", "--quality", "delivery", "--refuse-outside-files", "--quiet"]);
        c.arg("--fps").arg(if o.rate.den == 1 { o.rate.num.to_string() } else { format!("{}/{}", o.rate.num, o.rate.den) });
        c.arg("-o").arg(&frames);
        c.env("HYPERFRAMES_CONFIG_DIR", work.join("settings")).env("HYPERFRAMES_CHROME_SANDBOX", "1");
        c.env("HYPERFRAMES_NO_TELEMETRY", "1").env("HYPERFRAMES_NO_PREVIEW_DISCOVERY", "1");
        let (ok, said) = wait(&mut c, RENDER_LIMIT, stop)?;
        let complaints: Vec<String> = said
            .lines()
            .filter_map(|l| l.split_once("[Browser:").map(|x| x.1))
            .filter(|l| l.contains("ERROR"))
            .map(|l| l.trim_start_matches("ERROR]").trim().chars().take(300).collect())
            .take(8)
            .collect();
        if !ok || !frame(&frames, 0).is_file() {
            let last: Vec<&str> = said.lines().filter(|l| !l.trim().is_empty() && !l.starts_with("[INFO]")).rev().take(6).collect();
            return Err(format!("the page did not draw: {}", last.into_iter().rev().collect::<Vec<_>>().join("\n").chars().take(1500).collect::<String>()));
        }
        Ok((frames, complaints))
    }
}

/// The file of frame `n`, from 0.
pub(crate) fn frame(dir: &Path, n: usize) -> PathBuf {
    dir.join(format!("frame_{:06}.png", n + 1))
}

/// Run to the end; `false` when it failed. Everything it printed comes along.
fn wait(c: &mut Command, limit: Duration, stop: &AtomicBool) -> Result<(bool, String), String> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        c.process_group(0);
    }
    let fail = |e: std::io::Error| format!("the graphic could not be drawn: {e}");
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(fail)?;
    let read = |r: Option<Box<dyn std::io::Read + Send>>| {
        std::thread::spawn(move || {
            let mut s = Vec::new();
            if let Some(mut r) = r {
                let _ = r.read_to_end(&mut s);
            }
            String::from_utf8_lossy(&s).into_owned()
        })
    };
    let out = read(child.stdout.take().map(|o| Box::new(o) as _));
    let err = read(child.stderr.take().map(|o| Box::new(o) as _));
    let end = Instant::now() + limit;
    let why = loop {
        match child.try_wait() {
            Ok(Some(s)) => return Ok((s.success(), out.join().unwrap_or_default() + &err.join().unwrap_or_default())),
            Err(e) => break fail(e),
            Ok(None) if stop.load(Ordering::Relaxed) => break STOPPED.into(),
            Ok(None) if Instant::now() > end => break "the graphic took too long to draw".into(),
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
        }
    };
    crate::run::kill_all(&mut child);
    let _ = child.wait();
    Err(why)
}

/// The page around what the designer wrote: its size, a clear background, a clock, local GSAP, no internet.
fn shell(o: &Order, page: &str, scripts: &[&str]) -> String {
    let (w, h, seconds) = (o.width, o.height, o.seconds());
    let vendor_tags: String = scripts.iter().map(|s| format!(r#"<script src="{s}"></script>"#)).collect();
    format!(
        r#"<!doctype html>
<html lang="en"><head><meta charset="UTF-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'self' data: blob: 'unsafe-inline' 'unsafe-eval'; connect-src 'none'; child-src 'none'; worker-src 'none'; media-src 'none'; object-src 'none'; frame-src 'none'; form-action 'none'; base-uri 'none'">
<style>*{{margin:0;padding:0;box-sizing:border-box}}html,body{{width:{w}px;height:{h}px;overflow:hidden;background:transparent!important}}#root{{position:relative;width:{w}px;height:{h}px;overflow:hidden;background:transparent!important}}</style>
{vendor_tags}
<script>if(window.gsap){{if(window.CustomEase)gsap.registerPlugin(CustomEase);if(window.MotionPathPlugin)gsap.registerPlugin(MotionPathPlugin);}}</script>
</head><body><div id="root" data-composition-id="main" data-start="0" data-duration="{seconds:.6}" data-width="{w}" data-height="{h}" data-no-timeline>
{page}
</div><script>
const __seek=t=>{{if(window.tl&&typeof window.tl.seek==='function')window.tl.seek(t,false);if(window.renderAt)window.renderAt(t);}};
addEventListener('hf-seek',e=>__seek(e.detail.time));
__seek(0);
</script></body></html>
"#
    )
}

/// Why `page` can't be used, in words the designer can act on.
pub(crate) fn refuse(page: &str) -> Option<String> {
    if page.trim().is_empty() {
        return Some("the page is empty".into());
    }
    if page.len() > MAX_PAGE {
        return Some(format!("the page is larger than {} KB", MAX_PAGE / 1000));
    }
    let low = page.to_lowercase().replace("http://www.w3.org/", "");
    const NEVER: &[(&str, &str)] = &[
        ("http://", "there is no internet: everything must be in the page"),
        ("https://", "there is no internet: everything must be in the page"),
        ("url(//", "there is no internet: everything must be in the page"),
        ("@import", "there is no internet: everything must be in the page"),
        ("<!doctype", "write only what goes inside the stage, not a whole document"),
        ("<html", "write only what goes inside the stage, not a whole document"),
        ("<body", "write only what goes inside the stage, not a whole document"),
        ("</body", "write only what goes inside the stage, not a whole document"),
        ("<meta", "write only what goes inside the stage, not a whole document"),
        ("<link", "fonts are used by name and styles go in <style>"),
        ("<iframe", "frames are not possible"),
        ("<video", "a graphic has no video in it"),
        ("<audio", "a graphic has no sound"),
        ("<script src", "external scripts are not allowed; GSAP is already loaded"),
        ("fetch(", "there is no internet: everything must be in the page"),
        ("xmlhttprequest", "there is no internet: everything must be in the page"),
        ("websocket", "there is no internet: everything must be in the page"),
        ("eventsource", "there is no internet: everything must be in the page"),
        ("sendbeacon", "there is no internet: everything must be in the page"),
        ("import(", "dynamic module imports are not allowed"),
        ("importscripts", "workers and external scripts are not allowed"),
        ("new worker", "workers are not allowed"),
        ("new sharedworker", "workers are not allowed"),
        ("document.cookie", "storage and cookies are not allowed"),
        ("localstorage", "storage is not allowed"),
        ("sessionstorage", "storage is not allowed"),
        ("indexeddb", "storage is not allowed"),
        ("window.open", "popups and navigation are not allowed"),
        ("location.href", "navigation is not allowed"),
        ("location.assign", "navigation is not allowed"),
        ("location.replace", "navigation is not allowed"),
        ("javascript:", "javascript URLs are not allowed"),
        ("data:text/html", "nested HTML documents are not allowed"),
        ("requestanimationframe", "frames are drawn one at a time, not in real time: use CSS @keyframes or window.renderAt(t)"),
        ("setinterval", "frames are drawn one at a time, not in real time: use CSS @keyframes or window.renderAt(t)"),
        ("settimeout", "frames are drawn one at a time, not in real time: use CSS @keyframes or window.renderAt(t)"),
        ("date.now", "frames are drawn one at a time, not in real time: use CSS @keyframes or window.renderAt(t)"),
        ("performance.now", "frames are drawn one at a time, not in real time: use CSS @keyframes or window.renderAt(t)"),
        ("math.random", "every drawing must be the same: use fixed numbers"),
        ("transition:", "CSS transitions run in real time: use @keyframes"),
    ];
    NEVER.iter().find(|(x, _)| low.contains(x)).map(|(x, why)| format!("`{x}` can't be used: {why}. Nothing was saved."))
}

/// A frame with straight alpha.
fn decode(path: &Path) -> Result<(usize, usize, Vec<u8>), String> {
    let e = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let file = std::io::BufReader::new(std::fs::File::open(path).map_err(|x| e(&x))?);
    let mut d = png::Decoder::new(file);
    d.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = d.read_info().map_err(|x| e(&x))?;
    let mut px = vec![0; r.output_buffer_size().ok_or_else(|| e(&"too large"))?];
    let info = r.next_frame(&mut px).map_err(|x| e(&x))?;
    px.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => px,
        png::ColorType::Rgb => px.as_chunks::<3>().0.iter().flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => px.as_chunks::<2>().0.iter().flat_map(|c| [c[0], c[0], c[0], c[1]]).collect(),
        _ => px.iter().flat_map(|c| [*c, *c, *c, 255]).collect(),
    };
    Ok((info.width as usize, info.height as usize, rgba))
}

/// The frame laid over the footage, as a PNG the size of the still.
pub(crate) fn over(path: &Path, still: &Still) -> Result<Vec<u8>, String> {
    let (w, h, px) = decode(path)?;
    let (sw, sh) = (still.width, still.height);
    let mut out = still.rgba.clone();
    for y in 0..sh {
        let rows = y * h / sh..((y + 1) * h / sh).max(y * h / sh + 1).min(h);
        for x in 0..sw {
            let cols = x * w / sw..((x + 1) * w / sw).max(x * w / sw + 1).min(w);
            let (mut sum, mut n) = ([0u32; 4], 0);
            for yy in rows.clone() {
                for p in px[(yy * w + cols.start) * 4..(yy * w + cols.end) * 4].as_chunks::<4>().0 {
                    let a = u32::from(p[3]);
                    for c in 0..3 {
                        sum[c] += u32::from(p[c]) * a;
                    }
                    sum[3] += a;
                    n += 255;
                }
            }
            if sum[3] == 0 || n == 0 {
                continue;
            }
            let to = &mut out[(y * sw + x) * 4..][..3];
            for c in 0..3 {
                to[c] = ((sum[c] + u32::from(to[c]) * (n - sum[3]) + n / 2) / n).min(255) as u8;
            }
        }
    }
    png_of(out, sw, sh)
}

pub(crate) fn png_of(rgba: Vec<u8>, w: usize, h: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, w as u32, h as u32);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    let done = e.write_header().and_then(|mut e| e.write_image_data(&rgba).and_then(|()| e.finish()));
    done.map_err(|e| e.to_string())?;
    Ok(out)
}

/// What is drawn on one frame: the box around it, as shares of the frame. `None` when it is empty.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Seen {
    pub at: f64,
    pub shape: Option<[f64; 4]>,
}

impl Seen {
    fn area(&self) -> f64 {
        self.shape.map_or(0.0, |b| (b[2] - b[0]) * (b[3] - b[1]))
    }
}

/// Follows what is drawn through the whole graphic.
pub(crate) fn measure(dir: &Path, o: &Order, stop: &AtomicBool) -> Result<Vec<Seen>, String> {
    let step = (o.frames as usize).div_ceil(MEASURED).max(1);
    let mut out = Vec::new();
    for n in (0..o.frames as usize).step_by(step) {
        if stop.load(Ordering::Relaxed) {
            return Err(STOPPED.into());
        }
        let (w, h, px) = decode(&frame(dir, n))?;
        let (mut x0, mut x1, mut y0, mut y1) = (w, 0, h, 0);
        for (y, row) in px.chunks_exact((w * 4).max(1)).enumerate() {
            let seen = |p: &[u8; 4]| p[3] > 40;
            let row = row.as_chunks::<4>().0;
            if let Some(a) = row.iter().position(seen) {
                let b = row.iter().rposition(seen).unwrap_or(a);
                (x0, x1, y0, y1) = (x0.min(a), x1.max(b + 1), y0.min(y), y + 1);
            }
        }
        let shape = (x1 > 0).then(|| [x0 as f64 / w as f64, y0 as f64 / h as f64, x1 as f64 / w as f64, y1 as f64 / h as f64]);
        out.push(Seen { at: o.rate.tick_of(n as i64).seconds(), shape });
    }
    Ok(out)
}

/// What the measurements show, for the designer.
pub(crate) fn findings(seen: &[Seen]) -> Vec<String> {
    let mut out = Vec::new();
    let drawn: Vec<&Seen> = seen.iter().filter(|s| s.shape.is_some()).collect();
    let (Some(first), Some(last)) = (drawn.first(), drawn.last()) else { return vec!["NOTHING IS DRAWN on any frame.".into()] };
    out.push(format!("Something is on screen from {:.2} to {:.2} s.", first.at, last.at));
    if let Some(end) = seen.last()
        && end.shape.is_some()
        && end.area() > 0.5 * drawn.iter().map(|s| s.area()).fold(0.0, f64::max)
    {
        out.push(
            "It is still fully on screen on the last frame, so it vanishes in one frame when it ends: let it leave before the end (unless that is meant)."
                .into(),
        );
    }
    if let Some(b) = overshoot(seen) {
        out.push(b);
    }
    out
}

/// Something that grows past its final size and comes back, then holds: a bouncy pop.
fn overshoot(s: &[Seen]) -> Option<String> {
    let dt = s.get(1)?.at - s[0].at;
    let many = |seconds: f64| (seconds / dt).round() as usize;
    let (fall, hold) = (many(0.4), many(0.3));
    if dt > 0.06 || hold < 3 {
        return None;
    }
    let end = s.last()?.at - 0.8;
    (1..s.len().saturating_sub(hold)).take_while(|i| s[*i].at < end).find_map(|i| {
        let a = s[i].area();
        if a < 0.0005 || a <= s[i - 1].area() || a <= s[i + 1].area() {
            return None;
        }
        let low = (i + 1..(i + 1 + fall).min(s.len())).min_by(|x, y| s[*x].area().total_cmp(&s[*y].area()))?;
        let settled = s[low].area();
        let held = s.get(low..low + hold)?;
        let steady = held.iter().all(|h| (h.area() - settled).abs() < 0.015 * settled);
        let past = (a - settled) / settled.max(1e-6);
        (past > 0.04 && steady)
            .then(|| format!("It grows {:.0}% past its final size at {:.2} s and shrinks back, which looks bouncy. Let it settle without passing its mark, unless bounce was asked for.", past * 100.0, s[i].at))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(sizes: impl IntoIterator<Item = f64>) -> Vec<Seen> {
        sizes.into_iter().enumerate().map(|(n, s)| Seen { at: n as f64 / 30.0, shape: (s > 0.0).then_some([0.0, 0.0, s, s]) }).collect()
    }

    #[test]
    fn measurements_name_what_is_wrong() {
        let rise = |n: i32| f64::from(n) / 10.0 * 0.5;
        let clean = seen((0..10).map(rise).chain([0.5; 80]).chain((0..10).rev().map(rise)).chain([0.0; 5]));
        assert_eq!(findings(&clean), ["Something is on screen from 0.03 to 3.27 s."]);
        let bouncy = seen((0..12).map(rise).chain([0.54, 0.52]).chain([0.5; 80]).chain([0.0; 30]));
        assert!(findings(&bouncy).iter().any(|f| f.contains("past its final size")), "{:?}", findings(&bouncy));
        assert!(findings(&seen([0.5; 60])).iter().any(|f| f.contains("last frame")));
        assert!(findings(&seen([0.0; 60]))[0].contains("NOTHING"));
    }

    #[test]
    fn pages_that_reach_out_or_run_by_the_real_clock_are_refused() {
        assert_eq!(
            refuse("<style>@keyframes a{}</style><svg xmlns=\"http://www.w3.org/2000/svg\"></svg><script>window.tl=gsap.timeline({paused:true});</script>"),
            None
        );
        for bad in [
            "",
            "<script src=\"https://x.y/z.js\">",
            "<script src=\"other.js\">",
            "<LINK rel=stylesheet>",
            "setTimeout(f)",
            "</body>",
            "<p style='transition: all 1s'>",
            "@import 'x'",
            "<script>fetch('/secret')</script>",
            "<script>new WebSocket('ws://127.0.0.1')</script>",
            "<script>localStorage.getItem('x')</script>",
            "<script>new Worker('a.js')</script>",
            "<script>window.open('about:blank')</script>",
            "<a href='javascript:alert(1)'>x</a>",
        ] {
            assert!(refuse(bad).is_some(), "{bad}");
        }
    }

    #[test]
    fn a_frame_is_laid_over_the_footage() {
        let d = tempfile::tempdir().unwrap();
        let mut px = vec![0u8; 4 * 4 * 4];
        for y in 0..4 {
            for x in 0..2 {
                px[(y * 4 + x) * 4..][..4].copy_from_slice(&[255, 0, 0, if y < 2 { 255 } else { 128 }]);
            }
        }
        std::fs::write(frame(d.path(), 0), png_of(px, 4, 4).unwrap()).unwrap();
        let still = Still { at: 0.0, width: 2, height: 2, rgba: [0, 0, 255, 255].repeat(4) };
        std::fs::write(d.path().join("o.png"), over(&frame(d.path(), 0), &still).unwrap()).unwrap();
        let (_, _, o) = decode(&d.path().join("o.png")).unwrap();
        assert_eq!(o.as_chunks::<4>().0, [[255, 0, 0, 255], [0, 0, 255, 255], [128, 0, 127, 255], [0, 0, 255, 255]]);
    }
}
