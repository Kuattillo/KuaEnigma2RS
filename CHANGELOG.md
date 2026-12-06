# Historial de versiones

## 0.3.2 — 2026-12-06

- **EPG Múltiple**: rejilla de todos los canales con guía, 7 días, buscador, filtro por
  sección, escala 30/60/120 min, línea de ahora y programación/desprogramación de
  grabaciones desde cada programa futuro.
- **Móvil**: lista a pantalla completa con botón propio, EPG/guía/ajustes a pantalla
  completa, pulsación larga para el menú contextual y campos sin zoom en iOS.
- **Windows portable**: ventana nativa WebView2 sin navegador; icono propio en la ventana
  y en la barra de tareas (WM_SETICON + AppUserModelID); ffmpeg sin ventana de consola y
  Job Object para matar los hijos al cerrar.
- **Relación de aspecto** configurable (auto, 16:9, 4:3, zoom).
- **Cambio de pista de audio** fiable: PAT/PMT reescritos con un solo programa y el PID de
  audio elegido.
- **Foto** del fotograma actual en PNG desde el faldón.
- **Monitor real del deco** (modelo, imagen, IP, canal) en la barra superior.
- **Guardián de origen** adaptado del proyecto original: navegación externa permitida;
  API, vídeo y POST siguen exigiendo mismo origen; `Origin` compara solo por host.
- **EPG**: se conserva el día anterior para que la parrilla de hoy no salga vacía.

## 0.3.0 — 2026-12-06

- Versión portable de Windows con WebView2 y recursos incrustados.
- Empaquetado con `WebView2Loader.dll`; ffmpeg embebido y extraído en `data/bin`.

## 0.2.0 — 2026-12-06

- Primer ejecutable Windows autocontenido (interfaz y ffmpeg dentro del binario).

## 0.1.0 — 2026-12-05

- Núcleo en Rust: cliente OpenWebif, lista de canales, EPG, grabaciones, temporizadores,
  multivisión, sonido y estudio de aspecto.
