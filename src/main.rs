#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#[path = "../iconart.rs"]
mod iconart;
mod carve;
mod ntfs;

use eframe::egui;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use sysinfo::Disks;

const GOOD: egui::Color32 = egui::Color32::from_rgb(40, 160, 80);
const WARN: egui::Color32 = egui::Color32::from_rgb(220, 140, 20);
const BAD: egui::Color32 = egui::Color32::from_rgb(210, 60, 60);
const GRAY: egui::Color32 = egui::Color32::from_rgb(130, 130, 130);

/// Lo que pasó al guardar archivos.
struct Report {
    folder: PathBuf,
    ok: usize,
    notes: Vec<String>,
}

enum Msg {
    Progress { done: u64, total: u64, found: usize },
    Note(String),
    Found(carve::Item),
    Deleted(Result<ntfs::Scan, String>),
    Done(Result<usize, String>),
    Saved(Report),
}

enum Job {
    Carved(carve::Item),
    Named(ntfs::Entry),
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Mode {
    #[default]
    Names,
    Content,
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Tone {
    #[default]
    Info,
    Good,
    Warn,
    Bad,
}

struct Disk {
    label: String,
    raw: String,
    mount: PathBuf,
    size: u64,
}

fn list_disks() -> Vec<Disk> {
    Disks::new_with_refreshed_list()
        .iter()
        .map(|d| {
            let mount = d.mount_point().to_path_buf();
            let raw = if cfg!(windows) {
                format!(r"\\.\{}", mount.display().to_string().trim_end_matches('\\'))
            } else {
                d.name().to_string_lossy().into_owned()
            };
            let size = d.total_space();
            let name = d.name().to_string_lossy();
            let usb = if d.is_removable() { " · USB" } else { "" };
            let label = format!("{}  {}{}  ({:.1} GB)", mount.display(), name, usb, size as f64 / 1e9);
            Disk { label, raw, mount, size }
        })
        .collect()
}

/// Avisa si la carpeta elegida está en el mismo disco que se recupera.
fn same_disk(disks: &[Disk], src: usize, dest: &Path) -> bool {
    let Ok(dest) = dest.canonicalize() else { return true };
    let dest = PathBuf::from(dest.to_string_lossy().trim_start_matches(r"\\?\"));
    disks
        .iter()
        .filter(|d| dest.starts_with(&d.mount))
        .max_by_key(|d| d.mount.as_os_str().len())
        .map_or(true, |d| d.raw == disks[src].raw)
}

fn friendly(e: &std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::PermissionDenied {
        "Windows no dejó leer el disco. Cierra el programa y ábrelo con clic derecho > Ejecutar como administrador."
            .into()
    } else {
        e.to_string()
    }
}

fn size_text(bytes: u64) -> String {
    if bytes >= 1_000_000 {
        format!("{:.1} MB", bytes as f64 / 1e6)
    } else if bytes >= 1_000 {
        format!("{:.1} KB", bytes as f64 / 1e3)
    } else {
        format!("{bytes} bytes")
    }
}

fn open_folder(path: &Path) {
    let program = if cfg!(windows) { "explorer" } else { "xdg-open" };
    let _ = std::process::Command::new(program).arg(path).spawn();
}

fn big(text: &str) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text).size(16.0).strong())
}

fn load_icon() -> Option<egui::IconData> {
    let width = 128;
    let height = 128;
    Some(egui::IconData {
        rgba: iconart::render(width),
        width,
        height,
    })
}

#[derive(Default)]
struct App {
    disks: Vec<Disk>,
    selected: Option<usize>,
    whole_disk: bool,
    folder: Option<PathBuf>,
    folder_rel: String,
    rx: Option<mpsc::Receiver<Msg>>,
    stop: Arc<AtomicBool>,
    saving: bool,
    done: u64,
    total: u64,
    found: usize,
    status: String,
    tone: Tone,
    // Buscar por nombre
    name: String,
    hide_system: bool,
    hide_lost: bool,
    // Buscar por contenido
    word: String,
    all_text: bool,
    only_free: bool,
    kind_filter: String,
    search: String,
    // Resultados
    shown: Mode,
    searched: bool,
    items: Vec<(bool, carve::Item)>,
    deleted: Vec<(bool, ntfs::Entry)>,
    source: String,
    source_index: usize,
    preview: String,
    image: Option<egui::TextureHandle>,
    // Una sola ventana externa para la vista previa.
    preview_open: bool,
    preview_close: Arc<AtomicBool>,
    last_folder: Option<PathBuf>,
    // Maximizar después de que Windows haya creado la ventana nativa.
    maximized_on_start: bool,
}

impl App {
    fn new() -> Self {
        App {
            disks: list_disks(),
            hide_system: true,
            hide_lost: true,
            only_free: true,
            status: "Elige la carpeta donde estaba el archivo y pulsa Buscar.".into(),
            ..Default::default()
        }
    }

