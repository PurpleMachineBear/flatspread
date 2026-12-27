//! Writes PDFs by streaming pages to disk: a picture, and its text on top, invisible.

use crate::text::Line;
use std::fmt::Write as _;
use std::io::{self, Write};

pub enum Image<'a> {
    Color(&'a [u8]), // JPEG
    Gray(&'a [u8]),  // JPEG
    Bits(&'a [u8]),  // packed 1-bit rows, 1 = white
}

/// The sheet a page is put on, in points. It lies in the middle of the height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sheet {
    pub w: f64,
    pub h: f64,
    pub left: f64, // how much of the spare width is on the left: 0 to 1
}

/// Sizes for the sheets of a book. Scans of the same paper differ by some millimetres, by what
/// can be seen of the gutter; such pages all get the size of the largest. Others keep their own.
pub fn alike(pages: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let near = |a: f64, b: f64, by: f64| (a - b).abs() <= by * a.max(b);
    let same = |a: (f64, f64), b: (f64, f64)| near(a.0, b.0, 0.08) && near(a.1, b.1, 0.03);
    let mut size = pages.to_vec();
    let mut left: Vec<usize> = (0..pages.len()).collect();
    for _ in 0..8 {
        let like = |i: usize| left.iter().filter(|&&k| same(pages[i], pages[k])).count();
        // The first of those with most others like them.
        let Some((n, std::cmp::Reverse(i))) = left.iter().map(|&i| (like(i), std::cmp::Reverse(i))).max() else { break };
        if n < 2 {
            break;
        }
        let (group, rest): (Vec<usize>, Vec<usize>) = left.iter().partition(|&&k| same(pages[i], pages[k]));
        let most = group.iter().fold((0.0, 0.0), |m: (f64, f64), &k| (m.0.max(pages[k].0), m.1.max(pages[k].1)));
        group.iter().for_each(|&k| size[k] = most);
        left = rest;
    }
    size
}

pub struct Writer<W: Write> {
    w: W,
    n: u64,
    off: Vec<u64>, // object offsets, 1-based
    kids: Vec<usize>,
    font: Option<usize>,
}

impl<W: Write> Writer<W> {
    pub fn new(w: W) -> io::Result<Self> {
        let mut p = Writer { w, n: 0, off: vec![0; 3], kids: Vec::new(), font: None };
        p.put(b"%PDF-1.5\n%\xe2\xe3\xcf\xd3\n")?;
        Ok(p)
    }

    fn put(&mut self, b: &[u8]) -> io::Result<()> {
        self.n += b.len() as u64;
        self.w.write_all(b)
    }

    fn body(&mut self, id: usize, head: &str, stream: Option<&[u8]>) -> io::Result<()> {
        self.off[id] = self.n;
        let Some(s) = stream else {
            return self.put(format!("{id} 0 obj\n<<{head}>>\nendobj\n").as_bytes());
        };
        self.put(format!("{id} 0 obj\n<<{head}/Length {}>>\nstream\n", s.len()).as_bytes())?;
        self.put(s)?;
        self.put(b"\nendstream\nendobj\n")
    }

    fn obj(&mut self, head: &str, stream: Option<&[u8]>) -> io::Result<usize> {
        self.off.push(0);
        let id = self.off.len() - 1;
        self.body(id, head, stream)?;
        Ok(id)
    }

    /// The invisible font: any character, none of them with a shape.
    fn font(&mut self) -> io::Result<usize> {
        if let Some(f) = self.font {
            return Ok(f);
        }
        let blank = blank_font();
        let file = self.obj(&format!("/Length1 {}", blank.len()), Some(&blank))?;
        let about = self.obj(&format!("/Type/FontDescriptor/FontName/Blank/Flags 4/FontBBox[0 -120 1000 880]/ItalicAngle 0/Ascent 880/Descent -120/CapHeight 880/StemV 80/FontFile2 {file} 0 R"), None)?;
        // Run-length coded: 131072 times the byte 1, which makes every character glyph 0x0101.
        let mut same = [129u8, 1].repeat(1024);
        same.push(128);
        let glyphs = self.obj("/Filter/RunLengthDecode", Some(&same))?;
        let mut map = String::from("/CIDInit/ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo<</Registry(Adobe)/Ordering(UCS)/Supplement 0>>def\n/CMapName/Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000><FFFF>\nendcodespacerange\n");
        for part in (0..256).collect::<Vec<_>>().chunks(100) {
            let _ = writeln!(map, "{} beginbfrange", part.len());
            for i in part {
                let _ = writeln!(map, "<{i:02X}00><{i:02X}FF><{i:02X}00>");
            }
            map += "endbfrange\n";
        }
        map += "endcmap\nCMapName currentdict/CMap defineresource pop\nend\nend\n";
        let map = self.obj("", Some(map.as_bytes()))?;
        let cid = self.obj(&format!("/Type/Font/Subtype/CIDFontType2/BaseFont/Blank/CIDSystemInfo<</Registry(Adobe)/Ordering(Identity)/Supplement 0>>/FontDescriptor {about} 0 R/DW 1000/W[0 767 500]/CIDToGIDMap {glyphs} 0 R"), None)?;
        let f = self.obj(&format!("/Type/Font/Subtype/Type0/BaseFont/Blank/Encoding/Identity-H/DescendantFonts[{cid} 0 R]/ToUnicode {map} 0 R"), None)?;
        self.font = Some(f);
        Ok(f)
    }

    /// The image may have fewer pixels than the page, which `text` counts by.
    pub fn add(&mut self, (w, h): (usize, usize), dpi: f64, (im, (iw, ih)): (Image, (usize, usize)), text: &[Line], sheet: Option<Sheet>) -> io::Result<()> {
        let head = format!("/Type/XObject/Subtype/Image/Width {iw}/Height {ih}");
        let im = match im {
            Image::Color(j) => self.obj(&format!("{head}/ColorSpace/DeviceRGB/BitsPerComponent 8/Filter/DCTDecode"), Some(j))?,
            Image::Gray(j) => self.obj(&format!("{head}/ColorSpace/DeviceGray/BitsPerComponent 8/Filter/DCTDecode"), Some(j))?,
            Image::Bits(b) => {
                if b.len() != iw.div_ceil(8) * ih {
                    return Err(io::Error::other("damaged black and white page"));
                }
                let parms = format!("/DecodeParms<</K -1/Columns {iw}/Rows {ih}>>");
                self.obj(&format!("{head}/ColorSpace/DeviceGray/BitsPerComponent 1/Filter/CCITTFaxDecode{parms}"), Some(&crate::fax::encode(b, iw)))?
            }
        };
        let (w, h) = (w as f64 * 72.0 / dpi, h as f64 * 72.0 / dpi);
        let sheet = sheet.map_or(Sheet { w, h, left: 0.0 }, |s| Sheet { w: s.w.max(w), h: s.h.max(h), ..s });
        let mut ct = format!("1 0 0 1 {:.3} {:.3} cm\nq {w:.3} 0 0 {h:.3} 0 0 cm /I Do Q", (sheet.w - w) * sheet.left, (sheet.h - h) / 2.0);
        let mut font = String::new();
        if !text.is_empty() {
            font = format!("/Font<</T {} 0 R>>", self.font()?);
            ct += "\nBT 3 Tr /T 1 Tf";
            text.iter().for_each(|l| place(&mut ct, l, 72.0 / dpi, h));
            ct += "\nET";
        }
        let ct = self.obj("", Some(ct.as_bytes()))?;
        let page = self.obj(&format!("/Type/Page/Parent 2 0 R/MediaBox[0 0 {:.3} {:.3}]/Resources<</XObject<</I {im} 0 R>>{font}>>/Contents {ct} 0 R", sheet.w, sheet.h), None)?;
        self.kids.push(page);
        Ok(())
    }

    /// `title` is what programs show for the file.
    pub fn finish(mut self, title: &str) -> io::Result<W> {
        let title: String = title.encode_utf16().map(|u| format!("{u:04X}")).collect();
        let about = self.obj(&format!("/Title<FEFF{title}>/Producer(Flatspread)"), None)?;
        self.body(1, "/Type/Catalog/Pages 2 0 R/ViewerPreferences<</DisplayDocTitle true>>", None)?;
        let kids: String = self.kids.iter().map(|id| format!("{id} 0 R ")).collect();
        self.body(2, &format!("/Type/Pages/Count {}/Kids[{kids}]", self.kids.len()), None)?;
        let x = self.n;
        let mut t = format!("xref\n0 {}\n0000000000 65535 f \n", self.off.len());
        for o in &self.off[1..] {
            t += &format!("{o:010} 00000 n \n");
        }
        t += &format!("trailer\n<</Size {}/Root 1 0 R/Info {about} 0 R>>\nstartxref\n{x}\n%%EOF\n", self.off.len());
        self.put(t.as_bytes())?;
        self.w.flush()?;
        Ok(self.w)
    }
}

/// Sets a line of text so that every letter lies over its picture. Each is stretched to its
/// place: programs that read the PDF take gaps for spaces.
fn place(o: &mut String, l: &Line, k: f64, page: f64) {
    let size = l.high * 0.85;
    let below = 0.38 * size; // from the middle of the line down to where letters stand
    let (x, y) = (l.x + l.cut[0] * l.dx - below * l.dy, l.y + l.cut[0] * l.dy + below * l.dx);
    let (a, b) = (size * k * l.dx, size * k * l.dy);
    let _ = write!(o, "\n{a:.3} {:.3} {b:.3} {a:.3} {:.3} {:.3} Tm", -b, x * k, page - y * k);
    let (mut at, mut last) = (l.cut[0], 0);
    for (c, &end) in l.text.chars().zip(&l.cut[1..]) {
        let mut units = [0; 2];
        let units = c.encode_utf16(&mut units);
        let wide: f64 = units.iter().map(|&u| if u < 768 { 0.5 } else { 1.0 }).sum::<f64>() * size;
        let stretch = ((end - at) / wide * 100.0).round().clamp(5.0, 2000.0) as i64;
        if stretch != last {
            let _ = write!(o, "{}{stretch} Tz<", if last > 0 { ">Tj " } else { " " });
            last = stretch;
        }
        for u in units {
            let _ = write!(o, "{u:04X}");
        }
        at += wide * stretch as f64 / 100.0;
    }
    *o += ">Tj";
}

/// A TrueType font whose last glyph, 0x0101, is a box. It is never drawn, but macOS marks
/// selected text by the size of its glyphs.
fn blank_font() -> Vec<u8> {
    const N: u16 = 258;
    let words = |v: &[i32]| v.iter().flat_map(|&v| (v as u16).to_be_bytes()).collect::<Vec<u8>>();
    let head = words(&[1, 0, 1, 0, 0, 0, 0x5f0f, 0x3cf5, 0, 1000, 0, 0, 0, 0, 0, 0, 0, 0, 0, -120, 1000, 880, 0, 8, 2, 0, 0]);
    let hhea = words(&[1, 0, 880, -120, 0, 1000, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1]);
    let mut maxp = words(&[1, 0, N as i32, 4, 1, 0, 0, 1]);
    maxp.extend([0; 16]);
    let mut glyf = words(&[1, 0, -120, 1000, 880, 3, 0]);
    glyf.extend([1; 4]);
    glyf.extend(words(&[0, 0, 1000, 0, -120, 1000, 0, -1000]));
    glyf.extend([0; 2]);
    let mut loca = vec![0; N as usize * 2];
    loca.extend(words(&[glyf.len() as i32 / 2]));
    let mut hmtx = words(&[1000, 0]);
    hmtx.resize(4 + (N as usize - 1) * 2, 0);
    let tables: [(&[u8; 4], Vec<u8>); 6] = [(b"glyf", glyf), (b"head", head), (b"hhea", hhea), (b"hmtx", hmtx), (b"loca", loca), (b"maxp", maxp)];
    let sum = |b: &[u8]| b.chunks(4).fold(0u32, |s, c| s.wrapping_add(c.iter().chain(&[0; 3]).take(4).fold(0, |v, &b| v << 8 | b as u32)));
    let mut o = words(&[1, 0, 6, 64, 2, 32]);
    let mut body = Vec::new();
    for (name, b) in &tables {
        o.extend(*name);
        for v in [sum(b), (12 + 16 * tables.len() + body.len()) as u32, b.len() as u32] {
            o.extend(v.to_be_bytes());
        }
        body.extend(b);
        body.resize(body.len().next_multiple_of(4), 0);
    }
    o.extend(body);
    let fix = 0xb1b0afbau32.wrapping_sub(sum(&o)).to_be_bytes();
    let head = 12 + 16 * tables.len() + tables[0].1.len();
    o[head + 8..head + 12].copy_from_slice(&fix);
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(l: &Line) -> String {
        let mut o = String::new();
        place(&mut o, l, 0.24, 1000.0); // 300 dpi
        o
    }

    #[test]
    fn letters_lie_over_their_picture() {
        let l = Line { text: "書x𠮷".into(), cut: vec![10.0, 110.0, 160.0, 260.0], x: 200.0, y: 300.0, dx: 1.0, dy: 0.0, high: 100.0 };
        // 85 units of 0.24 pt; letters stand 0.38 of that below the middle.
        assert_eq!(page(&l), "\n20.400 -0.000 0.000 20.400 50.400 920.248 Tm 118 Tz<66F8>Tj 117 Tz<0078>Tj 59 Tz<D842DFB7>Tj");
        // A vertical line runs down the page: letters are turned, and start at the top.
        let v = page(&Line { dx: 0.0, dy: 1.0, ..l });
        assert!(v.starts_with("\n0.000 -20.400 20.400 0.000 40.248 925.600 Tm"), "{v}");
    }

    #[test]
    fn pages_of_one_book_get_one_size() {
        let pages = [(500.0, 700.0), (530.0, 702.0), (505.0, 698.0), (520.0, 760.0), (300.0, 400.0), (501.0, 700.0)];
        let one = (530.0, 702.0);
        assert_eq!(alike(&pages), [one, one, one, pages[3], pages[4], one]);
        assert_eq!(alike(&pages[3..5]), &pages[3..5]);
        assert_eq!(alike(&[]), []);
    }

    #[test]
    fn a_smaller_page_lies_where_it_should() {
        let mut w = Writer::new(Vec::new()).unwrap();
        w.add((100, 200), 72.0, (Image::Gray(b"x"), (100, 200)), &[], Some(Sheet { w: 110.0, h: 204.0, left: 1.0 })).unwrap();
        w.add((100, 200), 72.0, (Image::Gray(b"x"), (100, 200)), &[], Some(Sheet { w: 90.0, h: 204.0, left: 0.5 })).unwrap();
        let s = String::from_utf8_lossy(&w.finish("書").unwrap()).into_owned();
        assert!(s.contains("MediaBox[0 0 110.000 204.000]") && s.contains("1 0 0 1 10.000 2.000 cm\nq 100.000 0 0 200.000"), "{s}");
        assert!(s.contains("MediaBox[0 0 100.000 204.000]") && s.contains("1 0 0 1 0.000 2.000 cm"), "never cut: {s}");
    }

    /// Read the way a viewer does: from the end, by the table of places and the lengths of streams.
    #[test]
    fn every_object_is_where_the_table_says() {
        let l = Line { text: "x".into(), cut: vec![1.0, 9.0], x: 0.0, y: 1.0, dx: 1.0, dy: 0.0, high: 2.0 };
        let mut w = Writer::new(Vec::new()).unwrap();
        w.add((16, 3), 72.0, (Image::Bits(&[0xff; 6]), (16, 3)), &[l], None).unwrap();
        w.add((40, 50), 72.0, (Image::Color(b"colour"), (40, 50)), &[], None).unwrap();
        w.add((60, 70), 144.0, (Image::Gray(b"gray"), (60, 70)), &[], None).unwrap();
        let b = w.finish("").unwrap();
        let s: Vec<char> = b.iter().map(|&b| b as char).collect();
        let from = |at: usize, end: &str| s[at..].iter().collect::<String>().split(end).next().unwrap().to_string();
        let last = |t: &str| (0..s.len()).rfind(|&i| b[i..].starts_with(t.as_bytes())).unwrap();
        let table = from(from(last("startxref") + 10, "\n").parse().unwrap(), "trailer");
        let table: Vec<&str> = table.lines().collect();
        let n = table.len() - 2;
        assert!(table[0] == "xref" && table[1] == format!("0 {n}") && from(last("trailer"), ">>").contains(&format!("/Size {n}/Root 1 0 R")), "{table:?}");
        let object = |id: usize| {
            let at: usize = table[2 + id][..10].parse().unwrap();
            let start = format!("{id} 0 obj\n<<");
            assert!(b[at..].starts_with(start.as_bytes()), "object {id} is not at {at}");
            let head = from(at + start.len(), "endobj").split("stream\n").next().unwrap().to_string();
            if let Some((_, long)) = head.split_once("/Length ") {
                let end = at + start.len() + head.len() + 7 + long.trim_end().trim_end_matches('>').parse::<usize>().unwrap();
                assert!(b[end..].starts_with(b"\nendstream\nendobj\n"), "object {id} is not as long as it says");
            }
            head
        };
        (1..n).for_each(|id| drop(object(id)));
        let after = |t: &str, k: &str| t.split(k).nth(1).unwrap().split(|c: char| !c.is_ascii_digit()).next().unwrap().parse::<usize>().unwrap();
        let all = object(2);
        let kids: Vec<usize> = all.split("/Kids[").nth(1).unwrap().split(" 0 R").filter_map(|k| k.trim().parse().ok()).collect();
        assert_eq!((after(&all, "/Count "), kids.len()), (3, 3));
        for (k, (size, kind)) in kids.iter().zip([("16.000 3.000", "Width 16/Height 3/ColorSpace/DeviceGray/BitsPerComponent 1/Filter/CCITTFaxDecode/DecodeParms<</K -1/Columns 16/Rows 3>>"), ("40.000 50.000", "Width 40/Height 50/ColorSpace/DeviceRGB/BitsPerComponent 8/Filter/DCTDecode"), ("30.000 35.000", "Width 60/Height 70/ColorSpace/DeviceGray/BitsPerComponent 8/Filter/DCTDecode")]) {
            let page = object(*k);
            assert!(page.contains(&format!("/MediaBox[0 0 {size}]")) && object(after(&page, "/I ")).contains(kind), "{page}");
        }
    }

    #[test]
    fn the_font_adds_up() {
        let f = blank_font();
        let sum = f.chunks(4).fold(0u32, |s, c| s.wrapping_add(u32::from_be_bytes(c.try_into().unwrap())));
        assert_eq!(sum, 0xb1b0afba);
    }
}
