<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/img/banner-dark.svg">
    <img src="docs/img/banner.svg" alt="Nawi: stops key and click bounce. The Nawi logo next to a strip of key presses, where the short blocked bounces are marked in red." width="100%">
  </picture>
</p>

<p align="center">
  A free Windows tray app that blocks keyboard and mouse bounce:<br>
  the double key presses and double clicks that worn switches send when you pressed once.
</p>

<p align="center">
  <a href="https://github.com/InkaNode/nawi/releases/latest"><img src="https://img.shields.io/github/v/release/InkaNode/nawi?color=3F7A1C&labelColor=1A1E1C" alt="Latest release"></a>
  <a href="https://github.com/InkaNode/nawi/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/InkaNode/nawi/ci.yml?branch=main&label=CI&color=3F7A1C&labelColor=1A1E1C" alt="CI status"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL--3.0-3F7A1C?labelColor=1A1E1C" alt="License: AGPL-3.0"></a>
  <img src="https://img.shields.io/badge/Rust-Direct2D-9AD14E?labelColor=1A1E1C" alt="Written in Rust, Direct2D interface">
</p>

> *Nawi* comes from *ñawi*, the Quechua word for eye, written with a plain n. The logo is an eye with a brow: the brow's zigzag is the tilde of ñawi and the shape of a bounce. In the tray, the brow goes flat while a bounce is being blocked.
> Nawi watches every key and button press and lets through only the real ones. It was called Harka during development. The Spanish version of this page is at the end, under **Español**.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/img/window-en-dark.png">
    <img src="docs/img/window-en-light.png" alt="The Nawi window: 3 bounces blocked this session, keyboard filter at 60 ms, mouse filter at 40 ms, Start with Windows on, the Keys to filter list in All except mode, the keys held right now, and the activity log with a strip of press durations and one blocked bounce in red." width="360">
  </picture>
</p>

## What it does

- **A threshold for the keyboard and another for the mouse:** each filter has its own switch and its own slider, from 15 to 150 ms. The defaults are 60 ms for the keyboard and 40 ms for the mouse.
- **Works in every app, also the ones that run as administrator:** Nawi itself runs elevated, so Windows lets it see and filter those windows too.
- **Choose which keys it filters:** **All except** filters everything except your list; **Only these** filters only the list. Add a key by pressing it (or a mouse button), or with the **+** that appears on a row of the activity log.
- **A live activity log:** every press with its time, its key and how long it lasted, plus a strip of bars with the latest presses. Blocked bounces are marked in red with the gap that gave them away. Presses that passed close to the threshold are marked **near**, a hint to raise it.
- **Hide the long ones:** **Hide presses longer than** leaves only the short presses in the log, which is where bounces live. At the right end of the slider, **All** shows every press.
- **Keys held right now:** shows which keys Windows thinks are down, useful to spot a stuck key.
- **A counter of blocked bounces** for the current session.
- **In your language:** the window comes in 18 languages and follows the Windows display language; the menu at the bottom picks another one. It also follows the Windows light or dark mode.
- **Tray icon:** shows whether Nawi is active or paused, and flashes when it blocks a bounce. From it you open the window, switch the keyboard filter on or off, or quit. Closing the window leaves Nawi running in the tray.
- **Starts with Windows**, if you want, through a scheduled task that runs elevated, so there is no prompt at every sign-in.
- **Its own installer and uninstaller,** with an entry in the Windows Apps list. Settings live in the current user's registry (HKCU).

> Translations other than English and Spanish are drafts. Corrections from native speakers are welcome: the strings are in [`res/i18n.js`](res/i18n.js).

## How it works

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/img/how-it-works-dark.svg">
    <img src="docs/img/how-it-works.svg" alt="Timeline of one key press with a bounce. The keyboard sends key down, key up, and 22 ms later a second key down. Nawi holds the key up back for the 60 ms threshold, so the second down falls inside it and is blocked as a bounce. The real release is sent once 60 ms pass with nothing after it, and a later key down 120 ms after that release passes." width="100%">
  </picture>
</p>

Nawi installs a low-level keyboard hook (and, while the mouse filter is on, a mouse hook) and decides for each key and button:

1. **Key down:** goes through at once. Typing does not wait.
2. **Key up:** is held back for the threshold, 60 ms by default, instead of being sent.
3. **A second down of the same key inside the threshold** is a bounce: no human presses twice in 22 ms. Nawi drops it together with the held key up, so the app sees one continuous press.
4. **Nothing follows in time:** the held key up is released when the threshold runs out. A new down that comes later, even by a little, is a real press and goes through.

