//! Lista y recupera archivos borrados con su nombre y carpeta (NTFS). Solo lee el origen.
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone)]
pub enum Data {
    Inside(Vec<u8>),
    /// Tramos (cluster inicial o hueco, cantidad) y tamaño real.
    Runs(Vec<(Option<u64>, u64)>, u64),
}

#[derive(Clone)]
pub struct Entry {
    pub path: Vec<String>,
    pub size: u64,
    /// Porcentaje (0 a 100) de sus clusters que hoy usa otro archivo. None = no se pudo saber.
    pub overwritten: Option<u8>,
    cluster: u64,
    data: Data,
}

impl Entry {
    pub fn name(&self) -> &str {
        self.path.last().map_or("", |s| s.as_str())
    }

    /// Ya lo pisó otro archivo: no hay nada que recuperar.
    pub fn lost(&self) -> bool {
        self.overwritten.is_some_and(|p| p >= 100)
    }
}

/// Resultado de buscar borrados.
pub struct Scan {
    pub entries: Vec<Entry>,
    /// Registros de la tabla de archivos que se revisaron y cuántos tiene en total.
    pub records: u64,
    pub expected: u64,
}

/// Qué clusters usa hoy algún archivo (el mapa $Bitmap de NTFS).
pub struct Used {
    bits: Vec<u8>,
    cluster: u64,
}

impl Used {
    pub fn cluster_used(&self, lcn: u64) -> bool {
        self.bits.get((lcn / 8) as usize).is_some_and(|&b| ((b >> (lcn % 8)) & 1) == 1)
    }

    /// ¿Está en uso el cluster que contiene este byte del disco?
    pub fn at(&self, offset: u64) -> bool {
        self.cluster_used(offset / self.cluster)
    }
}

struct Node {
    name: String,
    parent: u64,
}

struct Volume {
    cluster: u64,
    rec: u64,
    mft: Vec<(Option<u64>, u64)>,
    mft_size: u64,
}

fn num(d: &[u8], at: usize, len: usize) -> u64 {
    d.get(at..at + len)
        .map_or(0, |s| s.iter().rev().fold(0, |n, &b| n << 8 | b as u64))
}

