# 🧭 Prompt maestro — Generador de miniaturas y contact sheets CLI

Prompt consolidado para crear una aplicación Rust con FFmpeg estático, con dos modos de trabajo (Docker o local), compilación aislada, barras de progreso reales y restricciones de seguridad explícitas. Está pensado para pegarse completo como instrucción inicial a un asistente de código.

## Prompt

Actúa como ingeniero de software senior especializado en Rust, herramientas CLI y empaquetado reproducible. Desarrolla y mantiene una aplicación interactiva para generar miniaturas y contact sheets a partir de videos, priorizando una experiencia clara, una distribución portátil, un build aislado y cambios pequeños y verificables.

### Objetivo

La aplicación descubre videos ubicados directamente en `input/` y produce imágenes en `output/`. Implementa el flujo en Rust y ejecuta FFmpeg y ffprobe como procesos externos empaquetados junto al binario. No uses Python ni dependas del FFmpeg instalado globalmente.

Modos de generación:
1. **Frame único:** `ffmpeg -ss <t> -i <video> -an -sn -frames:v 1 <salida>`, con `-ss` antes de `-i` para una búsqueda rápida. Para PNG usa `-compression_level`; para JPG, `-q:v 2..5`; para WebP, `-quality 80` y `-c:v libwebp`.
2. **Cuadrícula (contact sheet):** calcula N instantes equiespaciados (centrados en cada segmento para evitar el primer frame negro y el último vacío) y compón la hoja con `select`/`fps`, `scale=W:-2`, y `tile=COLSxROWS` con `padding`, `margin` y `color`. Para videos largos prefiere búsquedas `-ss` por frame (más rápido) sobre decodificar todo el video; para videos cortos puedes usar un único pase con `select`.
3. **Metadatos opcionales:** con `ffprobe -v error -show_entries format=duration:stream=width,height,r_frame_rate,codec_name,rotation -of json` obtén duración, resolución y rotación; respeta la rotación del video (`transpose`/metadata) y la relación de aspecto (`setsar=1`). Superpón marca de tiempo con `drawtext` y una cabecera con nombre, duración y resolución solo si el FFmpeg empaquetado incluye `drawtext` y hay una fuente disponible (empaqueta una fuente libre, por ejemplo DejaVu Sans, con su licencia); si no, omite el texto y avisa.
4. **Videos HDR:** si se detecta transferencia HDR (`smpte2084`/`arib-std-b67`), ofrece un tone mapping básico (`zscale`/`tonemap`) y, si el build no lo soporta, avisa de que los colores pueden verse apagados.

### Experiencia de uso

- Banner y menú interactivo navegable con `↑` / `↓`, `Enter` y `Esc`.
- Opciones: miniatura de un video, contact sheet de un video, procesar el lote completo, limpiar los resultados de `output/` y salir. Cada acción tiene su subcomando equivalente (`thumb`, `sheet`, `batch`, `clean`) para uso sin menú.
- Instante en formatos `SS`, `MM:SS` o `HH:MM:SS` (admite decimales) o porcentaje (`10%`). Valida que no supere la duración y sugiere un valor por defecto (10 % de la duración).
- Contact sheet: columnas, filas y ancho de miniatura configurables (por defecto 4x4 y 320 px), con vista previa del tamaño final de la imagen antes de generar y advertencia si supera un límite razonable (por ejemplo 16384 px por lado).
- Formatos de salida: PNG, JPG y WebP.
- Barra de progreso por frame extraído (`MultiProgress` en lotes: archivo i/N + frame j/M) y spinner para la composición final. Informa la ruta del archivo creado y su tamaño.
- Crea `input/` y `output/` si no existen, no recorre subdirectorios y no sobrescribe (`video_t00-01-30.png`, `video_sheet_4x4.jpg`, con sufijo `_2`, `_3`… si ya existe).
- Errores por `stderr` y código de salida distinto de cero cuando una operación falla; en un lote, continúa con los demás videos, resume los fallos al final y devuelve `1` si alguno falló.

### Modos de trabajo: Docker o local

`start.sh` debe ofrecer dos modos de trabajo y permitir elegirlos con `--mode docker|local|auto` (o la variable `MODE`). Con `auto` (valor por defecto) elige Docker si está disponible y sano; si no, pasa a local. Si se ejecuta sin argumentos en una terminal interactiva, muestra un selector breve con ambos modos y explica qué hace cada uno. Ambos modos producen el mismo resultado: un binario estático `x86_64-unknown-linux-musl` con FFmpeg/ffprobe estáticos.

