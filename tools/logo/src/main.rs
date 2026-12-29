//! Erzeugt aus den SVG-Entwürfen PNGs, .ico-Dateien und die HTML-Vorschau.
//! Aufruf im Projektordner: `cargo run -p logo`
use resvg::{tiny_skia, usvg};
use std::{error::Error, fs};

const ACCENT: &str = "#c8ff2d";
const SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];
const LOGOS: [(&str, &str, &str); 3] = [
    ("klinge", "Klinge", "Ein K aus drei Schnitten. Klare Kanten, am besten lesbar bei 16 px."),
    ("visier", "Visier", "Helmmaske mit schrägen Augen. Wirkt wie das Abzeichen eines Teams."),
    ("kern", "Kern", "Gespaltener Reaktor mit Blitz. Technischer, bei 16 px etwas dichter."),
];
const DEFAULT: &str = "klinge";

/// Dunkle, abgeschrägte Kachel mit dem Zeichen. Kleine Größen bekommen weniger Rand.
fn tile(svg: &str, size: u32) -> String {
    let inner = svg.replace("currentColor", ACCENT);
    let body = &inner[inner.find('>').map_or(0, |i| i + 1)..inner.rfind("</svg>").unwrap_or(inner.len())];
    let (scale, off) = if size <= 24 { (0.80, 6.4) } else { (0.66, 10.9) };
    let edge = if size >= 48 { r##"<path d="M12.500 1.500h50v38l-11 23h-50v-50z" fill="none" stroke="#2b3442"/>"## } else { "" };
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><path d="M12 1h51v39L52 63H1V12z" fill="#10141c"/>{edge}<g fill="{ACCENT}" transform="translate({off} {off}) scale({scale})">{body}</g></svg>"##
    )
}

fn render(svg: &str, size: u32) -> Result<tiny_skia::Pixmap, Box<dyn Error>> {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default(), &usvg::Resolvers::default())?;
    let mut px = tiny_skia::Pixmap::new(size, size).ok_or("Größe")?;
    let s = size as f32 / 64.0;
    resvg::render(&tree, tiny_skia::Transform::from_scale(s, s), &mut px.as_mut());
    Ok(px)
}

fn main() -> Result<(), Box<dyn Error>> {
    fs::create_dir_all("assets/png")?;
    let mut cards = String::new();
    for (id, name, text) in LOGOS {
        let svg = fs::read_to_string(format!("assets/logo/{id}.svg"))?;
        let mut dir = ico::IconDir::new(ico::ResourceType::Icon);
        let mut row = String::new();
        for s in SIZES {
            let px = render(&tile(&svg, s), s)?;
            fs::write(format!("assets/png/{id}-{s}.png"), px.encode_png()?)?;
            // .ico erwartet Farbwerte ohne vormultipliziertes Alpha.
            let raw: Vec<u8> = px
                .pixels()
                .iter()
                .flat_map(|p| {
                    let c = p.demultiply();
                    [c.red(), c.green(), c.blue(), c.alpha()]
                })
                .collect();
            dir.add_entry(ico::IconDirEntry::encode(&ico::IconImage::from_rgba_data(s, s, raw))?);
            if s <= 64 {
                row += &format!(r#"<figure><img src="../assets/png/{id}-{s}.png" width="{s}" height="{s}" alt=""><figcaption>{s}</figcaption></figure>"#);
            }
        }
        dir.write(fs::File::create(format!("assets/png/{id}.ico"))?)?;
        if id == DEFAULT {
            fs::copy(format!("assets/png/{id}.ico"), "assets/kryvox.ico")?;
        }
        let colors: String =
            [ACCENT, "#ff5a36", "#46d9ff", "#f4f6fa"].iter().map(|c| format!(r#"<span style="color:{c}">{svg}</span>"#)).collect();
        let tag = if id == DEFAULT { " <b>Standard</b>" } else { "" };
        cards += &format!(
            r#"<section><img class="big" src="../assets/png/{id}-256.png" width="224" height="224" alt="{name}"><h2>{name}{tag}</h2><p>{text}</p><div class="row">{row}</div><div class="row c">{colors}</div></section>"#
        );
    }
    let html = format!(
        r#"<!doctype html><html lang="de"><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>Kryvox – Logo-Entwürfe</title><style>
body{{margin:0;padding:40px 24px;background:#0d1016;color:#e8ecf3;font:16px/1.5 "Segoe UI",sans-serif}}h1{{font:600 28px Bahnschrift,"Segoe UI";margin:0 auto 28px;max-width:1080px}}
main{{display:grid;grid-template-columns:repeat(auto-fit,minmax(280px,1fr));gap:20px;max-width:1080px;margin:auto}}section{{background:#151a23;border:1px solid #262e3b;padding:24px}}
.big{{display:block;margin:0 auto 20px;max-width:100%}}h2{{font:600 20px Bahnschrift,"Segoe UI";margin:0}}b{{font-size:13px;color:#10141c;background:{ACCENT};padding:2px 8px;margin-left:8px;vertical-align:2px}}p{{color:#a5afbf;margin:6px 0 20px}}
.row{{display:flex;gap:14px;align-items:end;flex-wrap:wrap}}figure{{margin:0;text-align:center}}figcaption{{font-size:12px;color:#8590a2}}.c{{margin-top:20px}}.c svg{{width:36px;display:block}}</style><h1>Kryvox – drei Logo-Entwürfe</h1><main>{cards}</main></html>"#
    );
    fs::write("docs/logo-vorschau.html", html)?;
    println!("Logos erzeugt.");
    Ok(())
}
