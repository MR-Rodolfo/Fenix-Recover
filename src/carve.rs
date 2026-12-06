//! Motor de recuperación por firmas (file carving). El origen solo se lee.
use crate::ntfs::Used;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// Los archivos empiezan al inicio de un sector.
const SECTOR: usize = 512;
/// Los discos exigen leer en múltiplos de este tamaño (vale para discos de 512 y de 4096).
const ALIGN: usize = 4096;
const CHUNK: usize = 1024 * 1024;
const MAX_FILE: usize = 64 * 1024 * 1024;
const MAX_TEXT: usize = 8 * 1024 * 1024;
/// Si no se busca una palabra, el texto más corto que esto se ignora.
const MIN_TEXT: usize = 24;

fn kind(d: &[u8]) -> Option<&'static str> {
    if d.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if d.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if d.starts_with(b"%PDF-") {
        Some("pdf")
    } else if d.starts_with(b"PK\x03\x04") {
        Some("zip")
    } else {
        None
    }
}

fn is_text(b: u8) -> bool {
    b >= 32 && b != 127 || matches!(b, b'\t' | b'\n' | b'\r')
}

/// Casi todo ASCII (acepta algunas tildes o ñ). Descarta datos binarios y zonas llenas de 0xFF.
fn looks_like_text(head: &[u8]) -> bool {
    let high = head.iter().filter(|&&b| b >= 0x80).count();
    !head.is_empty() && high * 10 <= head.len()
}

/// Lee el texto seguido desde `start`, hasta el primer byte binario.
fn text_at<R: Read + Seek>(r: &mut R, start: u64) -> io::Result<Vec<u8>> {
    r.seek(SeekFrom::Start(start))?;
    let mut data = Vec::new();
    let mut buf = vec![0u8; 64 * 1024];
    while data.len() < MAX_TEXT {
        let n = fill(r, &mut buf)?;
        let len = buf[..n].iter().position(|&b| !is_text(b)).unwrap_or(n);
        data.extend_from_slice(&buf[..len]);
        if len < n || n == 0 {
            break;
        }
    }
    Ok(data)
}

/// Un archivo encontrado: solo se anota dónde está, aún no se guarda.
#[derive(Clone)]
pub struct Item {
    pub offset: u64,
    pub len: usize,
    pub ext: &'static str,
    /// Pista para reconocerlo: nombres dentro del ZIP o inicio del texto.
    pub info: String,
}

impl Item {
    pub fn name(&self) -> String {
        format!("rec_{:012x}.{}", self.offset, self.ext)
    }
}

/// Nombres de los archivos que hay dentro de un ZIP (también Word y Excel).
pub fn zip_names(d: &[u8]) -> Vec<String> {
    let mut names = Vec::new();
    let mut from = 0;
    while let Some(p) = find(d, b"PK\x01\x02", from) {
        let Some(h) = d.get(p + 28..p + 30) else { break };
        let len = u16::from_le_bytes([h[0], h[1]]) as usize;
        let Some(name) = d.get(p + 46..p + 46 + len) else { break };
        names.push(String::from_utf8_lossy(name).into_owned());
        from = p + 46 + len;
    }
    names
}

fn hint(ext: &str, d: &[u8]) -> String {
    match ext {
        "zip" => zip_names(d).into_iter().take(3).collect::<Vec<_>>().join(", "),
        "txt" => String::from_utf8_lossy(&d[..d.len().min(200)])
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(60)
            .collect(),
        _ => String::new(),
    }
}