    fn say(&mut self, tone: Tone, text: impl Into<String>) {
        self.tone = tone;
        self.status = text.into();
    }

    fn clear(&mut self) {
        self.items.clear();
        self.deleted.clear();
        self.preview.clear();
        self.image = None;
        self.preview_open = false;
        self.searched = false;
        self.last_folder = None;
    }

    fn fraction(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            (self.done as f32 / self.total as f32).min(1.0)
        }
    }

    /// Prepara una búsqueda nueva. Devuelve el disco elegido y su tamaño.
    fn begin(&mut self, mode: Mode) -> Option<(String, u64)> {
        let i = self.selected?;
        let raw = self.disks.get(i)?.raw.clone();
        let size = self.disks[i].size.max(1);
        self.clear();
        self.source = raw.clone();
        self.source_index = i;
        self.shown = mode;
        (self.done, self.total, self.found) = (0, 1, 0);
        self.stop = Arc::new(AtomicBool::new(false));
        Some((raw, size))
    }

    fn start_names(&mut self, ctx: egui::Context) {
        let Some((raw, _)) = self.begin(Mode::Names) else { return };
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let stop = self.stop.clone();
        let query = self.name.clone();
        let folder = if self.whole_disk { String::new() } else { self.folder_rel.clone() };
        self.say(Tone::Info, "Leyendo la tabla de archivos del disco...");
        std::thread::spawn(move || {
            let result = File::open(&raw).and_then(|mut f| {
                ntfs::deleted(&mut f, &folder, &query, &stop, |done, total| {
                    let _ = tx.send(Msg::Progress { done, total, found: 0 });
                    ctx.request_repaint();
                })
            });
            let _ = tx.send(Msg::Deleted(result.map_err(|e| friendly(&e))));
            ctx.request_repaint();
        });
    }

    fn start_content(&mut self, ctx: egui::Context) {
        let Some((raw, size)) = self.begin(Mode::Content) else { return };
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let stop = self.stop.clone();
        let (word, all_text, only_free) = (self.word.clone(), self.all_text, self.only_free);
        self.say(Tone::Info, "Escaneando el disco... puede tardar. Puedes detenerlo cuando quieras.");
        std::thread::spawn(move || {
            let result = File::open(&raw).and_then(|mut f| {
                let used = if only_free {
                    match ntfs::used_map(&mut f) {
                        Ok(u) => Some(u),
                        Err(_) => {
                            let note = "Este disco no es NTFS: se revisa todo el disco.";
                            let _ = tx.send(Msg::Note(note.into()));
                            None
                        }
                    }
                } else {
                    None
                };
                carve::scan(
                    &mut f,
                    &word,
                    all_text,
                    used.as_ref(),
                    &stop,
                    |p, n| {
                        let _ = tx.send(Msg::Progress { done: p, total: size, found: n });
                        ctx.request_repaint();
                    },
                    |item| {
                        let _ = tx.send(Msg::Found(item));
                    },
                )
            });
            let _ = tx.send(Msg::Done(result.map_err(|e| friendly(&e))));
            ctx.request_repaint();
        });
    }

