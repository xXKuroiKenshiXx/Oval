<p align="center">
  <img src="icons/128x128.png" width="96" alt="Oval X">
</p>

<h1 align="center">Oval X</h1>

<p align="center">
  Videos, audio, canales enteros y directos, desde una ventana ovalada.<br>
  Nativa, escrita en Rust, en español e inglés.
</p>

<p align="center">
  <a href="https://xxkuroikenshixx.github.io/Oval/"><b>Página web</b></a> ·
  <a href="https://github.com/xXKuroiKenshiXx/Oval/releases/latest"><b>Descargar</b></a>
</p>

<p align="center">
  <a href="docs/promo.mp4"><img src="docs/promo.jpg" width="800" alt="Ver el video de Oval X"></a>
</p>

## Qué hace

- **Enlace**: un video o su audio, con la calidad, el formato y los cuadros que elijas.
- **Canal**: buscá dentro de un canal y marcá solo los videos que querés.
- **Directo**: graba en tiempo real Twitch, Kick, YouTube y otros.
- **Mejora con IA opcional**: más resolución o más cuadros, con herramientas libres que se instalan solo si aceptás.
- **Extensión para el navegador**: clips, transcripción y miniatura. Ver [extension/README.md](extension/README.md).
- Más de mil sitios gracias a [yt-dlp](https://github.com/yt-dlp/yt-dlp). Los sitios cambian: algunos piden tu propia sesión.

## Descargar

Todo está en [Releases](https://github.com/xXKuroiKenshiXx/Oval/releases/latest):

| Sistema | Archivo | Se actualiza |
| --- | --- | --- |
| Windows 10/11 | `OvalX-x.y.z-windows-x64-setup.exe` o `-windows-x64.exe` (portable) | sola |
| Linux (cualquiera) | `OvalX-x.y.z-x86_64.AppImage` | sola |
| Flatpak | `OvalX-x.y.z-x86_64.flatpak` | `flatpak update` o instalando el nuevo |
| Debian, Ubuntu, Mint | `OvalX-x.y.z-amd64.deb` | instalando el nuevo |
| Fedora, openSUSE | `OvalX-x.y.z-x86_64.rpm` | instalando el nuevo |
| Arch | `oval-bin-x.y.z-1-x86_64.pkg.tar.zst` | instalando el nuevo |
| Void | `oval-x.y.z_1.x86_64.xbps` | instalando el nuevo |
| FreeBSD | `OvalX-x.y.z-freebsd-x86_64.pkg` | instalando el nuevo |
| Android 7+ | `Oval_0.5.5_android.apk` (interfaz anterior) | instalando el nuevo |
| Navegador | `OvalX-x.y.z-extension-chromium.zip` o `-firefox.zip` | |

```sh
sudo apt install ./OvalX-*-amd64.deb              # Debian, Ubuntu, Mint
sudo dnf install ./OvalX-*-x86_64.rpm             # Fedora
sudo pacman -U oval-bin-*.pkg.tar.zst             # Arch
xbps-rindex -a oval-*.xbps && sudo xbps-install --repository="$PWD" oval   # Void
sudo pkg add ./OvalX-*-freebsd-x86_64.pkg         # FreeBSD
flatpak install --user OvalX-*.flatpak            # Flatpak
chmod +x OvalX-*.AppImage                         # AppImage
```

En el primer arranque Oval baja yt-dlp y FFmpeg a su carpeta de datos y verifica sus sumas; usa el
FFmpeg del sistema si lo hay. En FreeBSD usa los paquetes `yt-dlp` y `ffmpeg`.

## Para una próxima versión

- Dailymotion, Rumble, Youku, Huya y Douyu (fallaron en las pruebas).
- Canales de PeerTube y Bilibili, y perfiles de Instagram sin cuenta.
- Interfaz nueva en Android, versiones para Apple y paquetes en repositorios oficiales.

Los videos protegidos con DRM no se van a soportar.

## Compilar

```sh
cd next/oval
cargo build --release
```

En Linux hacen falta `pkg-config`, `libfontconfig1-dev` y `libxkbcommon-dev`. El motor de descargas
(`src/`) lo comparte la app nueva con la anterior, que sigue sirviendo a Android e iOS.

Una etiqueta `vX.Y.Z` compila, prueba y publica todos los paquetes
([release.yml](.github/workflows/release.yml)).

## Aviso

Descarga y graba solo contenido que tengas derecho a guardar y respeta los términos de cada sitio.

## Licencia

[MIT](LICENSE). yt-dlp (Unlicense) y FFmpeg (GPL) se descargan aparte y mantienen sus licencias.
