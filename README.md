# KuaEnigma2 RS

Fork de **KuaEnigma2** reescrito en **Rust**: un visor web de los canales de un deco Enigma2
(Vu+, Zgemma, Dreambox…) con lista del bouquet, guía de 7 días, grabaciones, multivisión,
ecualizador y estudio de aspecto. Sin Node ni Python en producción: un binario y ffmpeg.

La premisa es el **consumo mínimo**: el vídeo se reenvía tal cual cuando el canal lo permite
(0 % de CPU), se copia sin recomprimir cuando solo hay que arreglar el audio, y solo se
transcodifica cuando no hay otra forma de que un navegador lo reproduzca.

## Dos ediciones distintas

| | Docker / Windows (servidor) | Android (APK) |
|---|---|---|
| Dónde corre | PC/NAS/mini-PC con Docker, o el `.exe` de Windows | En el propio móvil, tablet o TV |
| Necesita servidor | **Sí** (contenedor o ejecutable) | **No** |
| Cómo se usa | Navegador, o ventana WebView2 en Windows | App nativa |
| Vídeo | Directo, remux o **transcode con ffmpeg** en el servidor | **LibVLC decodifica por software**; sin transcode |
| Multivisión, ecualizador, IA, temas | Sí | **No** |
| Requisitos propios | Docker o Windows + ffmpeg | Android 8+, deco con webif y stream accesibles |

Son versiones independientes: el servidor va por **0.3.2** y la app Android por **0.1.9**.
La edición Android se documenta aparte en **[ANDROID.md](ANDROID.md)**.

## Funciones del servidor (Docker/Windows)

- **Lista de canales** del bouquet, con secciones en desplegable, buscador, favoritos y picons.
- **Reproductor MPEG-TS** (mpegts.js) con sondeo del PMT y tres caminos: directo, remux y transcode.
- **Pistas de audio** por idioma, con la española por defecto y memoria por canal. El servidor
  reescribe PAT/PMT para dejar un solo programa y el PID de audio elegido, de modo que ffmpeg
  no pueda confundir índices.
- **Relación de aspecto** ajustable: automática, 16:9, 4:3 o zoom 16:9.
- **Guía de 7 días** (XMLTV de Koala) por canal, con programación de grabaciones en el deco.
- **EPG Múltiple**: rejilla de todos los canales con guía, 7 días, buscador, filtro por sección,
  escala de 30/60/120 min y programación de grabaciones desde cada bloque futuro.
- **Grabaciones** del disco del deco, con carpetas y reproducción; **programadas** con borrado.
- **Grabar lo que está en emisión** desde el faldón.
- **Foto**: captura el fotograma actual del stream en PNG.
- **Multivisión 2×2**, diseños cuadrícula/foco y rotación del audio.
- **Sonido**: nivelador de volumen y ecualizador de 10 bandas, global o por canal.
- **Estudio de aspecto**: 11 atmósferas (incluidas claras), 6 tipografías, halo que sigue al
  puntero, luz de fondo y transparencia de interfaz de 25 a 100 %.
- **Asistente de IA** opcional (cualquier servidor compatible con OpenAI).
- **Parar el stream en el deco** para liberar el sintonizador.
- **Modo ahorro**: no transcodificar nunca; si un canal lo necesita, se avisa.
- **Caché local de picons** (7 días).
- **Móvil**: lista a pantalla completa con un botón, EPG y ajustes a pantalla completa,
  menú contextual por pulsación larga.
- **Windows**: ejecutable portable con ventana WebView2, sin navegador ni instalación.
- **Consumo a la vista**: RAM, streams activos y modo de vídeo.

## Docker

Imagen publicada en GHCR y también construible desde el repositorio:

```bash
cp .env.example .env       # edita E2_HOST y, si quieres, KUA_PORT
docker compose up -d --build
```

Abre `http://IP-del-servidor:8790`. El puerto se cambia con `KUA_PORT` en `.env`.
La imagen es `ghcr.io/kuattillo/kuaenigma2rs:latest` (también `:<versión>`).

## Android (APK directa al deco)

La APK **no usa servidor ni Docker**: habla directamente con OpenWebif y con el stream del deco.
Descarga el APK de la release **Android** y sigue [ANDROID.md](ANDROID.md).

Incluye lista adaptada a móvil/tablet/TV, LibVLC con decodificación software de MPEG-2/AC-3,
selector de bouquet tras probar la conexión, EPG Múltiple Koala de 7 días con días y franjas,
pistas de audio, grabaciones, temporizadores, foto y favoritos.