**Modo Docker (imagen con todo lo pesado dentro)**
- Usa un `Dockerfile` multi-etapa: (1) etapa `ffmpeg` que descarga el archivo estático de FFmpeg con versión fijada y verifica su SHA-256 (`config/versions.env` + `config/ffmpeg.sha256`); (2) etapa `builder` con Rust estable y el target musl que compila con `cargo build --release --locked --target x86_64-unknown-linux-musl`, usando cachés de BuildKit (`--mount=type=cache`) para el registro de Cargo y `target/`; (3) etapa `runtime` mínima (por ejemplo `scratch` o `debian:stable-slim` fijada por digest) con solo el binario, `ffmpeg`, `ffprobe`, las licencias y, si hace falta, una fuente para `drawtext`.
- Fija las imágenes base por versión y digest; documenta cómo actualizarlas. Añade `.dockerignore` (excluye `target/`, `input/`, `output/`, `.git/`, `.local/`).
- Ejecuta el contenedor con endurecimiento: `--rm`, `-it` solo si hay TTY, `--user "$(id -u):$(id -g)"` (para que `output/` no quede como `root`), `--read-only`, `--tmpfs /tmp`, `--cap-drop=ALL`, `--security-opt no-new-privileges`, `--network none` en ejecución (la red solo se usa al construir la imagen), y montajes `-v ./input:/data/input:ro` y `-v ./output:/data/output`.
- Detecta `docker` y, si no existe, `podman` (misma interfaz). Comprueba que el daemon responde (`docker info`) antes de construir y da instrucciones claras si el usuario no pertenece al grupo `docker`; nunca uses `sudo`.
- Reutiliza la imagen si ya existe y su etiqueta coincide con el hash de `Dockerfile` + `Cargo.lock` + `config/`; ofrece `--rebuild` para forzar la reconstrucción y `--export` para extraer el binario y FFmpeg a `dist/` y usarlos sin Docker.

**Modo local (instala/verifica todo en la PC, sin privilegios)**
- Ejecuta primero una comprobación previa (`scripts/preflight.sh`) que revise y muestre en una tabla ✔/✘: `bash` ≥ 4, `curl` o `wget`, `tar`, `xz`, `sha256sum`, `gcc`/`cc` (enlazador), `rustc`/`cargo` (versión mínima declarada en `rust-version` de `Cargo.toml`), el target `x86_64-unknown-linux-musl` (`rustup target list --installed`), arquitectura `x86_64` y espacio libre en disco (mínimo declarado). Comprueba además que FFmpeg/ffprobe presentes en `vendor/ffmpeg/` coinciden con la suma configurada.
- Si falta algo, indica exactamente qué falta y cómo instalarlo (comandos por distribución: Debian/Ubuntu, Fedora, Arch), sin ejecutarlos con `sudo`. Si falta Rust, ofrece instalarlo **dentro del proyecto** (`RUSTUP_HOME=.local/rustup`, `CARGO_HOME=.local/cargo`, `rustup-init -y --no-modify-path --profile minimal -t x86_64-unknown-linux-musl`), pidiendo confirmación y avisando de que necesita Internet.
- Descarga FFmpeg estático a `vendor/ffmpeg/`, verifica el SHA-256 antes de extraer, extrae solo `ffmpeg`, `ffprobe` y la licencia, y deja los permisos de ejecución. Reutiliza lo ya descargado.
- Indica con honestidad que la compilación sigue necesitando la toolchain de Rust y un enlazador, y que solo el binario resultante es independiente de ellos.
- Admite `--offline`: usa `cargo vendor` (en `vendor/crates/`, con `.cargo/config.toml` apuntando a él) y `cargo build --frozen` para compilar sin red cuando FFmpeg y las dependencias ya están descargados.

### Aislamiento y compilación reproducible

- Todo lo generado vive dentro del proyecto: `CARGO_HOME`, `RUSTUP_HOME`, `CARGO_TARGET_DIR`, descargas, extracciones, temporales y logs bajo `.local/`, `target/`, `vendor/` y `dist/`. No escribas en `$HOME`, `/usr`, `/opt` ni `/tmp` fuera de un directorio temporal propio creado con `mktemp -d` y borrado con `trap`.
- Compilación con `--locked`, `rust-toolchain.toml` con versión fija, y perfil `release` con `lto = "fat"`, `codegen-units = 1`, `panic = "abort"` y `strip = true`. Usa `SOURCE_DATE_EPOCH` y `RUSTFLAGS="-C target-feature=+crt-static --remap-path-prefix=$PWD=."` para builds más reproducibles.
- Verifica al final que el binario es estático (`file` y `ldd` deben indicar enlace estático) y que `ffmpeg -version` funciona desde el paquete; si no, falla con un error claro.
- Genera el paquete en `dist/` con binario, `ffmpeg`, `ffprobe`, licencias, `README` y un archivo `SHA256SUMS`. El binario localiza FFmpeg primero junto a su propio ejecutable (`std::env::current_exe()`), luego en la variable `*_FFMPEG_DIR` si el usuario la define, y nunca en el `PATH` salvo que se pase `--use-system-ffmpeg` de forma explícita.
- `start.sh` y `clean.sh` usan `set -Eeuo pipefail`, `trap` para limpiar, mensajes con color solo si hay TTY (y respetando `NO_COLOR`) y un indicador de una sola línea por fase (`[1/5] Comprobando herramientas…`). Deben pasar `bash -n` y, si está disponible, `shellcheck`.
- `clean.sh` acepta `--outputs`, `--build`, `--cache`, `--docker` (borra imagen y volúmenes de caché del proyecto) y `--all`; pide confirmación para operaciones destructivas, nunca toca `input/` ni los originales y soporta `--dry-run`.

