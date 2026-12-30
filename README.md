# CEFLYRICS

Programa de escritorio para proyectar versículos, letras, fotos, videos y temporizadores en el
culto. Funciona sin internet: las teles y los celulares se conectan por la red local.

Lo que cambió en cada versión está en [CHANGELOG.md](CHANGELOG.md).

## Qué hace

- **Biblia:** Reina-Valera 1909, KJV, WEB y BSB incluidas, con búsqueda por cita o palabra y selección por capítulo o versículo. Con el corazón se elige la favorita, que es la que aparece al abrir.
- **Actualizaciones:** al abrir se fija si hay una versión nueva en GitHub, cuenta qué trae y la instala desde la app.
- **Botones de salida:** además de los de siempre, propios, que muestran un texto, una foto o un video; cada uno con la tecla que elijas.
- **Canciones:** letras con diapositivas por verso y coro.
- **Medios:** fotos y videos, con sonido en la salida. Se les puede cambiar el nombre.
- **Atajos:** versículos, canciones y medios guardados con la estrella, el botón **A atajos** o la tecla G, a mano en la barra de título con vista previa. **Agregar varios** suma muchos de una vez, buscando por cita, título o letra.
- **Temporizadores:** por duración o en cuenta atrás hasta una hora. El que está en marcha se ve en todos los menús, en la
  PC y en el celular, para sacarlo de la pantalla o detenerlo. Mandar algo al aire saca el que está a pantalla completa.
- **Estilos:** fuentes, grosor, cursiva, interlineado, contorno, colores y fondos, por separado para Biblia y canciones, con modo claro y oscuro en la consola.
- **Salida:** a pantalla completa en el segundo monitor, se adapta a cualquier resolución.
- **Transmisión:** cualquier tele con navegador muestra lo que está al aire, en una dirección fija.
- **Control desde el celular:** app de Android o navegador, con PIN y un nombre por cada celular.
- **Buscar canciones en la PC:** encuentra las que ya están en los discos, y puede pedírselas a Holyrics si está abierto.
- **Importar y exportar:** canciones en TXT, OpenLyrics y JSON de Holyrics, biblias en XML y USFM, y todo junto en un archivo
  para pasarlo a otra PC.

Atajos de teclado: F8 logo, F9 fondo, F10 negro, F11 pantalla completa, Esc quitar (menos F11, se cambian en Configuración). Mandar algo al aire saca el logo, el
fondo o el negro. Además, ← y → pasan a la diapositiva anterior o siguiente, `/` va al buscador y M deja solo la pantalla
(M o Esc devuelve los menús).

El panel, la vista previa, las diapositivas, la barra y el menú de la consola se ocultan; los tres primeros también se
agrandan arrastrando su orilla. Quedan como se dejaron.

En Configuración, **Abrir con Windows** hace que el programa se abra solo al prender la PC.

De una cosa a otra, la salida pasa fundiendo; el negro es inmediato. Al elegir un versículo de los atajos se abre su
capítulo, y las flechas pasan a los de al lado.

## Cómo funciona

Todo gira alrededor de una sola cosa: **lo que está al aire**. Lo guarda el programa de la PC, y
el proyector, las teles y los celulares miran siempre lo mismo. Si algo cambia desde cualquier lado,
se actualiza en todos al instante.

| Parte | Qué es | Qué puede hacer |
| --- | --- | --- |
| **Consola** | La ventana del operador en la PC | Prepara y manda todo al aire |
| **Salida** | La pantalla del proyector | Muestra lo que está al aire, a pantalla completa en el segundo monitor |
| **Teles** | Cualquier navegador de la misma red | Solo mirar: desde ahí no se puede cambiar nada |
| **Celulares** | CEFLYRICS Control, o el navegador | Manejar lo que está al aire, con un PIN y un nombre |

### En el culto

1. Abrí CEFLYRICS y tocá **Abrir salida**: si hay un segundo monitor, va ahí. Para que se abra sola, está la casilla
   **Segundo monitor**, en Configuración.
2. Elegí un versículo, una canción, una foto o un video: aparece en **Vista previa**, sin salir al
   proyector.
3. Tocá **Al aire**, o hacé doble clic, para mandarlo. En el celular son dos toques.
4. **Logo**, **Fondo** y **Negro** son accesos directos: tapan la pantalla al momento. Lo próximo que
   mandes al aire los saca solo. **Quitar** deja la pantalla limpia.

Los **atajos** son lo que se guarda con la estrella para tenerlo a mano; en la PC, Ctrl+1 a Ctrl+9
llevan a los nueve primeros, que también están en la barra de título. Tocar de nuevo el menú en el que estás te devuelve a su inicio.

### La red

