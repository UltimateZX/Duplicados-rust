//! duplicados-rust v0.2.0
//!
//! Detects candidate duplicate files by normalized file name.
//! Version 0.2.0 has no external dependencies: directory traversal, JSON and
//! HTML output, and timing are implemented with the standard library.
//! Grouping rules are the same as v0.1.0 (see `normalized_name`).

use std::collections::HashMap;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{self, Command};
use std::time::{Duration, Instant};

const VERSION: &str = "0.2.5";
const COPY_SUFFIXES: [&str; 2] = [" - copia", " copy"];

#[derive(Debug, Clone, PartialEq)]
struct FileInfo {
    path: String,
    size_bytes: u64,
}

#[derive(Debug)]
struct DuplicateGroup {
    normalized_name: String,
    files: Vec<FileInfo>,
}

#[derive(Debug, Default)]
struct RawScan {
    scanned_files: usize,
    entries_visited: usize,
    groups: HashMap<String, Vec<FileInfo>>,
}

#[derive(Debug)]
struct ScanReport {
    scanned_files: usize,
    entries_visited: usize,
    duplicate_groups: usize,
    duplicate_files: usize,
    groups: Vec<DuplicateGroup>,
}

#[derive(Debug, Default)]
struct Options {
    preview: bool,
    json_path: Option<PathBuf>,
    html_path: Option<PathBuf>,
    open_html: bool,
    roots: Vec<PathBuf>,
}

fn is_ds_store(name: &OsStr) -> bool {
    name.to_string_lossy().to_lowercase() == ".ds_store"
}

/// Treat common copy suffixes such as " (1)" and " - copia" as name variants.
/// Groups by file name only; it does not prove equal file contents.
fn normalized_name(file_name: &Path) -> String {
    let stem = file_name
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    let ext = file_name
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    let stem = strip_copy_suffix(&stem);
    if ext.is_empty() {
        stem
    } else {
        format!("{stem}.{ext}")
    }
}

fn strip_copy_suffix(stem: &str) -> String {
    let mut base = stem.to_string();
    if let Some(open) = base.rfind(" (") {
        let tail = &base[open + 2..];
        if tail
            .strip_suffix(')')
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        {
            base.truncate(open);
        }
    }
    for suffix in COPY_SUFFIXES {
        if base.ends_with(suffix) {
            base.truncate(base.len() - suffix.len());
            break;
        }
    }
    base.trim().to_string()
}

/// Iterative traversal (explicit stack). Symbolic links are not followed:
/// `DirEntry::file_type` does not follow them, so links are neither counted
/// as files nor descended into. On Windows, `DirEntry::metadata` reuses the
/// data returned by the directory listing, so no extra system call per file.
fn scan(roots: &[PathBuf]) -> RawScan {
    let mut out = RawScan::default();
    for root in roots {
        if !root.exists() {
            eprintln!("Aviso: no existe y se omite: {}", root.display());
            continue;
        }
        if !root.is_dir() {
            eprintln!("Aviso: no es una carpeta y se omite: {}", root.display());
            continue;
        }
        let mut stack: Vec<PathBuf> = vec![root.clone()];
        while let Some(dir) = stack.pop() {
            let entries = match fs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(error) => {
                    eprintln!("Aviso: no se pudo leer una ruta: {}: {error}", dir.display());
                    continue;
                }
            };
            for entry in entries {
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(error) => {
                        eprintln!("Aviso: no se pudo leer una ruta: {error}");
                        continue;
                    }
                };
                let name = entry.file_name();
                if is_ds_store(&name) {
                    continue;
                }
                out.entries_visited += 1;
                let file_type = match entry.file_type() {
                    Ok(file_type) => file_type,
                    Err(error) => {
                        eprintln!("Aviso: no se pudo consultar {}: {error}", entry.path().display());
                        continue;
                    }
                };
                if file_type.is_dir() {
                    stack.push(entry.path());
                } else if file_type.is_file() {
                    let path = entry.path();
                    let size_bytes = match entry.metadata() {
                        Ok(metadata) => metadata.len(),
                        Err(error) => {
                            eprintln!("Aviso: no se pudo consultar {}: {error}", path.display());
                            continue;
                        }
                    };
                    out.scanned_files += 1;
                    out.groups
                        .entry(normalized_name(Path::new(&name)))
                        .or_default()
                        .push(FileInfo {
                            path: path.to_string_lossy().into_owned(),
                            size_bytes,
                        });
                }
            }
        }
    }
    out
}