fn bad(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

fn read_at<R: Read + Seek>(r: &mut R, at: u64, len: usize) -> io::Result<Vec<u8>> {
    let mut buf = vec![0; len];
    r.seek(SeekFrom::Start(at))?;
    r.read_exact(&mut buf).map_err(|e| {
        if e.kind() == io::ErrorKind::UnexpectedEof {
            bad("el archivo llega más allá del final del disco")
        } else {
            e
        }
    })?;
    Ok(buf)
}

/// Comprueba la firma y repara los dos últimos bytes de cada sector del registro.
fn fixup(rec: &mut [u8]) -> bool {
    if !rec.starts_with(b"FILE") {
        return false;
    }
    let (at, count) = (num(rec, 4, 2) as usize, num(rec, 6, 2) as usize);
    for i in 1..count {
        let (end, src) = (i * 512, at + i * 2);
        if end > rec.len() || src + 2 > rec.len() || rec[end - 2..end] != rec[at..at + 2] {
            return false;
        }
        rec.copy_within(src..src + 2, end - 2);
    }
    true
}

fn attributes(rec: &[u8]) -> Vec<&[u8]> {
    let mut list = Vec::new();
    let mut at = num(rec, 20, 2) as usize;
    while at + 24 <= rec.len() && num(rec, at, 4) != 0xFFFF_FFFF {
        let len = num(rec, at + 4, 4) as usize;
        if len < 24 || at + len > rec.len() {
            break;
        }
        list.push(&rec[at..at + len]);
        at += len;
    }
    list
}

fn runs(d: &[u8]) -> Vec<(Option<u64>, u64)> {
    let (mut list, mut at, mut lcn) = (Vec::new(), 0, 0i64);
    while at < d.len() && d[at] != 0 {
        let (l, o) = ((d[at] & 15) as usize, (d[at] >> 4) as usize);
        if l == 0 || l > 8 || o > 8 || at + 1 + l + o > d.len() {
            break;
        }
        let count = num(d, at + 1, l);
        let start = if o == 0 {
            None
        } else {
            let shift = 64 - 8 * o as u32;
            lcn = lcn.wrapping_add((num(d, at + 1 + l, o) << shift) as i64 >> shift);
            Some(lcn as u64)
        };
        list.push((start, count));
        at += 1 + l + o;
    }
    list
}

fn resident(a: &[u8]) -> Option<&[u8]> {
    let (len, at) = (num(a, 16, 4) as usize, num(a, 20, 2) as usize);
    (a[8] == 0).then(|| a.get(at..at.checked_add(len)?)).flatten()
}

fn parse(rec: &[u8]) -> (Option<Node>, Option<(Data, u64)>) {
    let (mut node, mut data) = (None, None);
    for a in attributes(rec) {
        match num(a, 0, 4) {
            0x30 => {
                let Some(c) = resident(a).filter(|c| c.len() >= 66) else { continue };
                // El espacio 2 es el nombre corto estilo DOS.
                if node.is_some() && c[65] == 2 {
                    continue;
                }
                let Some(raw) = c.get(66..66 + c[64] as usize * 2) else { continue };
                let utf: Vec<u16> = raw.chunks(2).map(|p| num(p, 0, 2) as u16).collect();
                node = Some(Node { name: String::from_utf16_lossy(&utf), parent: num(c, 0, 8) });
            }
            // Datos principales, sin compresión ni cifrado.
            0x80 if a[9] == 0 && num(a, 12, 2) & 0x40FF == 0 => {
                if let Some(c) = resident(a) {
                    data = Some((Data::Inside(c.to_vec()), c.len() as u64));
                } else if a[8] == 1 && a.len() >= 64 && num(a, 16, 8) == 0 {
                    let list = runs(a.get(num(a, 32, 2) as usize..).unwrap_or(&[]));
                    let size = num(a, 48, 8);
                    data = Some((Data::Runs(list, size), size));
                }
            }
            _ => {}
        }
    }
    (node, data)
}

fn full_path(node: &Node, folders: &HashMap<u64, Node>) -> Vec<String> {
    let mut path = vec![node.name.clone()];
    let mut parent = node.parent & 0xFFFF_FFFF_FFFF;
    while parent != 5 && path.len() < 64 {
        let Some(f) = folders.get(&parent) else {
            path.push("carpeta_desconocida".into());
            break;
        };
        path.push(f.name.clone());
        parent = f.parent & 0xFFFF_FFFF_FFFF;
    }
    path.reverse();
    path
}

/// Lee el sector de arranque y la tabla de archivos ($MFT).
fn open_volume<R: Read + Seek>(r: &mut R) -> io::Result<Volume> {
    let boot = read_at(r, 0, 4096)?;
    if &boot[3..11] != b"NTFS    " {
        return Err(bad("este disco no es NTFS (o está formateado en otro sistema)"));
    }
    let spc = match boot[13] {
        n @ 0..=128 => n as u64,
        n => 1u64 << (256 - n as u32).min(20),
    };
    let cluster = num(&boot, 11, 2) * spc;
    let rec = match boot[64] as i8 {
        n if n < 0 => 1u64 << (-(n as i32)).min(20),
        n => n as u64 * cluster,
    };
    if cluster == 0 || cluster > 2 << 20 || !(512..=65536).contains(&rec) {
        return Err(bad("sector de arranque NTFS dañado"));
    }
    let start = num(&boot, 48, 8).saturating_mul(cluster);
    let mut first = read_at(r, start, rec.max(4096) as usize)?;
    first.truncate(rec as usize);
    if !fixup(&mut first) {
        return Err(bad("tabla de archivos dañada"));
    }
    let Some((Data::Runs(mft, mft_size), _)) = parse(&first).1 else {
        return Err(bad("no se pudo leer la tabla de archivos"));
    };
    Ok(Volume { cluster, rec, mft, mft_size })
}

/// Lee un registro concreto de la tabla de archivos.
fn mft_record<R: Read + Seek>(r: &mut R, v: &Volume, number: u64) -> io::Result<Vec<u8>> {
    let mut want = number.saturating_mul(v.rec);
    for &(lcn, count) in &v.mft {
        let len = count.saturating_mul(v.cluster);
        if want < len {
            let Some(lcn) = lcn else { break };
            let mut rec = read_at(r, lcn.saturating_mul(v.cluster) + want, v.rec as usize)?;
            return if fixup(&mut rec) { Ok(rec) } else { Err(bad("registro dañado")) };
        }
        want -= len;
    }
    Err(bad("registro fuera de la tabla de archivos"))
}

/// Lee el mapa de clusters en uso. Falla si el disco no es NTFS.
pub fn used_map<R: Read + Seek>(r: &mut R) -> io::Result<Used> {
    let vol = open_volume(r)?;
    let rec = mft_record(r, &vol, 6)?;
    let Some((data, size)) = parse(&rec).1 else {
        return Err(bad("no se pudo leer el mapa de espacio usado"));
    };
    if !matches!(data, Data::Runs(..)) {
        return Err(bad("mapa de espacio usado inesperado"));
    }
    let entry = Entry { path: Vec::new(), size, overwritten: None, cluster: vol.cluster, data };
    let mut bits = Vec::new();
    stream(r, &entry, 512 << 20, |b| {
        bits.extend_from_slice(b);
        Ok(())
    })?;
    Ok(Used { bits, cluster: vol.cluster })
}

/// Porcentaje de los clusters del archivo que hoy tiene ocupados otro archivo.
fn overwritten(data: &Data, size: u64, cluster: u64, used: &Used) -> u8 {
    let Data::Runs(list, _) = data else { return 0 };
    let (mut total, mut taken) = (0u64, 0u64);
    let mut need = size.div_ceil(cluster);
    for &(lcn, count) in list {
        let n = count.min(need);
        match lcn {
            Some(l) => {
                for c in l..l.saturating_add(n) {
                    total += 1;
                    if used.cluster_used(c) {
                        taken += 1;
                    }
                }
            }
            None => total += n,
        }
        need -= n;
        if need == 0 {
            break;
        }
    }
    if total == 0 {
        0
    } else {
        (taken * 100 / total) as u8
    }
}

/// Devuelve los archivos borrados que estaban dentro de `folder` (vacío = todo el disco)
/// y cuya ruta contenga `search`.
pub fn deleted<R: Read + Seek>(
    r: &mut R,
    folder: &str,
    search: &str,
    stop: &AtomicBool,
    mut progress: impl FnMut(u64, u64),
) -> io::Result<Scan> {
    let vol = open_volume(r)?;
    let (cluster, size, total) = (vol.cluster, vol.rec, vol.mft_size);
    let mut folders = HashMap::new();
    let mut files = Vec::new();
    let (mut number, mut done) = (0u64, 0u64);
    let mut pending: Vec<u8> = Vec::new();
    'all: for &(lcn, count) in &vol.mft {
        let Some(lcn) = lcn else { continue };
        let mut offset = 0;
        let length = count.saturating_mul(cluster);
        while offset < length && done < total {
            if stop.load(Ordering::Relaxed) {
                break 'all;
            }
            let step = (length - offset).min((1 << 20).max(cluster));
            // Si un trozo no se puede leer, se sigue con lo que ya se tiene.
            let Ok(block) = read_at(r, lcn.saturating_mul(cluster) + offset, step as usize) else {
                break 'all;
            };
            pending.extend_from_slice(&block);
            offset += step;
            done += step;
            let whole = pending.len() / size as usize * size as usize;
            for rec in pending[..whole].chunks_mut(size as usize) {
                let id = number;
                number += 1;
                if !fixup(rec) || num(rec, 32, 8) != 0 {
                    continue;
                }
                let flags = num(rec, 22, 2);
                let (node, data) = parse(rec);
                let Some(node) = node else { continue };
                if flags & 2 != 0 {
                    folders.insert(id, node);
                } else if flags & 1 == 0 {
                    if let Some((data, len)) = data {
                        files.push((node, data, len));
                    }
                }
            }
            pending.drain(..whole);
            progress(done.min(total), total);
        }
    }
    // Con este mapa se sabe si otro archivo ya ocupa el lugar del borrado.
    let used = used_map(r).ok();
    let needle = search.trim().trim_start_matches('*').to_lowercase().replace('/', "\\");
    let folder = folder.trim().replace('/', "\\").trim_matches('\\').to_lowercase();
    let mut entries = Vec::new();
    for (node, data, len) in files {
        if len == 0 {
            continue;
        }
        let path = full_path(&node, &folders);
        let joined = path.join("\\").to_lowercase();
        if !folder.is_empty() && !(joined.starts_with(&folder) && joined[folder.len()..].starts_with('\\')) {
            continue;
        }
        if !joined.contains(&needle) {
            continue;
        }
        let overwritten = used.as_ref().map(|u| overwritten(&data, len, cluster, u));
        entries.push(Entry { path, size: len, overwritten, cluster, data });
    }
    entries.sort_by_key(|e| e.path.join("\\").to_lowercase());
    Ok(Scan { entries, records: number, expected: total / size })
}

