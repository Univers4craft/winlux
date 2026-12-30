<p align="center">
  <img src="integration/native/start.svg" alt="Logotipo Prisma de Winlux" width="96">
</p>

<h1 align="center">Winlux</h1>

<p align="center">
  <strong>Un sistema operativo basado en Linux que abre con un doble clic los programas creados para Windows (.exe): sin Wine, sin máquina virtual oculta, con un solo núcleo.</strong>
</p>

<p align="center">
  <a href="README.md">English</a> · <a href="README.fr.md">Français</a> · <b>Español</b> · <a href="README.it.md">Italiano</a> · <a href="README.de.md">Deutsch</a>
</p>

<p align="center">
  <a href="https://github.com/Univers4craft/winlux/releases/latest"><img src="https://img.shields.io/github/v/release/Univers4craft/winlux?label=%C3%BAltima%20versi%C3%B3n" alt="Última versión"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/licencia-GPL--3.0--or--later-blue" alt="Licencia GPL 3 o posterior"></a>
  <img src="https://img.shields.io/badge/runtime-Rust-orange" alt="Runtime escrito en Rust">
</p>

<p align="center">
  <a href="https://univers4craft.github.io/winlux/"><b>Sitio web y guía</b></a> ·
  <a href="https://github.com/Univers4craft/winlux/releases/latest"><b>Descargar la ISO</b></a> ·
  <a href="ROADMAP.md">Hoja de ruta (inglés)</a> ·
  <a href="CONTRIBUTING.md">Contribuir (inglés)</a> ·
  <a href="wiki/Home.md">Wiki</a>
</p>

<p align="center">
  <img src="docs/screenshots/desktop.jpg" alt="El escritorio de Winlux en modo oscuro, con el logotipo Prisma, el fondo aurora y la barra de tareas centrada" width="900">
</p>

> Este documento es la traducción al español del [README en inglés](README.md), que es la referencia. Las partes puramente técnicas (compilación, estructura del repositorio, uso del runtime solo) remiten a él.

---

## Contenido