/// Keeps groups with more than one file, sorted by key, files sorted by path.
fn build_report(raw: RawScan) -> ScanReport {
    let mut groups: Vec<DuplicateGroup> = raw
        .groups
        .into_iter()
        .filter(|(_, files)| files.len() > 1)
        .map(|(normalized_name, mut files)| {
            files.sort_by(|a, b| a.path.cmp(&b.path));
            DuplicateGroup { normalized_name, files }
        })
        .collect();
    groups.sort_by(|a, b| a.normalized_name.cmp(&b.normalized_name));
    let duplicate_files = groups.iter().map(|g| g.files.len()).sum();
    ScanReport {
        scanned_files: raw.scanned_files,
        entries_visited: raw.entries_visited,
        duplicate_groups: groups.len(),
        duplicate_files,
        groups,
    }
}

fn json_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Same keys as v0.1.0, so reports from both versions can be compared.
fn to_json(report: &ScanReport) -> String {
    let mut s = String::new();
    s.push_str("{\n");
    s.push_str(&format!("  \"scanned_files\": {},\n", report.scanned_files));
    s.push_str(&format!("  \"duplicate_groups\": {},\n", report.duplicate_groups));
    s.push_str(&format!("  \"duplicate_files\": {},\n", report.duplicate_files));
    s.push_str("  \"groups\": [");
    for (i, group) in report.groups.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str("\n    {\n      \"normalized_name\": ");
        s.push_str(&json_escape(&group.normalized_name));
        s.push_str(",\n      \"files\": [");
        for (j, file) in group.files.iter().enumerate() {
            if j > 0 {
                s.push(',');
            }
            s.push_str("\n        {\n          \"path\": ");
            s.push_str(&json_escape(&file.path));
            s.push_str(&format!(",\n          \"size_bytes\": {}\n        }}", file.size_bytes));
        }
        s.push_str("\n      ]\n    }");
    }
    if !report.groups.is_empty() {
        s.push_str("\n  ");
    }
    s.push_str("]\n}\n");
    s
}

fn html_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

fn format_duration(d: Duration) -> String {
    let micros = d.as_micros();
    if micros < 1_000 {
        format!("{micros} µs")
    } else if micros < 1_000_000 {
        format!("{:.2} ms", micros as f64 / 1_000.0)
    } else {
        format!("{:.3} s", micros as f64 / 1_000_000.0)
    }
}