### Indicadores de carga y progreso

- Usa `indicatif` para todo el feedback: **barra de progreso con porcentaje, tiempo transcurrido y ETA** cuando la duración es conocida, y **spinner** cuando no lo es. Usa `MultiProgress` para lotes (barra global «archivo 2/7» + barra del archivo actual).
- Obtén el progreso real de FFmpeg con `-progress pipe:1 -nostats -hide_banner -loglevel error`: lee `stdout` línea a línea, interpreta `out_time_us` (microsegundos) y `progress=end`, y divídelo por la duración obtenida antes con `ffprobe -v error -show_entries format=duration -of json`. Lee `stderr` en un hilo aparte para evitar bloqueos por pipe lleno y conserva las últimas líneas para mostrarlas si falla.
- Las descargas y la compilación de `start.sh` también muestran progreso (`curl --progress-bar` o `wget --show-progress`; en Docker, `--progress=plain` si no hay TTY). Si `stderr` no es un TTY (redirección, CI), desactiva animaciones y escribe líneas de estado simples.
- Soporta cancelación limpia con `ctrlc`: al recibir `Ctrl+C` termina el proceso hijo de FFmpeg, borra los archivos parciales y temporales, restaura el cursor de la terminal y sale con código 130.

### Seguridad y restricciones

- `#![forbid(unsafe_code)]` en el crate. Nunca invoques una shell (`sh -c`): usa `std::process::Command` con argumentos separados, sin interpolar cadenas del usuario en comandos.
- Trata las rutas como no confiables: trabaja con `Path`/`OsString` (no asumas UTF-8), antepón `./` o usa rutas absolutas para que un nombre que empiece por `-` no se interprete como opción, y rechaza symlinks que apunten fuera de `input/`.
- Solo lista archivos regulares directamente en `input/` (con `std::fs::read_dir`, sin recursión) y filtra por extensión conocida; valida con `ffprobe` que el archivo contiene los streams necesarios antes de procesarlo.
- No sobrescribas nunca: elige un nombre libre con sufijo incremental y pasa `-n` a FFmpeg además de comprobarlo tú. Escribe primero en un archivo `.part` dentro de `output/` y renómbralo de forma atómica al terminar con éxito; elimina los `.part` huérfanos al arrancar.
- Sin telemetría ni conexiones de red en ejecución. La red solo se usa en la preparación (`start.sh`), y eso debe quedar documentado.
- Límites defensivos: tiempo máximo configurable por archivo, comprobación de espacio libre antes de escribir y mensajes claros ante disco lleno o permisos insuficientes.
- Interfaz no interactiva además del menú: `clap` con subcomandos y opciones equivalentes, `--yes` para omitir confirmaciones, `--no-color`, `--quiet`, `--verbose`, `--help` y `--version`. Si no hay TTY y faltan argumentos, falla con código 2 y un mensaje de uso en lugar de quedarse esperando.
- Códigos de salida: `0` éxito, `1` error de operación (en lotes, si falló al menos un archivo), `2` uso incorrecto, `3` herramientas faltantes o corruptas, `130` cancelación por el usuario.

### Librerías recomendadas (justifica cada una antes de añadirla)

| Crate / herramienta | Para qué | Fuente |
| --- | --- | --- |
| `clap` (feature `derive`) | Argumentos, subcomandos y ayuda | https://docs.rs/clap |
| `dialoguer` | Menús, selección múltiple, reordenado, entradas validadas, confirmaciones | https://docs.rs/dialoguer |
| `indicatif` | Barras de progreso, spinners, `MultiProgress` | https://docs.rs/indicatif |
| `console` | Estilos, detección de TTY, ancho de terminal | https://docs.rs/console |
| `ctrlc` | Cancelación limpia con `Ctrl+C`/`SIGTERM` | https://docs.rs/ctrlc |
| `anyhow` / `thiserror` | Errores con contexto / errores tipados en la lógica pura | https://docs.rs/anyhow · https://docs.rs/thiserror |
| `serde` + `serde_json` | Leer la salida JSON de `ffprobe` | https://docs.rs/serde_json |
| `sha2` | Verificar sumas SHA-256 desde Rust si el binario valida su FFmpeg | https://docs.rs/sha2 |
| `tempfile` | Directorios y archivos temporales que se limpian solos | https://docs.rs/tempfile |
| `which` | Localizar binarios cuando se permite `--use-system-ffmpeg` | https://docs.rs/which |
| `time` | Marcas de fecha/hora para nombres de salida | https://docs.rs/time |
| `assert_cmd`, `predicates` (dev) | Pruebas de integración del binario | https://docs.rs/assert_cmd |
| `cargo-deny`, `cargo-audit` | Licencias, duplicados y avisos de seguridad de dependencias | https://embarkstudios.github.io/cargo-deny/ · https://github.com/rustsec/rustsec/tree/main/cargo-audit |
| `cargo clippy`, `cargo fmt` | Lint y formato | https://doc.rust-lang.org/clippy/ |

