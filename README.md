<div align="center">

<img src="assets/icon.png" width="120" alt="Fenix Recover">

# Fenix Recover

**Recupera archivos borrados de tu disco o USB en Windows.**
Elige la carpeta, pulsa Buscar y marca lo que quieres de vuelta.

![Windows](https://img.shields.io/badge/Windows-NTFS-blue)
![Rust](https://img.shields.io/badge/hecho%20en-Rust-orange)
![Licencia](https://img.shields.io/badge/licencia-MIT-green)

</div>

---

## Importante: ejecútalo como administrador

Fenix Recover lee el disco "por dentro", y Windows solo permite eso a programas con permisos de administrador.

- Al abrir el programa, Windows muestra un aviso de **Control de cuentas de usuario**. Pulsa **Sí**.
- Si no aparece el aviso y sale un error de acceso denegado, cierra el programa y ábrelo con **clic derecho, Ejecutar como administrador**.
- Si lo ejecutas con `cargo run`, abre antes la terminal como administrador.

Sin permisos de administrador el programa no puede leer el disco y no encontrará nada.

## Qué hace

- **Búsqueda por carpeta:** eliges la carpeta con el explorador de Windows y solo se revisan los archivos borrados de ahí. También puedes buscar en todo el disco.
- **Recupera con su nombre y carpeta original** (discos NTFS).
- **Te dice si todavía hay esperanza:** cada archivo sale marcado como intacto (✔), en parte sobrescrito (⚠), perdido (✖) o desconocido (?).
- **Vista previa** de fotos, textos y del contenido de archivos zip antes de guardar.
- **Búsqueda profunda:** si el archivo no aparece por nombre, revisa el disco por dentro y encuentra fotos (JPG, PNG), PDF, zip y texto o código, incluso archivos muy chicos. Puedes buscar por una palabra que tenía el archivo.
- **Solo lee el disco.** Nunca escribe en el disco del que recuperas.
- Un solo `.exe`: el icono va incrustado, no necesita archivos aparte.

## Cómo se usa

1. Abre `fenix-recover.exe` **como administrador**.
2. Paso 1: elige **En una carpeta** y pulsa *Elegir carpeta...* (o cambia a **En todo el disco** y elige el disco).
3. Paso 2: escribe el nombre del archivo si lo recuerdas (es opcional) y pulsa **Buscar archivos borrados**.
4. Paso 3: marca lo que quieres. Usa **Ver** para comprobar que es el archivo correcto.
5. Pulsa **Recuperar seleccionados** y elige dónde guardarlo.

Lo recuperado se guarda en una carpeta llamada `recuperados`, y el botón **Abrir carpeta** te lleva directo.

### Para tener más suerte

- **Guarda en otro disco o USB**, nunca en el mismo del que recuperas: lo que guardes ahí puede sobrescribir lo que quieres recuperar.
- **Deja de usar el disco** apenas notes que borraste algo. Mientras más se use, más rápido se sobrescribe.
- Antes que nada, mira la **Papelera de reciclaje**, la papelera de OneDrive o Drive, y las *Versiones anteriores* de la carpeta.

## Límites que conviene saber

- Si otro archivo ya ocupó el lugar del borrado, **no se puede recuperar**. Fenix Recover te lo avisa con ✖.
- En discos **SSD**, el sistema suele borrar el contenido de verdad al eliminar un archivo (TRIM), así que el archivo puede salir vacío.
- La búsqueda por nombre y la recuperación con carpeta funcionan en discos **NTFS**. En otros formatos (por ejemplo FAT32 o exFAT en algunos USB) usa la búsqueda profunda.
- Archivos comprimidos o cifrados con las funciones de NTFS no se pueden recuperar con su nombre.
- No hay garantía de recuperar nada: depende de cuánto se haya usado el disco desde el borrado.

## Compilar

Necesitas [Rust](https://www.rust-lang.org/tools/install) para Windows con el compilador MSVC (el que `rustup` instala por defecto).

```
git clone https://github.com/MR-Rodolfo/Fenix-Recover.git
cd Fenix-Recover
cargo build --release
```

El programa queda en `target\release\fenix-recover.exe`. Ábrelo con doble clic (no con `cargo run`, salvo que la terminal sea de administrador).

El icono y el permiso de administrador se incrustan solos en el `.exe` al compilar (lo hace `build.rs`, sin herramientas extra). Solo funciona con el compilador MSVC. Con otro, la ventana sí muestra el icono, pero el `.exe` no.

Para correr las pruebas: `cargo test`.

## Estructura

| Archivo | Para qué sirve |
| --- | --- |
| `src/main.rs` | Interfaz (egui) y flujo de la app |
| `src/ntfs.rs` | Lee la tabla de archivos de NTFS: busca borrados con su nombre y carpeta, y revisa si ya fueron sobrescritos |
| `src/carve.rs` | Búsqueda profunda por contenido (fotos, PDF, zip y texto) |
| `build.rs` | Incrusta el icono y el permiso de administrador en el `.exe` |
| `assets/` | Icono de la app |

## Aviso

Úsalo solo en discos y archivos tuyos o con permiso de su dueño. El programa se entrega tal cual, sin garantías (ver `LICENSE`).

## Licencia

[MIT](LICENSE) © 2026 MR Rodolfo