/// Self-contained interface: summary with timings, a search box and
/// expandable groups. It needs no server and no external resources.
fn to_html(report: &ScanReport, roots: &[PathBuf], timing: &Timing) -> String {
    let roots_text: Vec<String> = roots.iter().map(|r| html_escape(&r.display().to_string())).collect();
    let per_entry_us = if report.entries_visited > 0 {
        timing.total.as_secs_f64() * 1e6 / report.entries_visited as f64
    } else {
        0.0
    };
    let mut h = String::new();
    h.push_str(concat!(
        "<!doctype html><html lang=\"es\"><head><meta charset=\"utf-8\">",
        "<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">",
        "<title>duplicados-rust: reporte</title><style>",
        ":root{color-scheme:light dark;--fg:#e8edf3;--mut:#91a0b1;--bg:#0b1118;--panel:#111a24;--line:#263442;--accent:#77e0bd;--blue:#81aaff;--warn:#f4c978}",
        "*{box-sizing:border-box}body{font-family:Inter,ui-sans-serif,system-ui,-apple-system,Segoe UI,sans-serif;margin:0;background:radial-gradient(ellipse at 12% -8%,#1b3a3b 0,transparent 34%),var(--bg);color:var(--fg)}",
        "main{max-width:1160px;margin:0 auto;padding:44px 28px 72px}.top{display:flex;justify-content:space-between;align-items:center;gap:16px;margin-bottom:42px}",
        ".brand{font-size:.82rem;letter-spacing:.13em;text-transform:uppercase;color:var(--accent);font-weight:750}.pill{border:1px solid var(--line);border-radius:99px;padding:7px 11px;color:var(--mut);font-size:.75rem}",
        "h1{font-size:clamp(2rem,5vw,3.4rem);letter-spacing:-.055em;line-height:1.04;margin:0 0 12px}.sub{color:var(--mut);font-size:.92rem;line-height:1.7;margin-bottom:25px;overflow-wrap:anywhere}",
        ".intro{max-width:780px;margin-bottom:32px}.eyebrow{font-size:.72rem;letter-spacing:.16em;text-transform:uppercase;color:var(--accent);font-weight:700;margin:0 0 14px}",
        ".cards{display:grid;grid-template-columns:repeat(4,minmax(0,1fr));gap:12px;margin-bottom:18px}.card{background:linear-gradient(145deg,#14202a,#101720);border:1px solid var(--line);border-radius:15px;padding:18px;min-height:112px}",
        ".card b{display:block;font-size:clamp(1.25rem,2.3vw,1.8rem);letter-spacing:-.04em;margin:0 0 7px}.card span{color:var(--mut);font-size:.78rem}.card.time{border-color:#397763;background:linear-gradient(145deg,#14312d,#101b21)}.card.time b{color:var(--accent)}",
        ".note{background:#17222b;border:1px solid var(--line);border-left:3px solid var(--warn);border-radius:10px;color:#c2ccd6;font-size:.84rem;line-height:1.65;padding:13px 16px;margin:0 0 36px}.section-head{display:flex;justify-content:space-between;align-items:end;gap:16px;margin:0 0 15px}.section-head h2{font-size:1.12rem;letter-spacing:-.02em;margin:0}.section-head span{font-size:.78rem;color:var(--mut)}",
        ".toolbar{display:flex;gap:12px;align-items:center;margin-bottom:14px}.toolbar input{flex:1;min-width:0;padding:12px 14px;border-radius:10px;border:1px solid var(--line);background:#101821;color:var(--fg);font-size:.9rem;outline:none}.toolbar input:focus{border-color:var(--accent);box-shadow:0 0 0 3px #77e0bd24}",
        "details{background:var(--panel);border:1px solid var(--line);border-radius:12px;margin-bottom:9px;padding:0;overflow:hidden}summary{cursor:pointer;font-weight:620;list-style:none;padding:16px 18px;display:flex;align-items:center;gap:12px}summary::-webkit-details-marker{display:none}summary:before{content:'+';color:var(--accent);font:1.25rem ui-monospace,monospace}details[open]>summary:before{content:'−'}summary small{color:var(--mut);font-weight:400;margin-left:auto;font-size:.78rem}",
        "ul{list-style:none;margin:0;padding:4px 18px 14px 48px;font-family:ui-monospace,SFMono-Regular,Consolas,monospace;font-size:.79rem;word-break:break-all}li{padding:9px 0;border-top:1px solid #202c37;line-height:1.55}.size{color:var(--mut);white-space:nowrap}.empty{padding:28px;border:1px dashed var(--line);border-radius:12px;color:var(--mut)}.foot{color:var(--mut);font-size:.75rem;margin-top:30px}",
        "@media(max-width:760px){main{padding:28px 17px 48px}.cards{grid-template-columns:repeat(2,minmax(0,1fr))}.top{margin-bottom:32px}.section-head{align-items:start;flex-direction:column;gap:5px}}@media(max-width:420px){.cards{grid-template-columns:1fr 1fr;gap:8px}.card{padding:14px;min-height:96px}summary{padding:14px}.size{display:block}ul{padding-left:20px}}",
        "</style></head><body><main>"
    ));
    h.push_str("<header class=\"top\"><div class=\"brand\">duplicados-rust</div><span class=\"pill\">REPORTE DE ESCANEO</span></header>");
    h.push_str("<section class=\"intro\"><p class=\"eyebrow\">Análisis local · Rust</p><h1>Resumen del escaneo</h1>");
    h.push_str(&format!(
        "<div class=\"sub\">Carpetas objetivo<br>{}</div></section>",
        roots_text.join("<br>")
    ));
    h.push_str("<section class=\"cards\" aria-label=\"Resumen de resultados\">");
    let cards = [
        (report.scanned_files.to_string(), "archivos examinados"),
        (report.entries_visited.to_string(), "entradas recorridas"),
        (report.duplicate_groups.to_string(), "grupos candidatos"),
        (report.duplicate_files.to_string(), "archivos en grupos"),
        (format_duration(timing.total), "tiempo total"),
        (format!("{per_entry_us:.1} µs"), "tiempo por entrada"),
    ];
    for (value, label) in cards {
        let class = if label == "tiempo total" { "card time" } else { "card" };
        h.push_str(&format!("<div class=\"{class}\"><b>{value}</b><span>{label}</span></div>"));
    }
    h.push_str("</section>");
    h.push_str(&format!(
        "<p class=\"note\"><strong>Cómo interpretar el resultado:</strong> los grupos se detectan por coincidencia de nombre normalizado; no son una prueba de que el contenido sea idéntico. No se abre ni se compara el contenido de los archivos. Recorrido y agrupación: {} · Preparación del reporte: {}.</p>",
        format_duration(timing.scan),
        format_duration(timing.report)
    ));
    h.push_str(&format!(
        "<div class=\"section-head\"><h2>Grupos candidatos</h2><span>{} grupos · ordenados por nombre</span></div>",
        report.duplicate_groups
    ));
    if report.groups.is_empty() {
        h.push_str("<p class=\"empty\">No se encontraron grupos con nombres coincidentes en las carpetas analizadas.</p>");
    } else {
        h.push_str("<div class=\"toolbar\"><input id=\"q\" type=\"search\" placeholder=\"Filtrar por nombre normalizado o ruta\" aria-label=\"Filtrar grupos por nombre o ruta\"></div>");
        h.push_str("<div id=\"groups\">");
        for group in &report.groups {
            h.push_str(&format!(
                "<details class=\"g\"><summary>{}<small>{} archivos</small></summary><ul>",
                html_escape(&group.normalized_name),
                group.files.len()
            ));
            for file in &group.files {
                h.push_str(&format!(
                    "<li>{} <span class=\"size\">({} bytes)</span></li>",
                    html_escape(&file.path),
                    file.size_bytes
                ));
            }
            h.push_str("</ul></details>");
        }
        h.push_str("</div>");
        h.push_str(concat!(
            "<script>",
            "const q=document.getElementById('q');",
            "q.addEventListener('input',()=>{const t=q.value.toLowerCase();",
            "document.querySelectorAll('#groups details.g').forEach(d=>{",
            "d.style.display=d.textContent.toLowerCase().includes(t)?'':'none';});});",
            "</script>"
        ));
    }
    h.push_str("</main></body></html>\n");
    h
}