/// Lee un archivo encontrado, sin guardarlo.
pub fn read<R: Read + Seek>(r: &mut R, item: &Item) -> io::Result<Vec<u8>> {
    r.seek(SeekFrom::Start(item.offset))?;
    // Los discos exigen leer bloques completos.
    let mut data = vec![0u8; item.len.div_ceil(ALIGN) * ALIGN];
    if fill(r, &mut data)? < item.len {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    data.truncate(item.len);
    Ok(data)
}

/// Guarda en `out` un archivo elegido. Nunca pisa uno existente (le cambia el nombre).
pub fn recover<R: Read + Seek>(r: &mut R, item: &Item, out: &Path) -> io::Result<()> {
    let data = read(r, item)?;
    fs::create_dir_all(out)?;
    let name = item.name();
    let mut target = out.join(&name);
    let mut n = 1;
    while target.exists() {
        target = out.join(format!("{n}_{name}"));
        n += 1;
    }
    let mut f = OpenOptions::new().write(true).create_new(true).open(&target)?;
    f.write_all(&data)
}

fn find(d: &[u8], pat: &[u8], from: usize) -> Option<usize> {
    d.get(from..)?.windows(pat.len()).position(|w| w == pat).map(|p| p + from)
}

/// Busca una palabra sin distinguir mayúsculas de minúsculas.
fn contains_ci(d: &[u8], pat: &[u8]) -> bool {
    !pat.is_empty() && d.windows(pat.len()).any(|w| w.eq_ignore_ascii_case(pat))
}

/// Salta las cabeceras JPEG para no cortar en la miniatura EXIF.
fn jpg_scan_start(d: &[u8]) -> Option<usize> {
    let mut i = 2;
    while i + 4 <= d.len() {
        if d[i] != 0xFF {
            return None;
        }
        let len = u16::from_be_bytes([d[i + 2], d[i + 3]]) as usize;
        if d[i + 1] == 0xDA {
            return Some(i + 2 + len);
        }
        i += 2 + len;
    }
    None
}

fn end_of(ext: &str, d: &[u8]) -> Option<usize> {
    match ext {
        "jpg" => find(d, &[0xFF, 0xD9], jpg_scan_start(d)?).map(|p| p + 2),
        "png" => find(d, b"IEND\xae\x42\x60\x82", 8).map(|p| p + 8),
        "pdf" => find(d, b"%%EOF", 5).map(|p| p + 5),
        _ => {
            let p = find(d, b"PK\x05\x06", 4)?;
            let c = d.get(p + 20..p + 22)?;
            let end = p + 22 + u16::from_le_bytes([c[0], c[1]]) as usize;
            (end <= d.len()).then_some(end)
        }
    }
}

/// Lee hasta llenar el búfer o llegar al final.
fn fill<R: Read>(r: &mut R, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) if n == 0 => return Err(e),
            Err(_) => break,
        }
    }
    Ok(n)
}

fn extract<R: Read + Seek>(r: &mut R, start: u64, ext: &str) -> io::Result<Option<Vec<u8>>> {
    r.seek(SeekFrom::Start(start))?;
    let mut data = Vec::new();
    let mut buf = vec![0u8; CHUNK];
    while data.len() < MAX_FILE {
        let n = fill(r, &mut buf)?;
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
        if let Some(end) = end_of(ext, &data) {
            data.truncate(end);
            return Ok(Some(data));
        }
    }
    Ok(None)
}

