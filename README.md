# Lector PDF y EPUB Rápido (`pdf-reader`)

Lector de documentos ultrarrápido, ligero y autónomo escrito en Rust (`eframe`/`egui` + `pdfium-render` + `epub`), disponible para **Windows** y **Android**.

## Lo conseguido hasta ahora (`v0.1.0`)

### Versión Windows (`pdf-reader.exe`)
- **Ejecutable único y autónomo**: sin consola (`#![windows_subsystem = "windows"]`), con `pdfium.dll` incrustada vía `include_bytes!`.
- **Interfaz minimalista**: ventana sin bordes (`with_decorations(false)`), arrastrable con el ratón, menú oculto por defecto (`Esc`).
- **Icono futurista incrustado**: icono `.ico` multirresolución (16 a 256 px) incrustado en el binario mediante `build.rs` (usando `rc.exe` del Windows SDK, sin dependencias externas) + `assets/icon.png` en la ventana y barra de tareas.
- **Soporte PDF**: apertura por argumento de línea de comandos, arrastrar y soltar, o diálogo de archivo (`rfd`); ajuste automático al ancho, zoom (`Shift + rueda` o botones) y navegación (`⬆`/`⬇`/`RePág`/`AvPág`/rueda).
- **Soporte EPUB (`src/epub_reader.rs`)**: lectura de capítulos en orden, encabezados y párrafos limpios de HTML/entidades, navegación por capítulos (`RePág`/`AvPág`), ajuste de tamaño de fuente (`A-`/`A+` y `Shift + rueda`) y **modo noche / modo día** (`N` o botón).
- **Atajos de teclado**:
  - `Esc`: mostrar/ocultar menú
  - `➡`: maximizar/restaurar ventana
  - `⬅`: minimizar ventana
  - `0` / `Ctrl+Q`: cerrar
  - `⬆` / `⬇` / `RePág` / `AvPág` / rueda: pasar página (PDF) o capítulo (`RePág`/`AvPág` en EPUB)
  - `Shift + rueda`: zoom (PDF) o tamaño de fuente (EPUB)
  - `N`: alternar modo noche / modo día (EPUB)

### Versión Android (`android/` → `pdf-reader-android.apk`)
- **APK nativo ARM64 (`arm64-v8a`)**: empaqueta `libpdf_reader_android.so`, `libpdfium.so` (PDFium ARM64) y el icono futurista (`android/res/mipmap-xxxhdpi/ic_launcher.png`).
- **Interfaz táctil**: barra superior con selector de archivos (`📂 Abrir` para `/sdcard/Download`, `/sdcard/Documents` y documentos de ejemplo), navegación de páginas/capítulos, zoom en PDF, ajuste de fuente y modo noche/día en EPUB.

## Compilación

### Windows
```powershell
cargo build --release
```

### Android (requiere target `aarch64-linux-android`, Android SDK/NDK, OpenJDK 17 y `cargo-apk`)
```powershell
cd android
cargo apk build --lib
```

## Posibles mejoras pendientes

### Prioridad alta
1. **Android — Selector nativo del sistema (SAF / Intents)**: integrar `ACTION_OPEN_DOCUMENT` y `ACTION_VIEW` para abrir cualquier `.pdf`/`.epub` desde el gestor de archivos, WhatsApp o correo sin depender de permisos de `/sdcard/`.
2. **Android — Firma de release (`keystore`) y optimización `--release`**: generar un APK firmado en modo `--release` (más ligero y rápido).
3. **PDF — Modo noche / inversión inteligente de colores**: opción para leer PDFs con fondo oscuro sin fatiga visual.
4. **Recordar posición de lectura**: guardar última página/capítulo, zoom y preferencias (fuente, modo noche) por archivo.

### Prioridad media
5. **Índice / tabla de contenidos (TOC)** y salto directo a página o capítulo.
6. **Búsqueda de texto (`Ctrl+F`)** dentro de PDFs y EPUBs.
7. **EPUB — Imágenes incrustadas y formato rico**: mostrar portadas/ilustraciones y estilos `<em>`/`<strong>` dentro de los párrafos.
8. **Gestos táctiles en Android**: *pinch-to-zoom* y deslizar izquierda/derecha para pasar página o capítulo.

### Prioridad baja
9. **Unificar código compartido** en un *workspace* Cargo para evitar duplicar `epub_reader.rs` entre Windows y Android.
10. **Script de asociación en Windows**: asociar `.pdf` y `.epub` automáticamente con el icono incrustado en `pdf-reader.exe`.