#[derive(Debug, Default, Clone, Copy)]
struct Timing {
    scan: Duration,
    report: Duration,
    total: Duration,
}

fn print_report(report: &ScanReport, preview: bool, timing: &Timing) -> io::Result<()> {
    let stdout = io::stdout();
    let mut out = BufWriter::new(stdout.lock());
    writeln!(out, "\nArchivos examinados: {}", report.scanned_files)?;
    writeln!(out, "Grupos candidatos: {}", report.duplicate_groups)?;
    writeln!(out, "Archivos en grupos: {}", report.duplicate_files)?;
    writeln!(out, "Entradas recorridas: {}", report.entries_visited)?;
    writeln!(out, "Tiempo de recorrido y agrupación: {}", format_duration(timing.scan))?;
    writeln!(out, "Tiempo de generación del reporte: {}", format_duration(timing.report))?;
    writeln!(out, "Tiempo total (recorrido, agrupación y reporte): {}", format_duration(timing.total))?;
    if report.groups.is_empty() {
        writeln!(out, "No se encontraron grupos con nombres coincidentes.")?;
        return out.flush();
    }
    writeln!(out, "\nCoincidencias por nombre (son candidatos, no igualdad de contenido):")?;
    for (index, group) in report.groups.iter().enumerate() {
        writeln!(out, "\n{}. {} — {} archivos", index + 1, group.normalized_name, group.files.len())?;
        let limit = if preview { group.files.len() } else { 3 };
        for file in group.files.iter().take(limit) {
            writeln!(out, "   {} ({} bytes)", file.path, file.size_bytes)?;
        }
        if !preview && group.files.len() > limit {
            writeln!(out, "   ... y {} más (usa --preview para verlos)", group.files.len() - limit)?;
        }
    }
    out.flush()
}

fn open_in_browser(path: &Path) {
    let target = path.display().to_string();
    let result = if cfg!(target_os = "windows") {
        Command::new("cmd").args(["/C", "start", "", &target]).status()
    } else if cfg!(target_os = "macos") {
        Command::new("open").arg(&target).status()
    } else {
        Command::new("xdg-open").arg(&target).status()
    };
    if result.is_err() {
        eprintln!("Aviso: no se pudo abrir el navegador; abra manualmente: {target}");
    }
}