Key auto-repeat is not touched, and neither are mouse movement or the wheel; the mouse filter handles the left, right and middle buttons and the two side buttons.

The cost of this is honest and small: **every key release reaches the app up to one threshold late.** It is the reason to keep the slider as low as your hardware allows. Raise it if double presses still get through; lower it if fast typing feels off.

## Choose which keys it filters

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/img/only-these-keys-dark.svg">
    <img src="docs/img/only-these-keys.svg" alt="The same list of two keys, Space and A, in the two modes. With Only these, only Space and A go through the filter and S, D and Enter pass unchanged. With All except it is the other way around: Space and A pass unchanged and everything else is filtered." width="100%">
  </picture>
</p>

Most of the time one switch is the culprit, often the space bar or the left mouse button. If the filter gets in the way elsewhere, put just those keys in **Only these**. If you would rather filter everything and exempt a few keys, use **All except**. The list holds up to 64 keys and mouse buttons. An empty list in **Only these** filters nothing; an empty list in **All except** filters everything.

## Download

Get **Nawi.exe** from the [releases page](https://github.com/InkaNode/nawi/releases/latest). It is one file. Run it from wherever you saved it and it opens its own installer:

- **Install folder:** the default is inside your user profile (`%LOCALAPPDATA%\Programs\Nawi`), so it does not need to write to Program Files. You can pick another one.
- **Start with Windows:** on by default; you can turn it off here or later in the main window.
- **Create a desktop shortcut:** on by default, optional. The Start menu shortcut is always created.
- **An entry in Windows Settings, Installed apps,** published as InkaNode.

Nawi asks for administrator rights every time you open it by hand. That is what lets it work in elevated apps, and it is why the start-with-Windows task is set to run with the highest privileges.

If Harka, the development name of Nawi, is installed, Nawi takes its place: it keeps your thresholds and key list and replaces Harka's folder, start-up task and shortcuts.

### Windows says "Windows protected your PC"

The exe is not code-signed yet, and Windows SmartScreen warns about any download without a known publisher. That is a fact about how the file is distributed, not a verdict on what it does. Every release is built from this repository by GitHub Actions and lists the SHA-256 of its file. You can read all the code here and [build it yourself](#building-from-source). If you are satisfied, choose **More info**, then **Run anyway**.

### Uninstall

Use **Installed apps** in Windows Settings, or run `Nawi.exe --uninstall` from the install folder. The uninstaller removes the program, the start-up task and the shortcuts. **Keep my settings**, on by default, keeps your thresholds, key list and language in the registry in case you install again.

## What it does not do

- **It does not repair a worn switch.** It hides its symptom. If a key or button gets worse, a new switch is the real fix.
- **It does not touch** mouse movement, the wheel, or key auto-repeat.
- **It does not use the network.** The code makes no connections, no updates and no telemetry.
- **It does not save what you type.** The activity log shows the name and duration of each press while the window is open, so it is visible on your screen. It is kept in memory and is not written to disk.

## FAQ

**Is it a keylogger?**
A keyboard filter has to see every key event to decide about it, so it is fair to ask. Nawi names the keys in its activity log and keeps that in memory only. It makes no network connections and saves no file besides its settings. The source is here to check.

**Why does it ask for administrator rights?**
Windows does not let a normal program see or change the keys typed in an elevated window. Running elevated is what makes the filter work in those apps too.

**Does it work in games?**
It filters in the same way. But it uses a low-level hook and re-sends key events, techniques that some anti-cheat software watches for. If a game complains, switch the filter off from the tray icon or quit Nawi first.

**Typing feels slightly different. Why?**
Because key releases are held back up to one threshold. Lower the slider until it feels right and the bounces still show as blocked in the activity log.

**How do I find the right threshold?**
Type normally with the activity log open and look at the blocked rows. If double presses still get through, raise the slider a little; if the blocked rows show gaps near the threshold with real presses mixed in, lower it. Rows marked **near** passed within 100 ms above the threshold.

**Where are the settings?**
In the current user's registry (HKCU), under the InkaNode key. Nothing is stored in the install folder.

## Building from source

You need Windows and the Rust toolchain (the MSVC one).

```powershell
cargo build --release
cargo test
```

The executable is written to `target\release\Nawi.exe`. The decision logic (`decide.rs`), the key list (`settings.rs`) and the press tracking (`track.rs`) have no Win32 calls and are covered by unit tests.

The window's strings live in `res/i18n.js`. After editing them, run `python tools/gen_i18n.py` to regenerate `src/i18n/data.rs`; CI checks that both match. `cargo test snapshots -- --ignored` with `SNAP_DIR` set to a folder renders sample screens to PNG.

## License

Nawi is free software under the [GNU Affero General Public License v3.0](LICENSE). If you run a modified version as a network service, the AGPL asks you to offer its source to the users of that service.

The window uses the [Hubot Sans](https://github.com/github/hubot-sans) and [Mona Sans](https://github.com/github/mona-sans) fonts by GitHub, under the [SIL Open Font License 1.1](licenses/OFL-HubotSans-MonaSans.txt), and icons from [Lucide](https://lucide.dev), under the [ISC license](licenses/LICENSE-lucide.txt).

<details>
<summary>Español</summary>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/img/banner-dark.es.svg">
    <img src="docs/img/banner.es.svg" alt="Nawi: frena el rebote de teclas y clics. El logotipo de Nawi junto a una tira de pulsaciones, donde los rebotes cortos bloqueados se marcan en rojo." width="100%">
  </picture>
</p>

<p align="center">
  Una app gratuita de bandeja para Windows que bloquea el rebote del teclado y del mouse:<br>
  las pulsaciones y clics dobles que envían los interruptores gastados cuando presionaste una sola vez.
</p>

> *Nawi* viene de *ñawi*, la palabra quechua para ojo, escrita con n simple. El logotipo es un ojo con una ceja: el zigzag de la ceja es la tilde de ñawi y la forma de un rebote. En la bandeja, la ceja queda recta mientras se bloquea un rebote.
> Nawi vigila cada pulsación de teclas y botones y deja pasar solo las reales. Durante el desarrollo se llamó Harka.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/img/window-es-dark.png">
    <img src="docs/img/window-es-light.png" alt="La ventana de Nawi: 3 rebotes bloqueados en esta sesión, filtro de teclado en 60 ms, filtro de mouse en 40 ms, Iniciar con Windows activado, la lista Teclas a filtrar en modo Todas excepto, las teclas presionadas ahora y el registro de actividad con una tira de duraciones y un rebote bloqueado en rojo." width="360">
  </picture>
</p>

### Qué hace

- **Un umbral para el teclado y otro para el mouse:** cada filtro tiene su propio interruptor y su propio control deslizante, de 15 a 150 ms. Por defecto son 60 ms para el teclado y 40 ms para el mouse.
- **Funciona en todas las apps, también en las que corren como administrador:** Nawi corre elevado, así que Windows le deja ver y filtrar esas ventanas.
- **Elige qué teclas filtra:** **Todas excepto** filtra todo menos tu lista; **Solo estas** filtra únicamente la lista. Agrega una tecla presionándola (o un botón del mouse), o con el **+** que aparece en una fila del registro de actividad.
- **Un registro de actividad en vivo:** cada pulsación con su hora, su tecla y cuánto duró, más una tira de barras con las últimas pulsaciones. Los rebotes bloqueados se marcan en rojo con el intervalo que los delató. Las pulsaciones que pasaron cerca del umbral se marcan **cerca**, una pista para subirlo.
- **Oculta las largas:** **Ocultar presiones mayores a** deja en el registro solo las pulsaciones cortas, que es donde viven los rebotes. En el extremo derecho del control, **Todas** muestra cada pulsación.
- **Teclas presionadas ahora:** muestra cuáles cree Windows que están abajo, útil para detectar una tecla pegada.
- **Un contador de rebotes bloqueados** en la sesión actual.
- **En tu idioma:** la ventana viene en 18 idiomas y sigue el idioma de pantalla de Windows; el menú de abajo elige otro. También sigue el modo claro u oscuro de Windows.
- **Ícono en la bandeja:** muestra si Nawi está activo o en pausa, y destella cuando bloquea un rebote. Desde él abres la ventana, activas o desactivas el filtro de teclado, o sales. Al cerrar la ventana, Nawi sigue en la bandeja.
- **Inicia con Windows,** si quieres, mediante una tarea programada que corre elevada, así que no hay aviso en cada inicio de sesión.
- **Instalador y desinstalador propios,** con una entrada en la lista de aplicaciones de Windows. Los ajustes se guardan en el registro del usuario actual (HKCU).

> Las traducciones distintas del inglés y el español son borradores. Las correcciones de hablantes nativos son bienvenidas: los textos están en [`res/i18n.js`](res/i18n.js).

### Cómo funciona

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/img/how-it-works-dark.es.svg">
    <img src="docs/img/how-it-works.es.svg" alt="Línea de tiempo de una pulsación con rebote. El teclado envía tecla abajo, tecla arriba y, 22 ms después, una segunda tecla abajo. Nawi retiene la tecla arriba durante el umbral de 60 ms, así que la segunda pulsación cae dentro y se bloquea como rebote. La liberación real se envía cuando pasan 60 ms sin nada después, y una pulsación posterior 120 ms después de esa liberación pasa." width="100%">
  </picture>
</p>

Nawi instala un gancho de teclado de bajo nivel (y, mientras el filtro del mouse está activo, uno de mouse) y decide para cada tecla y botón:

1. **Tecla abajo:** pasa de inmediato. Escribir no espera.
2. **Tecla arriba:** se retiene durante el umbral, 60 ms por defecto, en lugar de enviarse.
3. **Una segunda pulsación de la misma tecla dentro del umbral** es un rebote: nadie presiona dos veces en 22 ms. Nawi la descarta junto con la liberación retenida, así que la app ve una sola pulsación continua.
4. **Nada llega a tiempo:** la liberación retenida se envía cuando se acaba el umbral. Una pulsación nueva que llegue después, aunque sea por poco, es real y pasa.

La repetición automática de teclas no se toca, ni tampoco el movimiento del mouse ni la rueda; el filtro del mouse atiende los botones izquierdo, derecho y central y los dos botones laterales.

El costo es honesto y pequeño: **cada liberación de tecla llega a la app hasta un umbral más tarde.** Por eso conviene dejar el control deslizante lo más bajo que tu hardware permita. Súbelo si aún se cuelan pulsaciones dobles; bájalo si escribir rápido se siente raro.

### Elige qué teclas filtra

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/img/only-these-keys-dark.es.svg">
    <img src="docs/img/only-these-keys.es.svg" alt="La misma lista de dos teclas, Espacio y A, en los dos modos. Con Solo estas, solo Espacio y A pasan por el filtro y S, D y Enter pasan sin cambios. Con Todas excepto es al revés: Espacio y A pasan sin cambios y todo lo demás se filtra." width="100%">
  </picture>
</p>

Casi siempre el culpable es un solo interruptor, a menudo la barra espaciadora o el botón izquierdo del mouse. Si el filtro estorba en otras teclas, pon solo esas en **Solo estas**. Si prefieres filtrar todo y eximir unas pocas teclas, usa **Todas excepto**. La lista admite hasta 64 teclas y botones del mouse. Una lista vacía en **Solo estas** no filtra nada; una lista vacía en **Todas excepto** filtra todo.

### Descarga

Descarga **Nawi.exe** desde la [página de versiones](https://github.com/InkaNode/nawi/releases/latest). Es un solo archivo. Ejecútalo desde donde lo guardaste y abre su propio instalador:

- **Carpeta de instalación:** por defecto está dentro de tu perfil de usuario (`%LOCALAPPDATA%\Programs\Nawi`), así que no necesita escribir en Archivos de programa. Puedes elegir otra.
- **Iniciar con Windows:** viene activado; puedes desactivarlo aquí o después en la ventana principal.
- **Crear acceso directo en el escritorio:** viene activado, es opcional. El acceso directo del menú Inicio siempre se crea.
- **Una entrada en Configuración de Windows, Aplicaciones instaladas,** publicada por InkaNode.

Nawi pide permisos de administrador cada vez que lo abres a mano. Eso es lo que le permite funcionar en apps elevadas, y por eso la tarea de inicio con Windows se configura con los máximos privilegios.

Si tienes instalado Harka, el nombre de Nawi durante el desarrollo, Nawi ocupa su lugar: conserva tus umbrales y tu lista de teclas y reemplaza la carpeta, la tarea de inicio y los accesos directos de Harka.

#### Windows dice «Windows protegió su PC»

El exe aún no está firmado digitalmente, y Windows SmartScreen avisa ante cualquier descarga sin un editor conocido. Es un hecho sobre cómo se distribuye el archivo, no un veredicto sobre lo que hace. Cada versión se compila desde este repositorio con GitHub Actions e indica el SHA-256 de su archivo. Puedes leer todo el código aquí y [compilarlo tú mismo](#compilar-desde-el-código). Si estás conforme, elige **Más información** y luego **Ejecutar de todas formas**.

#### Desinstalar

Usa **Aplicaciones instaladas** en Configuración de Windows, o ejecuta `Nawi.exe --uninstall` desde la carpeta de instalación. El desinstalador quita el programa, la tarea de inicio y los accesos directos. **Conservar mis ajustes**, activado por defecto, deja tus umbrales, tu lista de teclas y tu idioma en el registro por si vuelves a instalar.

### Qué no hace

- **No repara un interruptor gastado.** Esconde su síntoma. Si una tecla o botón empeora, la solución real es cambiar el interruptor.
- **No toca** el movimiento del mouse, la rueda ni la repetición automática de teclas.
- **No usa la red.** El código no hace conexiones, ni actualizaciones, ni telemetría.
- **No guarda lo que escribes.** El registro de actividad muestra el nombre y la duración de cada pulsación mientras la ventana está abierta, así que se ve en tu pantalla. Se mantiene en memoria y no se escribe en disco.

### Preguntas frecuentes

**¿Es un keylogger?**
Un filtro de teclado tiene que ver cada evento de tecla para decidir sobre él, así que es justo preguntarlo. Nawi nombra las teclas en su registro de actividad y lo guarda solo en memoria. No hace conexiones de red y no guarda ningún archivo aparte de sus ajustes. El código fuente está aquí para comprobarlo.

**¿Por qué pide permisos de administrador?**
Windows no deja que un programa normal vea ni cambie las teclas escritas en una ventana elevada. Correr elevado es lo que hace que el filtro funcione también en esas apps.

**¿Funciona en juegos?**
Filtra de la misma manera. Pero usa un gancho de bajo nivel y reenvía eventos de teclado, técnicas que algunos sistemas anti-trampas vigilan. Si un juego se queja, desactiva el filtro desde el ícono de la bandeja o cierra Nawi antes.

**Escribir se siente un poco distinto. ¿Por qué?**
Porque las liberaciones de tecla se retienen hasta un umbral. Baja el control deslizante hasta que se sienta bien y los rebotes sigan apareciendo como bloqueados en el registro de actividad.

**¿Cómo encuentro el umbral correcto?**
Escribe con normalidad con el registro de actividad abierto y mira las filas bloqueadas. Si aún se cuelan pulsaciones dobles, sube un poco el control deslizante; si las filas bloqueadas muestran intervalos cercanos al umbral con pulsaciones reales mezcladas, bájalo. Las filas marcadas **cerca** pasaron dentro de los 100 ms por encima del umbral.

**¿Dónde están los ajustes?**
En el registro del usuario actual (HKCU), bajo la clave de InkaNode. No se guarda nada en la carpeta de instalación.

### Compilar desde el código

Necesitas Windows y la cadena de herramientas de Rust (la de MSVC).

```powershell
cargo build --release
cargo test
```

El ejecutable queda en `target\release\Nawi.exe`. La lógica de decisión (`decide.rs`), la lista de teclas (`settings.rs`) y el seguimiento de pulsaciones (`track.rs`) no llaman a Win32 y tienen pruebas unitarias.

Los textos de la ventana están en `res/i18n.js`. Después de editarlos, ejecuta `python tools/gen_i18n.py` para regenerar `src/i18n/data.rs`; la CI comprueba que coincidan.

### Licencia

Nawi es software libre bajo la [GNU Affero General Public License v3.0](LICENSE). Si ejecutas una versión modificada como servicio de red, la AGPL te pide ofrecer su código fuente a los usuarios de ese servicio.

La ventana usa las fuentes [Hubot Sans](https://github.com/github/hubot-sans) y [Mona Sans](https://github.com/github/mona-sans) de GitHub, bajo la [SIL Open Font License 1.1](licenses/OFL-HubotSans-MonaSans.txt), e íconos de [Lucide](https://lucide.dev), bajo la [licencia ISC](licenses/LICENSE-lucide.txt).

</details>

---

<p align="center"><a href="https://inkanode.com"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/inkanode/.github/main/brand/powered-by-dark.svg"><img src="https://raw.githubusercontent.com/inkanode/.github/main/brand/powered-by-light.svg" width="184" height="40" alt="Powered by InkaNode"></picture></a></p>