1. [¿Qué es Winlux?](#qué-es-winlux)
2. [Hacia dónde va el proyecto](#hacia-dónde-va-el-proyecto)
3. [Capturas de pantalla](#capturas-de-pantalla)
4. [Principios del proyecto](#principios-del-proyecto)
5. [Estado actual](#estado-actual)
6. [Qué funciona hoy](#qué-funciona-hoy)
7. [Juegos y Steam](#juegos-y-steam)
8. [El núcleo Winlux y la plataforma](#el-núcleo-winlux-y-la-plataforma)
9. [Limitaciones conocidas](#limitaciones-conocidas)
10. [Instalar Winlux](#instalar-winlux)
11. [Actualizar](#actualizar)
12. [Más información](#más-información)

## ¿Qué es Winlux?

Winlux es un sistema operativo completo, distribuido como una **ISO instalable**, que reúne tres cosas:

1. **Un núcleo Linux real** con `apt` y `dpkg`. El software de Linux se instala y funciona como siempre.
2. **Una capa de compatibilidad con Windows escrita desde cero en Rust** (el *runtime* de Winlux). Carga directamente los ejecutables de Windows de 64 bits (PE32+) y 32 bits (PE32) y ofrece las DLL del sistema que esperan (`kernel32`, `user32`, `gdi32`, `ntdll`, `advapi32`, `ole32`, `ws2_32`, Direct3D…), reescritas sobre Linux.
3. **Un escritorio con una disposición familiar**: menú Inicio, barra de tareas, explorador de archivos, Configuración, pantalla de bloqueo y administrador de tareas, sin logotipos, fuentes, iconos ni sonidos de Microsoft.

**El objetivo**: quien está acostumbrado a Windows hace doble clic en un `.exe` esté donde esté (escritorio, memoria USB, Descargas) y simplemente se abre, mientras todo el sistema sigue siendo un Linux normal con acceso completo a sus archivos. Hay **un solo núcleo**: ninguna máquina virtual de Windows funciona en segundo plano y no hace falta ninguna licencia de Windows.

## Hacia dónde va el proyecto

Winlux quiere ser un sistema que se instala en un PC corriente sin dejar de usar los programas y juegos creados para Windows que ya se tienen. En concreto, el trabajo avanza hacia:

| Objetivo | Qué significa |
|---|---|
| **Todos los `.exe` se abren** | Cada programa probado se instala hasta el final y abre su primera ventana, hasta su pantalla de inicio de sesión si la tiene. Es la promesa de la **v0.3**, medida programa por programa en los bancos de pruebas. |
| **Juegos** | Los juegos de Windows arrancan desde su propio lanzador o desde el cliente de Steam para Windows, con Direct3D 9/11/12 y OpenGL traducidos por el proyecto. Los antitrampas en modo núcleo nunca se emularán. |
| **Una plataforma propia** | Winlux deja paso a paso su base Ubuntu: un **núcleo Winlux** (un Linux LTS configurado, compilado y empaquetado por el proyecto), sus propios repositorios de paquetes y claves de firma, **sin systemd** (Winlux tiene su propio init) y, más adelante, **su propio servidor gráfico**, que hablará primero el protocolo Wayland, manteniendo Xorg mientras tanto. Es un trabajo largo, estimado entre 9 y 17 meses, hecho de forma que el sistema siga siendo usable en cada etapa. |
| **Un escritorio totalmente Winlux** | La barra de tareas, el menú Inicio, el Explorador, la Configuración y las aplicaciones integradas son código del propio proyecto. Los componentes de XFCE usados hasta diciembre de 2026 ya no están en `master`. |
| **Rápido y ligero** | Los programas se abren en una fracción de segundo, el escritorio en reposo consume lo mínimo y cada optimización se mide antes y después. |
| **Nada oculto** | Solo cuentas locales, sin telemetría, sin navegador ni antivirus impuestos, cada descarga confirmada y verificada (SHA-256), y el rechazo como respuesta por defecto a cada solicitud de permiso. |

El plan detallado, con las incidencias detrás de cada punto, está en [ROADMAP.md](ROADMAP.md) (inglés).

## Capturas de pantalla

Salvo indicación contraria, estas capturas se tomaron entre el 18 y el 26 de diciembre de 2026 en los bancos de pruebas del proyecto, en máquinas virtuales Winlux construidas desde `master` o desde pull requests en pruebas (interfaz en francés, cuenta de prueba). Los programas y juegos de Windows son las versiones oficiales de sus editores.

### Escritorio

| | |
|---|---|
| <img src="docs/screenshots/start-menu.jpg" alt="Menú Inicio"><br>**Menú Inicio**: búsqueda, aplicaciones ancladas y recomendaciones basadas en la actividad local. | <img src="docs/screenshots/start-categories.jpg" alt="Todas las aplicaciones por categoría"><br>**Todas las aplicaciones por categoría**, junto a la página **Notificaciones** de Configuración. |
| <img src="docs/screenshots/explorer.jpg" alt="Inicio del Explorador en modo oscuro"><br>**Explorador**: acceso rápido, unidades con letra (`C:` es tu carpeta personal, `Z:` la raíz de Linux), archivos recientes. | <img src="docs/screenshots/explorer-light.jpg" alt="Inicio del Explorador en modo claro"><br>**Tema claro**, con filtros sobre los archivos recientes. |
| <img src="docs/screenshots/notifications.jpg" alt="Centro de notificaciones y calendario"><br>**Notificaciones y calendario** desde el reloj, con No molestar. | <img src="docs/screenshots/settings.jpg" alt="Configuración, Aplicaciones instaladas"><br>**Configuración › Aplicaciones instaladas**: paquetes de Linux y programas de Windows en una sola lista. |
| <img src="docs/screenshots/welcome.jpg" alt="Ventana de bienvenida"><br>**Bienvenida**: visita guiada, teclado, navegador a elegir, tiendas de software, red, apariencia, recuperación. | <img src="docs/screenshots/screen-capture.jpg" alt="Herramienta de captura de pantalla"><br>**Captura de pantalla** integrada: una zona (Intro para toda la pantalla), copiada y guardada en Imágenes. |
| <img src="docs/screenshots/live-captions.jpg" alt="Dictado por voz y subtítulos en directo"><br>**Dictado por voz y subtítulos en directo**, calculados en el PC: no se envía nada a internet. | <img src="docs/screenshots/file-dialog.jpg" alt="Diálogo de apertura de archivos de un programa de Windows"><br>Los **diálogos de archivos** de los programas de Windows ven tus carpetas y unidades. |

### Herramientas del día a día

Novedades de la última semana de diciembre de 2026, todas en `master` (fotografiadas el 23 dic. 2026 en una máquina virtual de prueba).

| | |
|---|---|
| <img src="docs/screenshots/explorer-tabs.jpg" alt="Explorador con tres pestañas"><br>**Pestañas en el Explorador**: varias carpetas en una sola ventana, una pestaña nueva con el botón + o desde el menú contextual. | <img src="docs/screenshots/file-menu.jpg" alt="Menú contextual de un archivo"><br>**Menú contextual**: abrir con, comprimir en ZIP, 7z o TAR.GZ (también ZIP con contraseña) y **enviar a un PC cercano**. |
| <img src="docs/screenshots/window-layouts.jpg" alt="Cuadrícula de disposiciones de ventanas"><br>**Disposiciones de ventanas**: pase el ratón por el botón de maximizar y elija un lugar (mitades, tercios, cuartos). | <img src="docs/screenshots/window-layouts-result.jpg" alt="Explorador a la izquierda y Configuración a la derecha"><br>El resultado: dos ventanas lado a lado; Winlux propone después las otras ventanas abiertas para la mitad libre. |
| <img src="docs/screenshots/storage-cleanup.jpg" alt="Configuración, página Almacenamiento con limpieza automática"><br>**Configuración › Almacenamiento**: limpieza automática cuando falta espacio (archivos temporales, elementos antiguos de la papelera, Descargas solo si usted lo pide). | <img src="docs/screenshots/sign-in-pin.jpg" alt="Pantalla de inicio de sesión con PIN"><br>**Inicio de sesión con PIN** o contraseña, solo con cuentas locales. |

### Barra de tareas sin XFCE

La barra de tareas propia, fotografiada en una instalación nueva de una ISO construida sin ningún paquete de XFCE (23 de diciembre de 2026; es `master` desde el 25 de diciembre): tres estilos, cuatro posiciones, dos alineaciones, claro y oscuro.

<p align="center"><img src="docs/screenshots/taskbar-classic-dark.jpg" alt="Barra clásica oscura en las cuatro posiciones" width="900"><br>Estilo <b>clásico</b>, oscuro: abajo, arriba, a la izquierda y a la derecha, centrada o alineada a la izquierda.</p>

<p align="center"><img src="docs/screenshots/taskbar-floating-light.jpg" alt="Barra flotante clara en las cuatro posiciones" width="900"><br>Estilo <b>flotante</b>, claro.</p>

<p align="center"><img src="docs/screenshots/taskbar-statusbar-dark.jpg" alt="Barra de estado y dock en oscuro" width="900"><br>Estilo <b>barra de estado y dock</b>, oscuro.</p>

<p align="center"><img src="docs/screenshots/taskbar-variants-light.jpg" alt="Variantes de la barra de tareas" width="900"><br>Variantes: nombres de ventanas, búsqueda como campo, icono u oculta, barra pequeña y grande, ocultación automática.</p>

### Programas de Windows

| | |
|---|---|
| <img src="docs/screenshots/sharex.jpg" alt="ShareX 22.5"><br>**ShareX 22.5** (.NET) abre su ventana principal. | <img src="docs/screenshots/keepassxc.jpg" alt="KeePassXC 2.8"><br>**KeePassXC 2.8** (Qt) se abre y hace su pregunta del primer inicio. |
| <img src="docs/screenshots/lazpaint.jpg" alt="LazPaint 7.3"><br>**LazPaint 7.3** (Free Pascal) abre su ventana de dibujo. | <img src="docs/screenshots/obs-permission.jpg" alt="OBS Studio y la solicitud de acceso al micrófono"><br>**OBS Studio** en su primer inicio: Winlux pregunta antes de que un programa use el **micrófono**. |
| <img src="docs/screenshots/audacity-installer.jpg" alt="Instalador de Audacity 4.0 terminado"><br>**Audacity 4.0** se instala desde su `.msi` oficial (18 dic. 2026). | <img src="docs/screenshots/windows-apps.jpg" alt="7-Zip, VLC y PuTTY"><br>**7-Zip, VLC y PuTTY** lado a lado, cada uno con su botón en la barra (v0.2.21, nov. 2026). |
| <img src="docs/screenshots/notepad-plus-plus.jpg" alt="Notepad++ y la terminal"><br>**Notepad++** junto a la terminal de Winlux (v0.2.21, nov. 2026). | <img src="docs/screenshots/one-kernel.jpg" alt="Notepad++ visto como un proceso de Linux"><br>**Un solo núcleo**: un programa de Windows es un proceso de Linux corriente. |

### Juegos y Steam

| | |
|---|---|
| <img src="docs/screenshots/steam-sign-in.jpg" alt="Ventana de inicio de sesión de Steam"><br>El **cliente de Steam para Windows** abre su ventana de inicio de sesión. | <img src="docs/screenshots/steam-library.jpg" alt="Biblioteca de Steam e instalación de un juego"><br>Con la sesión iniciada: la **biblioteca de Steam** y un juego (OpenTTD) instalándose desde Steam (22 dic. 2026). |
| <img src="docs/screenshots/game-brain-break.jpg" alt="El juego Brain Break"><br>**Brain Break**, un juego de Windows, arranca y dibuja su ventana (23 dic. 2026). | <img src="docs/screenshots/settings-games.jpg" alt="Configuración, página Juegos"><br>**Configuración › Juegos**: biblioteca (Steam, GOG, itch.io, carpetas de juegos), tiempo de juego, modo juego. |

### El núcleo Winlux

| | |
|---|---|
| <img src="docs/screenshots/kernel-boot-menu.jpg" alt="Menú de arranque UEFI"><br>Menú de arranque de la ISO de prueba construida con el **núcleo Winlux** (UEFI). | <img src="docs/screenshots/kernel-desktop-uefi32.jpg" alt="Escritorio arrancado con el núcleo Winlux en UEFI de 32 bits"><br>La misma ISO llega al escritorio en BIOS, UEFI y **UEFI de 32 bits** (aquí) el 23 dic. 2026. |

## Principios del proyecto

| Principio | En la práctica |
|---|---|
| **Todo es propio** | La capa de compatibilidad no usa **ni Wine, ni Proton, ni DXVK**, ni ninguna capa de terceros. Un paso de CI rechaza cualquier dependencia de Wine. Los componentes estándar de Linux siguen siendo bienvenidos (FFmpeg, CUPS, Samba…). |
| **Sala limpia** | Solo se usan la documentación pública y el comportamiento observado. No se lee, descompila ni copia código ni binarios de Microsoft. |
| **Sin vínculo con Microsoft** | Aparte de ejecutar archivos `.exe`, Winlux no tiene nada que ver con Microsoft: **solo cuentas locales**, ninguna aplicación de Microsoft ofrecida por defecto. |
| **Identidad propia** | La disposición es familiar, la identidad es del proyecto. El logotipo se llama **Prisma**: un diamante tallado, violeta a la izquierda (Linux) y cian a la derecha (*lux*, la luz). |
| **Ajustes honestos** | Una sección que no corresponde a nada en el equipo se **oculta**, nunca aparece gris ni vacía. |
| **No prometer lo que no existe** | Una función parcial se documenta como parcial; una importación de Windows ausente detiene el programa con un mensaje claro. |
| **Multilingüe** | Escritorio, Explorador, Configuración y aplicaciones integradas en **francés, inglés, español y alemán**; el instalador también ofrece italiano y portugués. |

## Estado actual

| | |
|---|---|
| **Última versión publicada** | [**v0.2.21**](https://github.com/Univers4craft/winlux/releases/tag/v0.2.21) (17 de noviembre de 2026). La etiqueta `v0.2.22` existe pero nunca se publicó; la próxima versión publicada será la **v0.2.23**. |
| **Próximo hito** | **v0.3**: cada aplicación probada se instala y abre su primera ventana. |
| **Desarrollo** | Desde el 18 de diciembre de 2026 el trabajo diario se hace en el Forgejo autoalojado del mantenedor; `master` en GitHub se sincroniza tras cada fusión y los trabajos pesados de CI (Release, ISO, núcleo) también se ejecutan en GitHub Actions. A 29 de diciembre de 2026, tras una revisión que cerró todas las incidencias ya corregidas en `master`: 190 incidencias abiertas en Forgejo (11 urgentes, 99 importantes, 80 menores) y 42 pull requests abiertas; 166 incidencias antiguas aún abiertas en GitHub. |
| **Hardware** | PC x86-64; arranque BIOS, UEFI de 64 bits o UEFI de 32 bits. **Desactive Secure Boot** por ahora: las ISO publicadas aún no están firmadas ([pasos](docs/SECURE-BOOT.md)). |
| **Programas de Windows** | Ejecutables de **64 bits** y **32 bits** (32 bits desde la v0.2.20, aún parcial). |
| **Verificación** | Cada cambio pasa por una pull request y la CI (formato, Clippy, pruebas unitarias, pruebas PE reales, capturas comparadas, unas 1.800 comprobaciones). Cada ISO se prueba en máquinas virtuales antes de publicarse. |

> [!WARNING]
> **Desde una versión antigua**: una instalación **v0.2.13 o posterior** se actualiza en el sitio. **v0.2.12 y anteriores** deben reinstalarse una vez desde una ISO reciente. Haz una copia de seguridad de tus documentos antes de reinstalar.

## Qué funciona hoy

La lista completa y actualizada está en el [README en inglés](README.md#what-works-today). En resumen:

- **Software de Windows verificado**: 7-Zip, VLC, PuTTY, Notepad++, ShareX, KeePassXC, LazPaint, Audacity (instalación), OBS Studio (primer inicio), programas .NET y juegos (ver abajo).
- **Sistema**: instalación BIOS/UEFI/UEFI de 32 bits, actualización desde Configuración con vuelta atrás, cuentas locales, control parental, impresión, uso compartido en red.
- **Escritorio**: menú Inicio, barra de tareas, Explorador, Configuración, notificaciones, captura de pantalla, dictado y subtítulos locales, más de cuarenta páginas de Configuración.
- **En curso, aún no utilizables de principio a fin**: Office, Acrobat Reader, Teams, Creative Cloud, OneDrive, Discord. Cada bloqueo tiene su incidencia.

## Juegos y Steam

El trabajo con juegos empezó de verdad en diciembre de 2026, en una máquina de pruebas con tarjeta gráfica dedicada. Lo que se ha visto en pantalla hasta ahora:

- **Steam (cliente para Windows)** se instala, abre su ventana de inicio de sesión, inicia sesión, muestra su tienda y su biblioteca, e instala juegos.
- **Brain Break**, un juego de Windows, arranca y dibuja su ventana.
- **Freeciv** y **0 A.D.** se instalan. **OpenTTD** se instala desde Steam.
- Pruebas anteriores (noviembre de 2026): **Warzone 2100** (Direct3D 11), **SuperTuxKart 1.5** (versión para Windows) y **Xonotic** (OpenGL/WGL) funcionan.
- En corrección, con una incidencia cada uno: Bounce (Direct3D 11), Worms y Cavern Escape (OpenGL de 32 bits), TrackMania Nations Forever, Portal 2 (Direct3D 9).

**Configuración › Juegos** reúne los juegos instalados, cuenta el tiempo de juego y aplica el modo juego. Los antitrampas en modo núcleo se rechazan en la instalación con un mensaje claro.

## El núcleo Winlux y la plataforma

La ISO publicada v0.2.21 aún usa el núcleo y los paquetes de Ubuntu. Desde el 27 de diciembre de 2026, la ISO construida desde `master` arranca con el núcleo Winlux. El proyecto construye su propia plataforma paso a paso, para que el sistema siga siendo usable en cada etapa:

- **Núcleo Winlux**: un núcleo Linux **6.18 LTS** configurado, compilado y empaquetado (`.deb` del núcleo, módulos y cabeceras) por el proyecto. Su tercera versión corrigió los módulos demasiado pesados (información de tipos duplicada, incidencia #1156 de Forgejo) y llegó a `master` el 25 de diciembre de 2026. Una ISO de prueba construida con él **arranca, se instala y llega al escritorio en BIOS, UEFI y UEFI de 32 bits**. Comparado con el núcleo de Ubuntu en la misma máquina virtual, en 10 arranques alternados, usa la misma memoria, ejecuta igual los programas de Windows y arranca en 3,46 s frente a 3,30 s (mediana, del núcleo al escritorio). Desde el 27 de diciembre lo usa la ISO construida desde `master` en GitHub, y las máquinas instaladas pasan a él en su primera actualización del sistema. La próxima versión publicada será la primera con el núcleo Winlux.
- **Paquetes**: APT, `dpkg` y los `.deb` se mantienen, pero con repositorios y claves de firma de Winlux; al final no se usará ningún repositorio binario de Ubuntu ni de Debian.
- **Sin systemd**: Winlux tiene su propio init y lo mantiene. `udev` y AppArmor se quedan.
- **Secure Boot**: por ahora hay que desactivarlo, las ISO publicadas no están firmadas. Después: el shim firmado por la autoridad UEFI de terceros con un núcleo Winlux firmado, luego las claves del proyecto, registradas por el usuario.
- **Escritorio sin XFCE**: hecho en `master` desde el 25 de diciembre de 2026. La barra de tareas es la de Winlux, ya no se instala ningún paquete de XFCE, y se ha comprobado que una instalación nueva no contiene ningún paquete ni proceso de XFCE, también tras una actualización y un reinicio.
- **Gráficos**: Xorg por ahora; después el servidor gráfico de Winlux, que hablará primero Wayland (con Xwayland para los programas X11 antiguos).

## Limitaciones conocidas

- **Programas de 32 bits**: muchos arrancan, no todos; falta todavía OpenGL de 32 bits.
- **Grandes aplicaciones**: Office, Acrobat, Teams, Creative Cloud, OneDrive y Discord aún no llegan hasta el final.
- **Juegos**: la mayoría aún no se han probado; cada fallo recibe su incidencia.
- **Antitrampas**: los antitrampas en modo núcleo nunca se emularán.
- **Hardware real**: la corrección para la tableta UEFI de 32 bits está en `master` pero aún debe comprobarse en la propia tableta; la suspensión, la tapa del portátil y una amplia gama de PC están por validar.

## Instalar Winlux

### En una máquina virtual (recomendado para probarlo)

1. Descarga `winlux-live-<versión>.iso` desde la [última versión](https://github.com/Univers4craft/winlux/releases/latest) y comprueba su SHA-256 con el archivo `.sha256` que la acompaña.
2. Crea una VM **x86-64** con al menos **4 GiB de RAM**, **2 CPU** y **24 GiB de disco**, BIOS o UEFI (QEMU/KVM, VirtualBox, VMware).
3. Arranca la ISO: la sesión live se abre directamente en el escritorio y no se escribe nada en el disco.
4. Ejecuta **«Instalar Winlux»** desde el escritorio, elige idioma y teclado, y deja que la instalación automática use todo el disco virtual.
5. En el primer arranque, el asistente de bienvenida crea tu **cuenta local**.

### En un PC real

El instalador puede poner Winlux junto a Windows o en un disco entero, pero **haz antes una copia de seguridad**. Graba la ISO en una memoria USB (balenaEtcher, Ventoy o `dd`), arranca desde ella y sigue los mismos pasos. Lee [las reglas de seguridad del instalador](docs/INSTALLER-SAFETY.md) (inglés) antes de tocar un disco con datos.

## Actualizar

- **Desde el escritorio**: Configuración › Actualización del sistema, luego «Buscar actualizaciones» e «Instalar».
- **Desde la línea de comandos**: `winlux-update --check`, `--apply`, `--rollback`, `--auto enable`.

Winlux solo consulta la **última versión pública** del repositorio de GitHub, sin token ni cuenta. Las aplicaciones y los documentos se conservan.

## Más información

- Usar solo el runtime en un Linux existente, compilar y probar, estructura del repositorio: consulta el [README en inglés](README.md#use-only-the-runtime-on-an-existing-linux).
- [Wiki](wiki/Home.md), [hoja de ruta](ROADMAP.md), [compatibilidad](COMPATIBILITY.md), [contribuir](CONTRIBUTING.md).
- ¿Un error? Abre una incidencia: una por defecto, con los pasos para reproducirlo, lo que se esperaba y lo que ocurre.

## Licencia

Winlux se distribuye bajo la licencia **GPL 3.0 o posterior**. Consulta [LICENSE](LICENSE).

Windows es una marca comercial de Microsoft Corporation. Winlux es un proyecto independiente: no está afiliado a Microsoft ni cuenta con su aprobación.