No hace falta internet. El programa abre un pequeño servidor dentro de la red local, en el puerto
8787, y de ahí salen la página de las teles y la del control. Las teles reciben los cambios al
instante y, si se corta la conexión, conservan lo proyectado y vuelven solas.

Cada celular se vincula una sola vez y recibe su propia llave. En **Transmisión** se ve cuáles están
conectados y se puede desvincular cualquiera. El PIN sirve solo para vincular celulares nuevos.

### Los datos

Todo queda en la PC: canciones, medios, estilos, temporizadores y atajos se guardan en una base local,
y no se envía nada a internet. **Configuración → Importar y exportar** sirve para sumar canciones y
biblias, y para pasar todo a otra PC en un solo archivo.

La **copia automática** guarda ese mismo archivo una vez por semana y deja las últimas cuatro. Va a otro disco fijo si
hay, y si no a la carpeta del usuario; conviene elegir un pendrive o un disco externo. Se recupera con **Importar todo**.

**Buscar en esta PC**, en ese mismo lugar, mira los discos hasta cinco carpetas adentro, y no entra en las de Windows ni en
las de los programas. Muestra lo que encontró y carga solo lo que elijas. Las canciones que están adentro de Holyrics no son
archivos sueltos: para traerlas, Holyrics tiene que estar abierto en la misma PC con API Server prendido (en su
configuración) y una clave con permiso para `GetSongs` y `GetSong`. La clave no se guarda.

## Instalación

Hace falta Windows 10 u 11 de 64 bits.

1. Abrí `CEFLYRICS-Instalador-<versión>.exe`. Como no tiene firma digital, Windows puede avisar: tocá
   **Más información** y **Ejecutar de todas formas**.
2. Seguí los pasos y aceptá el permiso de administrador. El instalador crea la regla del firewall, y
   no hace falta instalar nada más. Si a un Windows 10 viejo le falta WebView2, lo descarga de Microsoft.

Para generar el instalador, ver [Desarrollo](#desarrollo).

## Ver en una tele

Conectá la tele al mismo router que la PC, abrí su navegador y escribí la dirección que aparece en
el menú **Transmisión**, por ejemplo `192.168.1.39:8787`. El puerto es siempre el mismo; para que
la IP tampoco cambie, reservala en el router.

## Control desde el celular

**CEFLYRICS Control** es solo un control remoto: no proyecta sola y necesita el programa abierto en
una PC de la misma red.

1. Bajá la app de Android desde [descargas/ceflyrics-control.apk](descargas/ceflyrics-control.apk) o
   con el QR de **Transmisión**. Android va a pedir permiso para instalar una app de fuera de la tienda.
   En iPhone se usa desde Safari, con el otro QR.
2. La app encuentra la PC sola. Escribí un nombre y el PIN, una sola vez.

Desde la PC se ve qué celulares están conectados y se puede desvincular cualquiera.

## Limitaciones

- El video en las teles no va sincronizado cuadro a cuadro con el proyector.
- La conexión por la red local va sin cifrar: conviene que el Wi-Fi tenga clave.

## Desarrollo

Requisitos: Windows 10/11, Node.js 26, Git y Microsoft Edge para las pruebas. Para la app de
Android, además, el SDK 34, el JDK 17 y Gradle 8.7 en `D:\Programas` (o donde indique `CEF_TOOLS`).

```bash
npm install
npm run dev        # abre la app
npm test           # pruebas unitarias
npm run test:app   # pruebas de la app
npm run test:sync  # pruebas de sincronía del prototipo
npm run check      # tipos, ESLint y formato
npm run capturas   # capturas de la interfaz bíblica, en release/capturas-<versión>/
npm run apk        # app de Android, en resources/ y descargas/
npm run dist       # instalador, en release/
```

El instalador incluye el APK: generá primero la app con `npm run apk`. La firma de Android se crea
sola la primera vez, fuera del repositorio.

La versión en Rust, que reemplaza a la de Electron, se arma aparte: ver [docs/plan-rust.md](docs/plan-rust.md).

La especificación está en [docs/investigacion.md](docs/investigacion.md), y los planes en
[docs/](docs/).

Los pasos para preparar y publicar una versión están en [docs/publicar-1.4.0.md](docs/publicar-1.4.0.md).

## Licencia

GPL-3.0. Ver [LICENSE](LICENSE).

Los logos de la iglesia CEF (`assets/logo-cef.svg`, `assets/logo-ceflyrics.svg` y `assets/icono.*`)
no están bajo esa licencia: pertenecen a la iglesia. Quien use este código en otro lado tiene que
reemplazarlos.

Las biblias incluidas de fábrica son solo de dominio público (Reina-Valera 1909, KJV, WEB y BSB).
Las demás traducciones no se incluyen: se cargan con el importador y son responsabilidad de quien
las importa.
