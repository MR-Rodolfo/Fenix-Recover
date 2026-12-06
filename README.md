<div align="center">

# Fenix Recover

<a href="https://github.com/MR-Rodolfo/Fenix-Recover/releases/tag/Fenix-Recover">Releases</a>


<a href="https://fenixrecover.vercel.app/">Pagina Web</a>

**Recupera archivos borrados de tu disco o USB en Windows.**  
Elige la carpeta, pulsa Buscar y marca lo que quieres recuperar.

![Windows](https://img.shields.io/badge/Windows-NTFS-blue)
![Rust](https://img.shields.io/badge/hecho%20en-Rust-orange)
![Licencia](https://img.shields.io/badge/licencia-MIT-green)

</div>

---

## Importante: ejecútalo como administrador

Fenix Recover necesita permisos de administrador para leer directamente el disco.

- Al abrir el programa, Windows puede mostrar el aviso de **Control de cuentas de usuario**. Pulsa **Sí**.
- Si no aparece el aviso y recibes un error de acceso denegado, cierra el programa y vuelve a abrirlo con clic derecho → **Ejecutar como administrador**.
- El ejecutable generado por el compilador solicita estos permisos automáticamente.

## Qué hace

- **Búsqueda por carpeta:** elige una carpeta desde el explorador de Windows para revisar los archivos borrados de esa ubicación.
- **Búsqueda en todo el disco:** permite revisar el disco completo.
- **Recuperación con nombre y ruta original:** para archivos encontrados mediante el sistema NTFS.
- **Estado de recuperación:** indica si el archivo parece intacto (✔), parcialmente sobrescrito (⚠), perdido (✖) o si no se pudo determinar (?).
- **Vista previa:** permite revisar fotos, textos y contenido de archivos ZIP antes de recuperarlos.
- **Búsqueda profunda:** puede localizar JPG, PNG, PDF, ZIP y archivos de texto o código por su contenido.
- **Lectura del disco de origen:** el programa no guarda los archivos recuperados en el disco que está examinando.

## Cómo se usa

1. Abre `Fenix-Recover.exe` como administrador.
2. En el paso 1, selecciona **En una carpeta** y pulsa **Elegir carpeta...**, o selecciona **En todo el disco**.
3. En el paso 2, escribe el nombre del archivo si lo recuerdas. Este campo es opcional.
4. Pulsa **Buscar archivos borrados**.
5. Revisa los resultados y utiliza **Ver** para comprobar el contenido cuando haya vista previa disponible.
6. Marca los archivos que quieras recuperar y pulsa **Recuperar seleccionados**.
7. Elige una ubicación de destino. Es recomendable guardar los archivos en otro disco o USB.

Los archivos recuperados se guardan en una carpeta llamada `recuperados`. El botón **Abrir carpeta** permite acceder a ella.

## Consejos para aumentar las posibilidades de recuperación

- **Guarda lo recuperado en otro disco o USB.** No lo guardes en el mismo disco que estás examinando, porque podrías sobrescribir otros archivos que intentas recuperar.
- **Deja de utilizar el disco cuanto antes** después de borrar algo accidentalmente.
- Revisa también la Papelera de reciclaje, la papelera de OneDrive o Drive y las Versiones anteriores de Windows.

## Límites conocidos

- Si los datos fueron sobrescritos por otros archivos, puede que ya no sea posible recuperarlos.
- En unidades SSD, TRIM puede hacer que los datos eliminados dejen de estar disponibles.
- La búsqueda por nombre y ruta original depende del sistema de archivos NTFS.
- En unidades FAT32 o exFAT se debe utilizar la búsqueda profunda; sus resultados pueden ser más limitados.
- Los archivos comprimidos o cifrados mediante funciones de NTFS pueden no recuperarse por nombre.
- No se garantiza la recuperación: las posibilidades dependen del estado del disco y del uso que haya tenido después del borrado.

## Compilar en Windows

### Requisitos

- [Rust](https://www.rust-lang.org/tools/install).
- [MSYS2](https://www.msys2.org/) con GCC y `windres`. Se recomienda el entorno **UCRT64**.

En la terminal UCRT64 de MSYS2, instala las herramientas necesarias con:

```bash
pacman -S --needed mingw-w64-ucrt-x86_64-gcc mingw-w64-ucrt-x86_64-binutils
```

Asegúrate de que Rust esté instalado y disponible desde PowerShell.

### Comando para compilar

Abre PowerShell en la carpeta principal del proyecto, donde están `Cargo.toml` y `compilar.ps1`, y ejecuta:

```powershell
powershell -ExecutionPolicy Bypass -File .\compilar.ps1
```

También puedes ejecutar el script directamente desde esa misma carpeta:

```powershell
.\compilar.ps1
```

El script detecta MSYS2 UCRT64 o MinGW64, instala el target de Rust para Windows GNU si hace falta y compila la versión optimizada.

Al terminar, el ejecutable estará aquí:

```text
dist\Fenix-Recover.exe
```

Abre ese `.exe` como administrador.

## ¿De dónde sale el icono?

**No tienes que buscar ni llamar manualmente a ningún archivo `.ico`.** El icono se dibuja desde código Rust en `iconart.rs`:

- `iconart.rs` contiene el dibujo y genera las imágenes del icono.
- `build.rs` llama a `iconart::make_ico(...)`, crea el `.ico` durante la compilación y lo incrusta en el ejecutable de Windows.
- `src/main.rs` incluye el mismo módulo con `#[path = "../iconart.rs"]` y utiliza `iconart::render(...)` para mostrar el icono en la ventana.

Por eso no hace falta una carpeta `assets` ni un archivo `icon.ico` externo. **Conserva `iconart.rs` en la carpeta principal del proyecto**; tanto `build.rs` como `src/main.rs` lo necesitan. Si lo renombras o lo mueves, tendrás que actualizar esas rutas en el código.

## Estructura del proyecto

| Archivo | Función |
| --- | --- |
| `src/main.rs` | Interfaz gráfica y flujo principal de la aplicación |
| `src/ntfs.rs` | Lectura de la tabla de archivos NTFS y búsqueda por nombre |
| `src/carve.rs` | Búsqueda profunda por contenido |
| `iconart.rs` | Dibujo del icono y generación de imágenes |
| `build.rs` | Genera e incrusta el icono y el manifiesto de administrador |
| `compilar.ps1` | Compila para Windows GNU y copia el ejecutable a `dist` |
| `Cargo.toml` | Configuración del proyecto y dependencias de Rust |

## Aviso

Utiliza Fenix Recover únicamente en discos y archivos tuyos o para los que tengas autorización. El programa se proporciona tal cual, sin garantías. Consulta el archivo `LICENSE`.

## Licencia

[MIT](LICENSE) © 2026 MR Rodolfo