    /// Pide la carpeta donde guardar. Avisa si es el mismo disco.
    fn ask_folder(&mut self) -> Option<PathBuf> {
        let dest = rfd::FileDialog::new().set_title("¿Dónde guardo lo recuperado?").pick_folder()?;
        if same_disk(&self.disks, self.source_index, &dest) {
            let answer = rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Warning)
                .set_title("Mismo disco")
                .set_description(
                    "Elegiste una carpeta del MISMO disco del que recuperas. Guardar ahí puede \
                     sobrescribir lo que quieres recuperar. Lo mejor es otro disco o un USB.\n\n\
                     ¿Guardar aquí de todos modos?",
                )
                .set_buttons(rfd::MessageButtons::YesNo)
                .show();
            if !matches!(answer, rfd::MessageDialogResult::Yes) {
                return None;
            }
        }
        Some(dest)
    }

    fn recover(&mut self, ctx: egui::Context) {
        let mut jobs = Vec::new();
        if self.shown == Mode::Names {
            jobs.extend(self.deleted.iter().filter(|x| x.0).map(|x| Job::Named(x.1.clone())));
        } else {
            jobs.extend(self.items.iter().filter(|x| x.0).map(|x| Job::Carved(x.1.clone())));
        }
        if jobs.is_empty() {
            return;
        }
        let Some(dest) = self.ask_folder() else { return };
        let out = dest.join("recuperados");
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.saving = true;
        (self.done, self.total) = (0, 0);
        self.say(Tone::Info, "Guardando archivos...");
        let source = self.source.clone();
        std::thread::spawn(move || {
            let mut report = Report { folder: out.clone(), ok: 0, notes: Vec::new() };
            match File::open(&source) {
                Ok(mut f) => {
                    for job in jobs {
                        match job {
                            Job::Carved(item) => match carve::recover(&mut f, &item, &out) {
                                Ok(()) => report.ok += 1,
                                Err(e) => report.notes.push(format!("{}: {e}", item.name())),
                            },
                            Job::Named(e) => match ntfs::recover(&mut f, &e, &out) {
                                Ok(o) if o.empty => report.notes.push(format!(
                                    "{}: quedó vacío, el disco ya borró su contenido (en SSD pasa por TRIM).",
                                    e.name()
                                )),
                                Ok(o) => {
                                    report.ok += 1;
                                    if o.partial {
                                        report.notes.push(format!("{}: quedó incompleto.", e.name()));
                                    }
                                }
                                Err(err) => report.notes.push(format!("{}: {err}", e.name())),
                            },
                        }
                    }
                }
                Err(e) => report.notes.push(format!("No se pudo abrir el disco: {}", friendly(&e))),
            }
            let _ = tx.send(Msg::Saved(report));
            ctx.request_repaint();
        });
    }

    fn got_deleted(&mut self, scan: ntfs::Scan) {
        let total = scan.entries.len();
        let lost = scan.entries.iter().filter(|e| e.lost()).count();
        let partial_table = scan.records < scan.expected;
        self.deleted = scan.entries.into_iter().map(|e| (false, e)).collect();
        self.searched = true;
        if total == 0 {
            self.say(
                Tone::Warn,
                "No apareció ningún archivo borrado con esos datos. Prueba con otra carpeta (o «En todo el disco»), \
                 con menos letras del nombre, mira la Papelera de reciclaje, o usa la búsqueda profunda.",
            );
            return;
        }
        let mut text = format!("✔ Encontrados {total} archivo(s) borrados.");
        if lost > 0 {
            text += &format!(" {lost} ya fueron sobrescritos (✖) y no se pueden recuperar.");
        }
        if partial_table {
            text += " Ojo: solo se pudo revisar una parte de la tabla de archivos.";
        }
        text += " Márcalos y pulsa «Recuperar seleccionados».";
        let tone = if partial_table { Tone::Warn } else { Tone::Good };
        self.say(tone, text);
    }

    /// Procesa un mensaje del hilo de trabajo. Devuelve true si la tarea terminó.
    fn handle(&mut self, msg: Msg) -> bool {
        match msg {
            Msg::Progress { done, total, found } => {
                self.done = done;
                self.total = total.max(1);
                self.found = found;
                false
            }
            Msg::Note(text) => {
                self.say(Tone::Info, text);
                false
            }
            Msg::Found(item) => {
                self.items.push((false, item));
                false
            }
            Msg::Deleted(result) => {
                match result {
                    Ok(scan) => self.got_deleted(scan),
                    Err(e) => self.say(Tone::Bad, format!("Error: {e}")),
                }
                true
            }
            Msg::Done(result) => {
                self.searched = true;
                match result {
                    Ok(0) => self.say(
                        Tone::Warn,
                        "Terminó y no encontró nada. Prueba sin «Solo espacio libre», o con otra palabra.",
                    ),
                    Ok(n) => self.say(
                        Tone::Good,
                        format!("✔ Terminado: {n} archivo(s) encontrados. Márcalos y pulsa «Recuperar seleccionados»."),
                    ),
                    Err(e) => self.say(Tone::Bad, format!("Error: {e}")),
                }
                true
            }
            Msg::Saved(report) => {
                self.saving = false;
                if report.ok > 0 || report.folder.exists() {
                    self.last_folder = Some(report.folder.clone());
                }
                if report.notes.is_empty() {
                    let text = format!("✔ Listo: {} archivo(s) guardados en {}", report.ok, report.folder.display());
                    self.say(Tone::Good, text);
                } else {
                    let tone = if report.ok > 0 { Tone::Warn } else { Tone::Bad };
                    let text = format!("Guardados: {}. Avisos:\n{}", report.ok, report.notes.join("\n"));
                    self.say(tone, text);
                }
                true
            }
        }
    }

    fn poll(&mut self) {
        let mut msgs = Vec::new();
        let mut gone = false;
        if let Some(rx) = &self.rx {
            loop {
                match rx.try_recv() {
                    Ok(m) => msgs.push(m),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        gone = true;
                        break;
                    }
                }
            }
        }
        let mut finished = false;
        for m in msgs {
            finished |= self.handle(m);
        }
        if finished || gone {
            self.rx = None;
            self.saving = false;
            if gone && !finished {
                self.say(Tone::Bad, "La tarea se interrumpió de forma inesperada.");
            }
        }
    }

    /// Muestra el contenido de un archivo encontrado.
    fn show_bytes(&mut self, ctx: &egui::Context, ext: &str, name: &str, data: &[u8]) {
        self.image = None;
        self.preview = match ext {
            "jpg" | "jpeg" | "png" => match image::load_from_memory(data) {
                Ok(img) => {
                    let img = img.thumbnail(500, 300).to_rgba8();
                    let size = [img.width() as usize, img.height() as usize];
                    let pixels = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
                    self.image = Some(ctx.load_texture("vista", pixels, Default::default()));
                    name.to_string()
                }
                Err(_) => "La imagen está dañada o incompleta.".into(),
            },
            "zip" | "docx" | "xlsx" | "pptx" => format!("Dentro hay:\n{}", carve::zip_names(data).join("\n")),
            _ => {
                let head = &data[..data.len().min(4000)];
                if head.is_empty() || head.iter().all(|&b| b == 0) {
                    "El archivo está vacío (todo ceros): el disco ya borró su contenido.".into()
                } else if head.contains(&0) {
                    "Sin vista previa: recupéralo y ábrelo.".into()
                } else {
                    String::from_utf8_lossy(head).into_owned()
                }
            }
        };
    }

    fn preview_entry(&mut self, i: usize, ctx: &egui::Context) {
        self.preview_open = true;
        let entry = self.deleted[i].1.clone();
        let data = File::open(&self.source).and_then(|mut f| ntfs::read(&mut f, &entry, 8 << 20));
        match data {
            Ok(d) => {
                let ext = entry.name().rsplit('.').next().unwrap_or("").to_lowercase();
                self.show_bytes(ctx, &ext, entry.name(), &d);
            }
            Err(e) => {
                self.image = None;
                self.preview = format!("No se pudo leer: {e}");
            }
        }
    }

    fn preview_item(&mut self, i: usize, ctx: &egui::Context) {
        self.preview_open = true;
        let item = self.items[i].1.clone();
        let data = File::open(&self.source).and_then(|mut f| carve::read(&mut f, &item));
        match data {
            Ok(d) => self.show_bytes(ctx, item.ext, &item.name(), &d),
            Err(e) => {
                self.image = None;
                self.preview = format!("No se pudo leer: {e}");
            }
        }
    }

    /// Abre el explorador de Windows para elegir la carpeta y deduce el disco solo.
    fn pick_folder(&mut self) {
        let Some(dir) = rfd::FileDialog::new().set_title("Elige la carpeta donde estaba el archivo").pick_folder()
        else {
            return;
        };
        let dir = dir.canonicalize().unwrap_or(dir);
        let dir = PathBuf::from(dir.to_string_lossy().trim_start_matches(r"\\?\"));
        let best = self
            .disks
            .iter()
            .enumerate()
            .filter(|(_, d)| dir.starts_with(&d.mount))
            .max_by_key(|(_, d)| d.mount.as_os_str().len())
            .map(|(i, d)| (i, dir.strip_prefix(&d.mount).map(|p| p.to_string_lossy().into_owned())));
        match best {
            Some((i, Ok(rel))) => {
                self.selected = Some(i);
                self.folder_rel = rel.replace('/', "\\");
                self.folder = Some(dir);
                self.clear();
            }
            _ => self.say(Tone::Bad, "No pude saber a qué disco pertenece esa carpeta."),
        }
    }

    fn step_where(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("1. ¿Dónde estaba el archivo?").strong());
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.whole_disk, false, "En una carpeta");
            ui.radio_value(&mut self.whole_disk, true, "En todo el disco");
        });
        if self.whole_disk {
            ui.horizontal(|ui| {
                let current = match self.selected {
                    Some(i) => self.disks[i].label.clone(),
                    None => "Elige un disco...".to_string(),
                };
                egui::ComboBox::from_id_salt("disco").width(330.0).selected_text(current).show_ui(ui, |ui| {
                    for (i, d) in self.disks.iter().enumerate() {
                        ui.selectable_value(&mut self.selected, Some(i), &d.label);
                    }
                });
                if ui.button("Actualizar").clicked() {
                    self.disks = list_disks();
                    self.selected = None;
                    self.clear();
                }
            });
        } else {
            ui.horizontal(|ui| {
                if ui.add(big("Elegir carpeta...")).clicked() {
                    self.pick_folder();
                }
                match &self.folder {
                    Some(f) => {
                        ui.label(f.display().to_string());
                    }
                    None => {
                        ui.weak("Aún no elegiste ninguna carpeta");
                    }
                }
            });
        }
    }

    fn step_search(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.label(egui::RichText::new("2. ¿Cómo se llamaba? (opcional)").strong());
        let edit = egui::TextEdit::singleline(&mut self.name)
            .hint_text("ej: main.cpp   (vacío = todos los borrados)")
            .desired_width(f32::INFINITY);
        let r = ui.add(edit);
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let ready = self.selected.is_some() && (self.whole_disk || self.folder.is_some());
        if ui.add_enabled(ready, big("Buscar archivos borrados")).clicked() || (enter && ready) {
            self.start_names(ctx.clone());
        }
        if !ready {
            ui.weak(if self.whole_disk { "Primero elige un disco." } else { "Primero elige la carpeta." });
        }
        ui.add_space(4.0);
        egui::CollapsingHeader::new("Búsqueda profunda (si no apareció arriba)").show(ui, |ui| {
            ui.label("Revisa el disco por dentro sin importar la carpeta. Es lento (puede tardar varios minutos).");
            ui.checkbox(&mut self.all_text, "Buscar también texto y código (si no, solo fotos, PDF y zip)");
            ui.horizontal(|ui| {
                ui.label("Palabra que había dentro (opcional):");
                ui.add(egui::TextEdit::singleline(&mut self.word).desired_width(f32::INFINITY));
            });
            ui.checkbox(&mut self.only_free, "Solo espacio libre: más rápido y sin archivos que no están borrados (solo NTFS)");
            let disk_ok = self.selected.is_some();
            if ui.add_enabled(disk_ok, big("Escanear a fondo")).clicked() {
                self.start_content(ctx.clone());
            }
            if !disk_ok {
                ui.weak("Elige primero una carpeta o un disco.");
            }
        });
    }

    fn recover_row(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, busy: bool, marked: usize) {
        ui.horizontal(|ui| {
            let button = big(&format!("Recuperar seleccionados ({marked})"));
            if ui.add_enabled(!busy && marked > 0, button).clicked() {
                self.recover(ctx.clone());
            }
            if let Some(folder) = &self.last_folder {
                if ui.button("Abrir carpeta").clicked() {
                    open_folder(folder);
                }
            }
        });
    }

    fn names_list(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, busy: bool) {
        ui.label(egui::RichText::new("3. Marca lo que quieres recuperar").strong());
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.hide_system, "Ocultar archivos de Windows y programas");
            ui.checkbox(&mut self.hide_lost, "Ocultar los ya sobrescritos");
        });
        let shown: Vec<usize> = (0..self.deleted.len())
            .filter(|&i| {
                let e = &self.deleted[i].1;
                (!self.hide_system || !ntfs::is_system(&e.path)) && (!self.hide_lost || !e.lost())
            })
            .collect();
        ui.horizontal(|ui| {
            ui.label(format!("Mostrando {} de {}", shown.len(), self.deleted.len()));
            if ui.button("Marcar todos").clicked() {
                for &i in &shown {
                    self.deleted[i].0 = true;
                }
            }
            if ui.button("Quitar marcas").clicked() {
                for x in self.deleted.iter_mut() {
                    x.0 = false;
                }
            }
        });
        let marked = self.deleted.iter().filter(|x| x.0).count();
        self.recover_row(ui, ctx, busy, marked);
        ui.weak("✔ intacto   ⚠ en parte sobrescrito   ✖ perdido   ? no se pudo saber");
        let mut view = None;
        let row = ui.spacing().interact_size.y;
        let height = (ui.available_height() * 0.72).clamp(220.0, 520.0);
        egui::Frame::group(ui.style()).show(ui, |ui| {
        egui::ScrollArea::vertical()
            .id_salt("nombres")
            .max_height(height)
            .auto_shrink([false, true])
            .show_rows(ui, row, shown.len(), |ui, rows| {
                for &i in &shown[rows] {
                    let (checked, e) = &mut self.deleted[i];
                    ui.horizontal(|ui| {
                        if ui.small_button("Ver").clicked() {
                            view = Some(i);
                        }
                        let (mark, color) = match e.overwritten {
                            Some(0) => ("✔", GOOD),
                            Some(p) if p >= 100 => ("✖", BAD),
                            Some(_) => ("⚠", WARN),
                            None => ("?", GRAY),
                        };
                        ui.colored_label(color, mark);
                        ui.checkbox(checked, egui::RichText::new(format!("{}   ({})", e.path.join("\\"), size_text(e.size))).size(15.0));
                    });
                }
            });
        });
        if let Some(i) = view {
            self.preview_entry(i, ctx);
        }
    }

    fn items_list(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, busy: bool) {
        ui.label(egui::RichText::new("3. Marca lo que quieres recuperar").strong());
        ui.horizontal_wrapped(|ui| {
            ui.label("Mostrar:");
            for t in ["", "jpg", "png", "pdf", "zip", "txt"] {
                let text = if t.is_empty() { "todos" } else { t };
                ui.selectable_value(&mut self.kind_filter, t.to_string(), text);
            }
        });
        ui.horizontal(|ui| {
            ui.label("Filtrar:");
            ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("palabra del texto o nombre dentro del zip"));
        });
        let search = self.search.to_lowercase();
        let shown: Vec<usize> = (0..self.items.len())
            .filter(|&i| self.kind_filter.is_empty() || self.items[i].1.ext == self.kind_filter)
            .filter(|&i| self.items[i].1.info.to_lowercase().contains(&search))
            .collect();
        ui.horizontal(|ui| {
            ui.label(format!("Mostrando {} de {}", shown.len(), self.items.len()));
            if ui.button("Marcar todos").clicked() {
                for &i in &shown {
                    self.items[i].0 = true;
                }
            }
            if ui.button("Quitar marcas").clicked() {
                for x in self.items.iter_mut() {
                    x.0 = false;
                }
            }
        });
        let marked = self.items.iter().filter(|x| x.0).count();
        self.recover_row(ui, ctx, busy, marked);
        let mut view = None;
        let row = ui.spacing().interact_size.y;
        let height = (ui.available_height() * 0.72).clamp(220.0, 520.0);
        egui::Frame::group(ui.style()).show(ui, |ui| {
        egui::ScrollArea::vertical()
            .id_salt("items")
            .max_height(height)
            .auto_shrink([false, true])
            .show_rows(ui, row, shown.len(), |ui, rows| {
                for &i in &shown[rows] {
                    let (checked, item) = &mut self.items[i];
                    let text = egui::RichText::new(format!("{}   {}   {}", item.name(), size_text(item.len as u64), item.info)).size(15.0);
                    ui.horizontal(|ui| {
                        if ui.small_button("Ver").clicked() {
                            view = Some(i);
                        }
                        ui.checkbox(checked, text);
                    });
                }
            });
        });
        if let Some(i) = view {
            self.preview_item(i, ctx);
        }
    }

    fn results(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, busy: bool) {
        match self.shown {
            Mode::Names if !self.deleted.is_empty() => self.names_list(ui, ctx, busy),
            Mode::Content if !self.items.is_empty() => self.items_list(ui, ctx, busy),
            _ => {
                ui.add_space(8.0);
                if self.searched {
                    ui.weak("No hay resultados que mostrar.");
                } else if !busy {
                    ui.weak("3. Aquí aparecerán los archivos encontrados para que marques los que quieres.");
                }
            }
        }
    }
}