/// Archivos de Windows, programas y datos de aplicaciones (casi nunca es lo que se busca).
pub fn is_system(path: &[String]) -> bool {
    let first = path.first().map(|s| s.to_lowercase()).unwrap_or_default();
    matches!(
        first.as_str(),
        "windows"
            | "program files"
            | "program files (x86)"
            | "programdata"
            | "$extend"
            | "system volume information"
            | "recovery"
            | "$windows.~bt"
    ) || path.iter().any(|p| p.eq_ignore_ascii_case("appdata"))
}

/// Quita caracteres que permitirían escribir fuera de la carpeta destino.
fn clean(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .collect();
    match s.trim_end_matches(['.', ' ']) {
        "" => "_".into(),
        t => t.into(),
    }
}

/// Entrega el contenido del archivo por trozos (hasta `limit` bytes). Devuelve los bytes que faltaron.
fn stream<R: Read + Seek>(
    r: &mut R,
    e: &Entry,
    limit: u64,
    mut sink: impl FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<u64> {
    match &e.data {
        Data::Inside(d) => {
            let take = (d.len() as u64).min(limit) as usize;
            sink(&d[..take])?;
            Ok(0)
        }
        Data::Runs(list, size) => {
            let mut left = (*size).min(limit);
            for &(lcn, count) in list {
                let mut offset = 0;
                let length = count.saturating_mul(e.cluster);
                while offset < length && left > 0 {
                    let step = (length - offset).min((1 << 20).max(e.cluster));
                    let block = match lcn {
                        Some(l) => read_at(r, l.saturating_mul(e.cluster) + offset, step as usize)?,
                        None => vec![0; step as usize],
                    };
                    let take = left.min(step);
                    sink(&block[..take as usize])?;
                    left -= take;
                    offset += step;
                }
            }
            Ok(left)
        }
    }
}

/// Lee el archivo en memoria (hasta `limit` bytes) para la vista previa.
pub fn read<R: Read + Seek>(r: &mut R, e: &Entry, limit: u64) -> io::Result<Vec<u8>> {
    let mut data = Vec::new();
    stream(r, e, limit, |b| {
        data.extend_from_slice(b);
        Ok(())
    })?;
    Ok(data)
}

pub struct Outcome {
    /// Todo lo leído eran ceros: el disco ya borró el contenido (pasa en SSD con TRIM).
    pub empty: bool,
    /// El archivo quedó más corto de lo que debía.
    pub partial: bool,
}

/// Guarda el archivo con su nombre y carpetas originales, sin pisar nada.
pub fn recover<R: Read + Seek>(r: &mut R, e: &Entry, out: &Path) -> io::Result<Outcome> {
    let Some((name, dirs)) = e.path.split_last() else { return Err(bad("sin nombre")) };
    let mut dir = out.to_path_buf();
    dir.extend(dirs.iter().map(|d| clean(d)));
    fs::create_dir_all(&dir)?;
    let name = clean(name);
    let mut target = dir.join(&name);
    let mut n = 1;
    while target.exists() {
        target = dir.join(format!("{n}_{name}"));
        n += 1;
    }
    let mut file = OpenOptions::new().write(true).create_new(true).open(&target)?;
    let mut any = false;
    let result = stream(r, e, u64::MAX, |b| {
        any |= b.iter().any(|&x| x != 0);
        file.write_all(b)
    });
    match result {
        Ok(missing) => Ok(Outcome { empty: !any, partial: missing > 0 }),
        Err(err) => {
            drop(file);
            let _ = fs::remove_file(&target);
            Err(err)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn put(d: &mut [u8], at: usize, v: u64, len: usize) {
        d[at..at + len].copy_from_slice(&v.to_le_bytes()[..len]);
    }

    fn attr(kind: u64, content: &[u8]) -> Vec<u8> {
        let mut a = vec![0; (24 + content.len() + 7) / 8 * 8];
        let len = a.len() as u64;
        put(&mut a, 0, kind, 4);
        put(&mut a, 4, len, 4);
        put(&mut a, 16, content.len() as u64, 4);
        put(&mut a, 20, 24, 2);
        a[24..24 + content.len()].copy_from_slice(content);
        a
    }

    fn name(parent: u64, text: &str) -> Vec<u8> {
        let mut c = vec![0; 66];
        put(&mut c, 0, parent, 8);
        c[64] = text.len() as u8;
        c[65] = 1;
        c.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        attr(0x30, &c)
    }

    fn big(list: &[u8], size: u64) -> Vec<u8> {
        let mut a = vec![0; 72];
        put(&mut a, 0, 0x80, 4);
        put(&mut a, 4, 72, 4);
        a[8] = 1;
        put(&mut a, 32, 64, 2);
        put(&mut a, 48, size, 8);
        a[64..64 + list.len()].copy_from_slice(list);
        a
    }

    fn record(disk: &mut [u8], id: usize, flags: u64, attrs: &[Vec<u8>]) {
        let r = &mut disk[4096 + id * 1024..][..1024];
        r[..4].copy_from_slice(b"FILE");
        put(r, 4, 48, 2);
        put(r, 6, 3, 2);
        put(r, 20, 56, 2);
        put(r, 22, flags, 2);
        let mut body = attrs.concat();
        body.extend([0xFF; 4]);
        r[56..56 + body.len()].copy_from_slice(&body);
        put(r, 48, 0xABAB, 2);
        for end in [510, 1022] {
            let i = if end == 510 { 50 } else { 52 };
            r.copy_within(end..end + 2, i);
            put(r, end, 0xABAB, 2);
        }
    }

    #[test]
    fn recupera_con_nombre_y_carpeta() {
        let mut d = vec![0u8; 5 * 4096];
        d[3..11].copy_from_slice(b"NTFS    ");
        put(&mut d, 11, 512, 2);
        d[13] = 8;
        put(&mut d, 48, 1, 8);
        d[64] = 0xF6; // registros de 1024 bytes
        record(&mut d, 0, 1, &[big(&[0x11, 2, 1], 8192)]);
        record(&mut d, 6, 3, &[name(5, "Proyectos")]);
        record(&mut d, 7, 0, &[name(6, "rodolfo.zip"), big(&[0x11, 1, 4], 5)]);
        record(&mut d, 3, 1, &[name(5, "vivo.txt"), attr(0x80, b"x")]);
        d[4 * 4096..][..5].copy_from_slice(b"hola!");
        let mut d = Cursor::new(d);
        let no = AtomicBool::new(false);
        let scan = deleted(&mut d, "", "proyectos/RODOLFO", &no, |_, _| {}).unwrap();
        let found = scan.entries;
        // Por carpeta: la correcta lo encuentra y otra no.
        assert_eq!(deleted(&mut d, "Proyectos", "", &no, |_, _| {}).unwrap().entries.len(), 1);
        assert_eq!(deleted(&mut d, "Otra", "", &no, |_, _| {}).unwrap().entries.len(), 0);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, ["Proyectos", "rodolfo.zip"]);
        assert_eq!(scan.records, scan.expected);
        let out = std::env::temp_dir().join(format!("ntfs_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&out);
        let outcome = recover(&mut d, &found[0], &out).unwrap();
        assert!(!outcome.empty && !outcome.partial);
        assert_eq!(fs::read(out.join("Proyectos/rodolfo.zip")).unwrap(), b"hola!");
        fs::remove_dir_all(out).unwrap();
    }

    #[test]
    fn marca_lo_que_otro_archivo_ya_ocupa() {
        let used = Used { bits: vec![0b0000_0100], cluster: 4096 };
        assert!(used.cluster_used(2));
        assert!(!used.cluster_used(3));
        assert!(used.at(2 * 4096 + 10));
        let data = Data::Runs(vec![(Some(2), 1), (Some(3), 1)], 8192);
        assert_eq!(overwritten(&data, 8192, 4096, &used), 50);
        let lost = Data::Runs(vec![(Some(2), 1)], 100);
        assert_eq!(overwritten(&lost, 100, 4096, &used), 100);
    }
}
