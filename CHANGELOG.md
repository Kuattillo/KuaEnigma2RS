# Historial de versiones

## Android 0.1.9 — 2026-12-08

- Requisitos corregidos: **888 y 8001 son solo los valores por defecto**. La app acepta los
  puertos de webif y stream que tenga configurados el deco, y los WAN que se abran son esos.
- Avisos de la pantalla de requisitos y seguridad ajustados a puertos configurables.
- Incluye todo lo de 0.1.8 (EPG Múltiple Koala, bouquet tras prueba, LibVLC, móvil/tablet/TV).

## Android 0.1.8 — 2026-12-08

App nativa para Android que habla **directamente con el deco**, sin servidor ni Docker.

- Lista de canales, buscador, secciones y favoritos.
- Diseño adaptado a móvil (lista bajo el vídeo y a pantalla completa), tablet (dos paneles)
  y Android TV (rail lateral, Leanback y foco D-pad).
- Reproducción con **LibVLC**: H.264, MPEG-2 y AC-3 por software, con 8001 primero y 8002 de
  reserva (salto a los 10 s).
- Selector de **bouquet** leyendo los que devuelve el deco tras probar la conexión.
- **EPG Múltiple** con Koala de 7 días: pestañas de día, franjas Todo/Mañana/Tarde/Noche/Madrugada,
  sinopsis y programación/desprogramación de grabaciones futuras.
- Guía del canal, grabaciones, foto y «Abrir en VLC».
- **No incluye** multivisión, ecualizador, asistente de IA, estudio de aspecto, servidor web/API
  ni transcodificación en servidor. Requiere deco con Webif 888 y stream 8001 (y 8002 opcional).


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