**No incluye** multivisión, ecualizador, asistente de IA, estudio de aspecto, servidor web/API ni
transcodificación en servidor. Requiere Android 8+, deco con webif y stream accesibles en los
puertos configurados (por defecto 888 y 8001) y, para WAN, abrir esos puertos o usar VPN.

## Windows 11 portable

Descarga el ZIP de la última **Release** y descomprímelo en una carpeta escribible.
Deben quedar juntos `KuaEnigma2RS.exe`, `WebView2Loader.dll` y `LEEME.txt`.
Doble clic abre una ventana WebView2 propia (sin navegador visible). Al cerrarla se
terminan el servidor, ffmpeg y los procesos de WebView2.

Para compilarlo tú mismo, `assets/ffmpeg.exe` no se versiona (110 MB, por encima del
límite de GitHub). Descárgalo con:

```powershell
powershell -ExecutionPolicy Bypass -File scripts/fetch-ffmpeg.ps1
cargo build --release
```

El `.exe` queda en `target/release/`. Copia a su lado `WebView2Loader.dll` desde
`target/release/build/webview2-com-sys-*/out/x64/`. Windows 11 ya incluye el runtime
de WebView2; si faltara, instala «Microsoft Edge WebView2 Runtime».

## Configuración

Todo se puede fijar por entorno o desde **Ajustes** en la propia interfaz. Lo que venga
por entorno queda bloqueado.

| Variable | Por defecto | Para qué |
|---|---|---|
| `KUA_PORT` | `8790` | puerto del servidor web |
| `KUA_HOST` | `0.0.0.0` | dirección de escucha |
| `KUA_DATA_DIR` | junto al ejecutable | canales, guía, ajustes y pistas |
| `E2_HOST` | — | IP o nombre del deco |
| `E2_PORT` | `888` | puerto de OpenWebif |
| `E2_STREAM_PORT` | `8001` | puerto de vídeo del deco |
| `E2_USER` / `E2_PASSWORD` | — | credenciales del webif, si las hay |
| `E2_BOUQUET` | `Movistar+ IPLUSHD` | bouquet de canales |
| `KUA_NO_WEBAPP` | — | en Windows, `1` abre el navegador en vez de la ventana |

## Cómo se decide el camino del vídeo

1. **Directo**: H.264 con una sola pista AAC. Se reenvía el TS sin tocarlo (CPU ~0 %).
2. **Remux**: H.264 con SPS+IDR al principio y audio no AAC. Se copia el vídeo y solo se
   convierte el audio (~3 % de CPU).
3. **Transcode**: MPEG-2, HEVC o flujos sin IDR. Es el caso habitual de Movistar: H.264 con
   varias pistas AC-3 y sin IDR al principio. Se recomprime a H.264/AAC.

El modo se puede forzar en **Ajustes ▸ Imagen y consumo** y el faldón indica cuál se usa.
El desentrelazado (`auto`/yadif/bwdif/off) y el remuestreo (lanczos/bicúbica/bilineal) se
aplican al remux y al transcode.

## API

`/api/channels` · `/api/status` · `/api/epg` · `/api/epg?id=` · `/api/epg/grid?from=&to=` ·
`/api/tracks?ref=&probe=1` · `/api/stop?ref=` · `/api/timers` · `/api/timers/delete` ·
`/api/recordings` · `/api/settings` · `/api/refresh` · `/api/ai` · `/api/stats` ·
`/stream?ref=&a=&q=low` · `/rec?file=&start=` · `/picon?ref=`

El servidor exige mismo origen para la API y el vídeo; una navegación de primer nivel desde
un enlace externo sí se permite, y `Origin` se compara solo por host para funcionar detrás
de un proxy HTTPS.

## Compilar y probar

```bash
cargo build --release      # Linux
cargo test                 # 28 pruebas
```

Para Windows desde Linux hace falta un toolchain MinGW (LLVM-MinGW) y:

```bash
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

## Créditos

- Proyecto original: **KuaEnigma2** (Python) de Kuattillo.
- Sistema de atmósferas inspirado en **PulseCore** (MediaScraper).
- Reproductor: [mpegts.js](https://github.com/xqq/mpegts.js) (Apache-2.0).
- Guía de Movistar+: XMLTV de **Koala**.

## Licencia

MIT. Ver [LICENSE](LICENSE).