fn usage() -> ! {
    eprintln!("Uso: duplicados-rust [--preview] [--json <reporte.json>] [--html <reporte.html> [--abrir]] <carpeta> [carpeta ...]");
    eprintln!("Ejemplo: duplicados-rust --preview --html reporte.html ~/Documentos ~/Descargas");
    process::exit(2);
}

fn parse_args(args: impl Iterator<Item = String>) -> Options {
    let mut opts = Options::default();
    let mut args = args;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--preview" => opts.preview = true,
            "--json" => opts.json_path = Some(PathBuf::from(args.next().unwrap_or_else(|| usage()))),
            "--html" => opts.html_path = Some(PathBuf::from(args.next().unwrap_or_else(|| usage()))),
            "--abrir" => opts.open_html = true,
            "-V" | "--version" => {
                println!("duplicados-rust {VERSION}");
                process::exit(0);
            }
            "-h" | "--help" => usage(),
            _ if arg.starts_with('-') => usage(),
            _ => opts.roots.push(PathBuf::from(arg)),
        }
    }
    if opts.roots.is_empty() || (opts.open_html && opts.html_path.is_none()) {
        usage();
    }
    opts
}

fn run(opts: &Options) -> io::Result<()> {
    let started = Instant::now();
    let raw = scan(&opts.roots);
    let scan_time = started.elapsed();
    let report = build_report(raw);
    // Total covers traversal, grouping and report building; writing files is not timed.
    let timing = Timing {
        scan: scan_time,
        report: started.elapsed() - scan_time,
        total: started.elapsed(),
    };
    if let Some(path) = &opts.json_path {
        fs::write(path, to_json(&report))?;
    }
    if let Some(path) = &opts.html_path {
        fs::write(path, to_html(&report, &opts.roots, &timing))?;
    }
    print_report(&report, opts.preview, &timing)?;
    if let Some(path) = &opts.json_path {
        println!("\nReporte JSON guardado en: {}", path.display());
    }
    if let Some(path) = &opts.html_path {
        println!("Reporte HTML guardado en: {}", path.display());
        if opts.open_html {
            open_in_browser(path);
        }
    }
    Ok(())
}

fn main() {
    let opts = parse_args(env::args().skip(1));
    if let Err(error) = run(&opts) {
        eprintln!("Error: {error}");
        process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_copy_number_and_extension_case() {
        assert_eq!(normalized_name(Path::new("foto (1).JPG")), "foto.jpg");
        assert_eq!(normalized_name(Path::new("foto.jpg")), "foto.jpg");
    }

    #[test]
    fn normalizes_spanish_copy_suffix() {
        assert_eq!(normalized_name(Path::new("Informe - copia.pdf")), "informe.pdf");
    }

    #[test]
    fn does_not_strip_arbitrary_parentheses() {
        assert_eq!(normalized_name(Path::new("tema (final).txt")), "tema (final).txt");
    }

    #[test]
    fn json_escapes_quotes_backslashes_and_controls() {
        assert_eq!(json_escape("a\"b\\c\n"), "\"a\\\"b\\\\c\\n\"");
        assert_eq!(json_escape("\u{1}"), "\"\\u0001\"");
    }

    #[test]
    fn html_escapes_markup() {
        assert_eq!(html_escape("<a href='x'>&</a>"), "&lt;a href=&#39;x&#39;&gt;&amp;&lt;/a&gt;");
    }

    #[test]
    fn report_keeps_only_groups_with_more_than_one_file() {
        let mut raw = RawScan::default();
        raw.scanned_files = 3;
        raw.groups.insert(
            "a.txt".into(),
            vec![
                FileInfo { path: "z/a.txt".into(), size_bytes: 1 },
                FileInfo { path: "b/a.txt".into(), size_bytes: 2 },
            ],
        );
        raw.groups.insert("b.txt".into(), vec![FileInfo { path: "b.txt".into(), size_bytes: 3 }]);
        let report = build_report(raw);
        assert_eq!(report.duplicate_groups, 1);
        assert_eq!(report.duplicate_files, 2);
        assert_eq!(report.groups[0].files[0].path, "b/a.txt");
    }
}