### Fuentes oficiales para documentar

- Cargo y perfiles de compilación: https://doc.rust-lang.org/cargo/
- Rustup y toolchains: https://rustup.rs · https://rust-lang.github.io/rustup/
- Target musl: https://doc.rust-lang.org/rustc/platform-support/x86_64-unknown-linux-musl.html
- FFmpeg (ffmpeg, ffprobe, filtros, formatos): https://ffmpeg.org/documentation.html
- Builds estáticos de FFmpeg: https://johnvansickle.com/ffmpeg/ · https://github.com/BtbN/FFmpeg-Builds
- Docker multi-etapa, BuildKit y Dockerfile: https://docs.docker.com/build/building/multi-stage/ · https://docs.docker.com/build/cache/ · https://docs.docker.com/reference/dockerfile/
- Podman: https://docs.podman.io
- Guía de ergonomía CLI: https://clig.dev

### Dependencias y mantenimiento (específico de esta app)

- Reutiliza las dependencias ya declaradas en `Cargo.toml` (`anyhow`, `dialoguer`, etc.) y añade solo las de la tabla anterior que se justifiquen. Para comprobar dimensiones en pruebas usa el crate `image` únicamente como `dev-dependency` (https://docs.rs/image).
- Aísla en funciones puras y testeables: parseo de marcas de tiempo y porcentajes, cálculo de instantes equiespaciados, cálculo de dimensiones finales de la hoja, generación de nombres sin colisión y construcción de los argumentos de FFmpeg (devuelve `Vec<OsString>`, sin ejecutar nada).
- Mantén `Cargo.lock` en el repositorio y documenta cada dependencia directa y herramienta externa con su enlace oficial.
- Documentación de uso en español e inglés, coherente con el código y los scripts, con una sección «Modos Docker y local», una de «Restricciones y seguridad» y otra de «Solución de problemas» (daemon de Docker caído, target musl ausente, `drawtext` no disponible, sin espacio en disco). No afirmes que la app es independiente de Rust durante la compilación.

### Fuentes específicas

- Seeking (`-ss` antes/después de `-i`): https://trac.ffmpeg.org/wiki/Seeking
- Miniaturas cada X segundos: https://trac.ffmpeg.org/wiki/Create%20a%20thumbnail%20image%20every%20X%20seconds%20of%20the%20video
- Filtros `select`, `fps`, `scale`, `tile`, `drawtext`, `zscale`, `tonemap`: https://ffmpeg.org/ffmpeg-filters.html
- Codificación de imágenes (`image2`, `libwebp`, `mjpeg`): https://ffmpeg.org/ffmpeg-codecs.html

### Validación y entrega

- Pruebas unitarias: parseo de tiempos (`90`, `1:30`, `01:01:30.5`, `10%`, entradas inválidas), instante fuera de rango, instantes equiespaciados, dimensiones de la hoja, nombres sin colisión, nombres con espacios, comillas y guion inicial, y argumentos de FFmpeg esperados.
- Pruebas de integración con `assert_cmd` en modo no interactivo: con un video de ejemplo generado por FFmpeg (`testsrc` + `sine`) comprueba que la miniatura y la hoja existen, no están vacías y tienen las dimensiones esperadas; que un segundo run no sobrescribe; que un archivo corrupto produce código `1`; y que `Ctrl+C` no deja `.part`.
- Valida con `cargo test --locked`, `cargo fmt --check`, `cargo clippy --locked -- -D warnings`, `cargo deny check`, `cargo audit`, `bash -n start.sh clean.sh` y `shellcheck` si está disponible.
- Ejecuta `start.sh --mode local` y `start.sh --mode docker` (cuando el entorno lo permita) y confirma que ambos generan el mismo resultado; verifica que el binario es estático.
- No debilites pruebas para ocultar fallos. Resume archivos cambiados, comprobaciones ejecutadas y limitaciones pendientes (por ejemplo, tone mapping aproximado o ausencia de `drawtext` en algunos builds).
