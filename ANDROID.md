# KuaEnigma2 RS para Android

APK **nativa** que habla directamente con el deco Enigma2. **No necesita servidor, Docker ni
Python**: no hay un KuaEnigma2 RS corriendo en un PC; la app usa OpenWebif y el stream del deco.

Esta edición es independiente de la versión Docker/Windows y tiene requisitos y funciones
distintas. Versión actual: **0.1.9** (`versionCode 10`).

## Requisitos

- Android **8 o superior**, ARM64 o ARMv7 (móvil, tablet o Android TV).
- Deco Enigma2 encendido y accesible, con **OpenWebif y stream en los puertos configurados en el deco**.
  Por defecto son **888** (webif) y **8001** (stream), pero pueden ser cualquier otro; la app permite
  indicarlos. El 8002 se usa como reserva si el puerto de stream principal no arranca.
- En la misma WiFi: basta la IP local del deco.
- Fuera de casa: **IP WAN o DDNS** y los **puertos del webif y del stream** abiertos/redirigidos en
  el router (los que tengas configurados; por defecto 888 y 8001, más 8002 si lo usas de reserva).
  Si el operador usa CGNAT, la WAN no funcionará; usa VPN.
- Internet para descargar la **EPG Koala de 7 días**. Sin Internet se puede ver la tele, pero no
  actualizar la guía múltiple.
- Permiso de ubicación **opcional**, solo para recordar el nombre de la WiFi de casa. Sin él,
  la detección local se hace probando la IP del deco.

## Instalación

1. Copia `KuaEnigma2RS-<versión>-android.apk` al dispositivo.
2. Permite instalar apps de origen desconocido y abre el APK.
3. En Android TV: «Send files to TV», USB o `adb install -r archivo.apk`.
4. Primera apertura: lee los requisitos, introduce IP local/WAN y puertos, pulsa
   **Probar conexión** y elige el **bouquet** de la lista que devuelve el deco.

El APK está firmado con un keystore de release. Para actualizar encima debe usarse el mismo
keystore; no se publica en el repositorio.

## Qué incluye

- Lista de canales del bouquet, buscador, filtro por sección y favoritos.
- **Móvil**: vídeo + faldón + lista debajo y botón para lista a pantalla completa.
- **Tablet**: lista fija a la izquierda y reproductor a la derecha.
- **Android TV**: rail lateral, foco D-pad, banner y lanzador Leanback.
- Reproducción directa con **LibVLC**: H.264, **MPEG-2 y AC-3 por software** en el dispositivo.
  Se prueban 8001 y después 8002 con un vigilante de 10 s.
- Selección de **pista de audio**.
- **EPG Múltiple** con guía Koala de 7 días: pestañas de día y franjas
  Todo/Mañana/Tarde/Noche/Madrugada; programar o quitar grabaciones de eventos futuros.
- Guía del canal actual y programación de grabaciones.
- Grabaciones del deco (carpeta raíz) y reproducción.
- Foto del fotograma actual.
- Ajustes de conexión y «Abrir en VLC».

## Lo que NO incluye respecto a Docker/Windows

- **No hay servidor web** ni Docker: no existe la interfaz web, la API HTTP ni el acceso desde
  otro navegador. La app es el cliente.
- **No hay transcodificación en servidor**: LibVLC decodifica por software. En 1080i consume
  batería y en dispositivos modestos puede haber tirones. Si un equipo no puede, «Abrir en VLC».
- **No hay multivisión.**
- **No hay ecualizador ni nivelador de volumen.**
- **No hay asistente de IA.**
- **No hay estudio de aspecto** (atmósferas, tipografías, transparencias): un solo tema oscuro.
- **No hay ajustes de desentrelazado, escalado ni relación de aspecto**; se usan los de LibVLC.
- La EPG múltiple es una **lista por día y franja**, no la rejilla temporal continua del servidor.
- Las grabaciones se listan solo en la carpeta raíz, sin navegar subcarpetas.
- No hay botón «Parar deco» remoto; se detiene la reproducción local.

## Seguridad

Abrir los puertos del webif y del stream a Internet expone el deco. La app no añade autenticación
al webif. Lo recomendable es **VPN (WireGuard/Tailscale)** o un **proxy HTTPS con autenticación**.
Si el webif tiene usuario y contraseña, la app los usa para las peticiones y el vídeo.

## Compilar

```bash
cd android
gradle :app:assembleRelease
# APK: app/build/outputs/apk/release/app-release.apk
```

Requiere **JDK 17** y **Android SDK 35**. El APK universal incluye `arm64-v8a` y `armeabi-v7a`
(no x86 de emuladores). No se versionan el keystore, `local.properties` ni los directorios de
build.