/// Escanea el origen. Si se pasa `used` (mapa de clusters en uso de NTFS), se salta lo que no está borrado.
pub fn scan<R: Read + Seek>(
    r: &mut R,
    word: &str,
    all_text: bool,
    used: Option<&Used>,
    stop: &AtomicBool,
    mut progress: impl FnMut(u64, usize),
    mut on_found: impl FnMut(Item),
) -> io::Result<usize> {
    let mut buf = vec![0u8; CHUNK];
    let mut text_end = 0u64;
    let (mut pos, mut found, mut errors) = (0u64, 0usize, 0u32);
    let look_for_text = all_text || !word.is_empty();
    let min_len = std::cmp::min(if word.is_empty() { MIN_TEXT } else { word.len() }, 512);
    while !stop.load(Ordering::Relaxed) {
        r.seek(SeekFrom::Start(pos))?;
        let n = match fill(r, &mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => {
                errors += 1;
                if errors > 64 {
                    if pos <= 64 * CHUNK as u64 {
                        return Err(e);
                    }
                    break;
                }
                pos += CHUNK as u64;
                continue;
            }
        };
        errors = 0;
        for i in (0..n).step_by(SECTOR) {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let at = pos + i as u64;
            if used.is_some_and(|u| u.at(at)) {
                continue;
            }
            if let Some(ext) = kind(&buf[i..n]) {
                if let Ok(Some(data)) = extract(r, at, ext) {
                    on_found(Item { offset: at, len: data.len(), ext, info: hint(ext, &data) });
                    found += 1;
                }
            } else if look_for_text && at >= text_end {
                let window = &buf[i..n];
                let head = &window[..window.len().min(512)];
                let head_run = head.iter().position(|&b| !is_text(b)).unwrap_or(head.len());
                if head_run < min_len || !looks_like_text(&head[..head_run]) {
                    continue;
                }
                let run = if head_run < head.len() {
                    head_run
                } else {
                    window.iter().position(|&b| !is_text(b)).unwrap_or(window.len())
                };
                // Casi siempre el texto termina dentro del búfer y no hace falta leer más disco.
                let data = if run < window.len() {
                    window[..run].to_vec()
                } else {
                    text_at(r, at).unwrap_or_default()
                };
                text_end = at + data.len().max(1) as u64;
                let wanted = if word.is_empty() {
                    data.len() >= MIN_TEXT
                } else {
                    contains_ci(&data, word.as_bytes())
                };
                if wanted {
                    on_found(Item { offset: at, len: data.len(), ext: "txt", info: hint("txt", &data) });
                    found += 1;
                }
            }
        }
        pos += n as u64;
        progress(pos, found);
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn lee_nombres_del_zip() {
        let mut d = b"PK\x01\x02".to_vec();
        d.resize(46, 0);
        d[28] = 8;
        d.extend_from_slice(b"hola.txt");
        assert_eq!(zip_names(&d), ["hola.txt"]);
    }

    #[test]
    fn recupera_png_y_zip() {
        let mut disk = vec![0u8; 3 * CHUNK];
        let png = b"\x89PNG\r\n\x1a\nDATOSIEND\xae\x42\x60\x82";
        let mut zip = b"PK\x03\x04hola PK\x05\x06".to_vec();
        zip.extend_from_slice(&[0u8; 18]);
        disk[1024..1024 + png.len()].copy_from_slice(png);
        let at = CHUNK - 512;
        disk[at..at + zip.len()].copy_from_slice(&zip);
        let code = "fn main() {\n    // código\n}\n".repeat(100).into_bytes();
        disk[4096..4096 + code.len()].copy_from_slice(&code);
        let out = std::env::temp_dir().join(format!("carve_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&out);
        let mut disk = Cursor::new(disk);
        let mut items = Vec::new();
        let stop = AtomicBool::new(false);
        let n = scan(&mut disk, "FN MAIN", false, None, &stop, |_, _| {}, |i| items.push(i)).unwrap();
        assert!(!out.exists()); // escanear no guarda nada
        for i in &items {
            recover(&mut disk, i, &out).unwrap();
        }
        assert_eq!(n, 3);
        assert_eq!(fs::read(out.join("rec_000000001000.txt")).unwrap(), code);
        assert_eq!(fs::read(out.join("rec_000000000400.png")).unwrap(), png);
        assert_eq!(fs::read(out.join(format!("rec_{at:012x}.zip"))).unwrap(), zip);
        fs::remove_dir_all(out).unwrap();
    }

    #[test]
    fn encuentra_un_texto_chiquito_sin_palabra() {
        let mut disk = vec![0u8; CHUNK];
        let small = b"int main() { return 0; } // chiquito";
        disk[8192..8192 + small.len()].copy_from_slice(small);
        let mut disk = Cursor::new(disk);
        let mut items = Vec::new();
        let stop = AtomicBool::new(false);
        scan(&mut disk, "", true, None, &stop, |_, _| {}, |i| items.push(i)).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(read(&mut disk, &items[0]).unwrap(), small);
    }
}