impl App {
    /// Muestra la vista previa en una única ventana independiente de Windows.
    fn show_preview_window(&mut self, ctx: &egui::Context) {
        if self.preview_close.swap(false, Ordering::Relaxed) {
            self.preview_open = false;
        }

        if !self.preview_open {
            return;
        }

        let preview = self.preview.clone();
        let image = self.image.clone();
        let close_flag = self.preview_close.clone();
        let viewport_id = egui::ViewportId::from_hash_of("fenix-recover-file-preview");
        let builder = egui::ViewportBuilder::default()
            .with_title("Vista previa - Fenix Recover")
            .with_inner_size([760.0, 560.0])
            .with_min_inner_size([420.0, 300.0])
            .with_resizable(true);

        ctx.show_viewport_deferred(viewport_id, builder, move |preview_ctx, _class| {
            if preview_ctx.input(|input| input.viewport().close_requested()) {
                close_flag.store(true, Ordering::Relaxed);
            }

            egui::CentralPanel::default().show(preview_ctx, |ui| {
                ui.heading("Vista previa del archivo");
                ui.separator();
                egui::ScrollArea::both()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if let Some(texture) = &image {
                            ui.image(texture);
                        }
                        ui.label(&preview);
                    });
            });
        });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        // En Windows, pedir la maximización en el primer frame evita que la
        // ventana arranque con el estado maximizado aplicado antes de tiempo,
        // lo que podía dejarla pequeña en una esquina.
        if !self.maximized_on_start {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
            self.maximized_on_start = true;
        }
        self.poll();
        self.show_preview_window(ctx);
        let busy = self.rx.is_some();

        // El estado va siempre abajo y a la vista, para no perderse los avisos.
        egui::TopBottomPanel::bottom("estado").show(ctx, |ui| {
            ui.add_space(4.0);
            if busy {
                ui.horizontal(|ui| {
                    if !self.saving && ui.button("Detener").clicked() {
                        self.stop.store(true, Ordering::Relaxed);
                    }
                    ui.add(egui::ProgressBar::new(self.fraction()).show_percentage().animate(true));
                });
                if self.shown == Mode::Content && !self.saving {
                    ui.label(format!("Encontrados hasta ahora: {}", self.found.max(self.items.len())));
                }
            }
            let color = match self.tone {
                Tone::Info => ui.visuals().text_color(),
                Tone::Good => GOOD,
                Tone::Warn => WARN,
                Tone::Bad => BAD,
            };
            egui::ScrollArea::vertical().id_salt("estado").max_height(90.0).show(ui, |ui| {
                ui.colored_label(color, &self.status);
            });
            ui.add_space(4.0);
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Fenix Recover");
                ui.label("recupera archivos borrados de tu disco o USB");
            });
            ui.add_space(6.0);
            ui.add_enabled_ui(!busy, |ui| {
                self.step_where(ui);
                ui.add_space(6.0);
                self.step_search(ui, ctx);
            });
            ui.separator();
            self.results(ui, ctx, busy);
        });
    }
}

fn main() -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1000.0, 680.0])
        .with_min_inner_size([720.0, 520.0])
        .with_resizable(true)
        .with_fullscreen(false);
    if let Some(icon) = load_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(
        "Fenix Recover",
        options,
        Box::new(|cc| {
            cc.egui_ctx.set_zoom_factor(1.1);
            cc.egui_ctx.style_mut(|style| {
                style.spacing.item_spacing = egui::vec2(8.0, 8.0);
                style.spacing.button_padding = egui::vec2(12.0, 6.0);
            });
            Ok(Box::new(App::new()))
        }),
    )
}
