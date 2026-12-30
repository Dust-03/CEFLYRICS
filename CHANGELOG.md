# Cambios

## 2.5.0

- Agregar varios atajos de una vez: en Atajos, el botón **Agregar varios** busca versículos y canciones, se marcan los que hagan falta y entran todos juntos. Acepta varias citas a la vez, como "Juan 3:16; Salmos 23:1-6", y encuentra las canciones por el título o por un pedazo de la letra.
- Copia automática: una vez por semana se guarda todo solo, en otro disco si hay, y quedan las últimas cuatro. En Configuración, Importar y exportar, se elige la carpeta, se pide una en el momento o se apaga. Si no se puede hacer, avisa un punto en Configuración.
- Corregido: una copia hecha mientras se editaba una canción podía salir incompleta.

## 2.4.2

- Corregido: si se abría el programa mientras se actualizaba, quedaba la versión anterior y después decía "No se pudo descargar". Ahora se instala igual.
- Mientras se actualiza se ve un cartel, para saber que está trabajando.

## 2.4.1

- Corregido: al pasar el mouse por un atajo de la barra, la vista previa aparece debajo de él, sin mover el resto del programa.

## 2.4.0

- Botones de salida propios: además de los cuatro de siempre se agregan otros, hasta 16, que muestran un texto, una foto o un video. Apretar otra vez el mismo saca lo que puso. Aparecen también en el celular.
- La tecla de cada botón se elige apretándola. Sirven de F1 a F12 (menos F11), las letras, los números y varias más; las letras y los números no hacen nada mientras escribís.
- El temporizador en marcha se pone en la esquina o a pantalla completa desde arriba, en la PC y en el celular, sin ir a Temporizadores.
- El video que está al aire se ve en movimiento en la consola, sin sonido.
- El aviso de versión nueva tiene el diseño del programa y cuenta qué trae. Se busca una sola vez, al abrir, y la línea de la versión pasó a Configuración.
- Exportar todo incluye los botones de salida, e importar los reemplaza.
- Corregido: en el panel de la Biblia, "Otro capítulo" ya no queda encima de las flechas.

## 2.3.0

- Los menús desplegables tienen el diseño del programa, en la PC y en el celular. En la PC muestran cuántos atajos hay de cada tipo y el nombre entero de cada Biblia.
- Biblia favorita: con el corazón al lado de la versión, el programa y el celular abren siempre con esa.
- Lo que está en la vista previa se guarda en atajos con un botón, entre las flechas, o con la tecla G. La barra de arriba pasa a mostrar lo recién guardado.
- Buscar en esta PC (Configuración, Importar y exportar) encuentra las canciones que ya están en los discos: exportadas de Holyrics, OpenLyrics o TXT. Muestra cuántas son nuevas y se cargan solo las que elijas.
- También puede traer todas las canciones de Holyrics, si está abierto en la misma PC con API Server prendido.
- Al actualizar desde el programa ya no aparece el instalador: se cierra, se actualiza solo y vuelve a abrirse. Funciona desde esta versión para las que siguen.

## 2.2.0

- El programa se reescribió por dentro en Rust: el instalador pasa de 159 MB a 42 MB. Canciones, medios, estilos, atajos y celulares vinculados siguen como estaban. Después de actualizar no se puede volver a la 2.1.8 con los mismos datos.
- Diseño nuevo en la PC: lo que está al aire queda en el centro, y los paneles se agrandan arrastrando la orilla y se ocultan. La tecla M deja solo la pantalla, ← y → pasan las diapositivas y / va al buscador.
- Diseño nuevo en el celular: la vista previa y lo que está al aire se ven juntos, con los botones siempre a mano.
- Animación de inicio nueva; con un clic se saltea.
- Lo proyectado pasa de una cosa a otra fundiendo, en el proyector y en las teles. Negro sigue siendo inmediato.
- Al elegir un versículo de los atajos se abre su capítulo, y las flechas pasan a los de al lado.
- Medios: se les puede cambiar el nombre, y así se leen bien en la barra de atajos.
- El temporizador en marcha se ve en todos los menús, en la PC y en el celular, para sacarlo de la pantalla o detenerlo. Mandar algo al aire saca el que está a pantalla completa, que sigue contando.
- **La salida ya no se abre sola en el segundo monitor:** tocá Abrir salida, o tildá Segundo monitor en Configuración para que vuelva a abrirse sola.
- En Configuración, la casilla Abrir con Windows hace que el programa se abra solo al prender la PC.
- Correcciones en copias, Biblias repetidas, videos convertidos y conexión de los celulares. Si la salida se cae, se recarga sola con lo que está al aire.

## 2.1.8

- Las teles con navegador viejo ya no deberían quedar con la pantalla en blanco: la página de la tele usa solo lo que esos navegadores entienden, y si no tienen la conexión habitual pregunta seguido qué hay al aire. Si algo falla, la tele muestra qué fue.
- En las teles viejas los textos largos ya no se salen de la pantalla ni tapan la referencia, y los fondos en degradé se ven como en la PC.
- Si una tele no sabe reproducir videos, ese video no se ve, pero la pantalla ya no queda trabada en lo que sigue.
- En la tele alcanza con escribir la IP, sin los dos puntos ni el número. Si otro programa usa ese lugar (por ejemplo Holyrics abierto a la vez), Transmisión muestra la dirección con el puerto, como antes. Si un antivirus o una VPN traba la IP sola, abajo figura también la dirección con el puerto, y los QR usan siempre esa.
- En la app del celular, al poner la IP a mano el teclado deja escribir letras y dos puntos.
- En la app del celular, al importar todo se abre el explorador de archivos, y no solo las fotos y los videos.

## 2.1.7

- El instalador muestra los términos y condiciones de uso antes de instalar: la licencia libre del programa, los derechos de autor de letras y Biblias, el cuidado de los datos personales y de la imagen de las personas, y lo que hace con el firewall y las actualizaciones. También quedan en la carpeta del programa.

## 2.1.6

- Los videos grabados con el celular ahora se ven en cualquier tele: al agregarlos se convierten solos a un formato que todas reproducen (y quedan mucho más livianos). Los que ya estaban cargados se convierten al abrir el programa. Mientras tanto, en Medios aparece el cartel "Convirtiendo para la tele…".

## 2.1.5

- La letra con contorno ya no se ve toda negra en las teles que todavía fallaban: el contorno se dibuja de otra forma, que todo navegador pinta por debajo de la letra. También quedan más prolijas las puntas de letras como la A y la R.

## 2.1.4

- El contorno de las letras ya no las tapa en las teles con navegador viejo: antes la letra podía verse toda negra. Ahora el contorno va siempre por debajo de la letra.

## 2.1.3

- Al importar canciones se saltean las que ya están: mismo título, aunque cambien tildes, mayúsculas o signos, o la misma letra con otro título. El aviso dice cuántas ya estaban y no se cargaron.

## 2.1.2

- La barra de atajos de arriba ya no se corta: deja lugar para los botones de minimizar, maximizar y cerrar, y en pantalla completa usa todo el ancho.
- La barra de atajos ya no muestra los números de Ctrl, para que entren más atajos.
- Al terminar de instalar se puede elegir si crear un acceso directo en el escritorio.

## 2.1.1

- "Reiniciar e instalar" ya actualiza al primer intento: antes a veces había que tocarlo dos veces.
- En la barra de atajos de arriba se elige qué tipo mostrar (Canciones, Versículos, Fotos o Videos). "Todo" queda en la pestaña Atajos.
- Los atajos de la barra de arriba también se reordenan: mantener apretado y arrastrar.
- Los botones tienen un tono apenas más oscuro, para distinguirlos mejor del fondo.

## 2.1.0

- Desde el celular, en la nueva pestaña Datos, se puede exportar todo (canciones, medios, estilos, cuentas regresivas, atajos y biblias importadas) y también importar una copia completa a la PC.
- Cada pedido del celular lo autoriza la PC: muestra qué celular lo pide y qué quiere hacer, con las opciones Permitir, Permitir siempre de este dispositivo y Denegar.
- Subir fotos y videos desde el celular también pide permiso a la PC, que muestra cuántas fotos y videos llegan y cuánto pesan.
- En Transmisión se ve qué celulares tienen permiso siempre, y se les puede quitar.
- La app de Android guarda la copia exportada en Descargas.

## 2.0.1

- La consola usa la fuente Figtree, más clara para leer de un vistazo.
- En Estilos y fuentes la muestra ya no tapa los campos cuando la ventana es chica.
- La intro al abrir el programa es más pareja y fluida.
- Las copias de datos hechas con la versión 1.1.0 se pueden volver a importar.

## 2.0.0

- Nuevo diseño de la consola: azul de sala a oscuras con detalles dorados, y un modo claro que sigue la misma línea.
- La columna del menú llega hasta arriba y los atajos quedan a su lado, con más lugar para trabajar.
- Los libros de la Biblia se agrupan por tipo (Pentateuco, Históricos, Poéticos, Profetas mayores y menores, Evangelios, cartas de Pablo y generales) con un color para cada grupo, y se ven con su nombre completo.
- Elegir capítulo y versículo va por pasos: primero el libro, después el capítulo y después el versículo.
- Las abreviaturas de los libros son las que usa la iglesia.
- Los cuatro botones de salida (Wallpaper, Fondo, Negro y Quitar) se pueden renombrar y cambiar de tecla y de acción desde Configuración. Se recuerdan al cerrar.
- Configuración tiene un diseño nuevo, más ordenado, y ni ahí ni en Transmisión se muestran Vista previa y Al aire.
- Todos los estilos se pueden borrar, también los de fábrica, y siempre queda a mano la opción de crear uno nuevo.
- La app del celular tiene el diseño nuevo, los libros agrupados por color y los mismos botones de salida que se configuran en la consola.

## 1.5.1

- Mientras se descarga una actualización, la consola muestra el porcentaje y una barra de avance junto a la versión.

## 1.5.0

- Desde el control del celular se pueden subir fotos y videos a la biblioteca de la PC. Solo entran imágenes (JPG, PNG, WebP, GIF) y videos (MP4, MOV, WebM).
- Lo que se sube aparece enseguida en la consola y en los demás celulares conectados.
- La app de Android abre la galería para elegir varias fotos o videos a la vez.
- Las notas de cada versión en GitHub salen de este archivo de cambios.

## 1.4.0

- Muestra los atajos en la barra de título, con miniatura y vista previa al pasar el mouse. Clic los abre y doble clic los manda al aire.
- La barra de título sigue el modo claro u oscuro de la consola.
- Agrega grosor de letra (normal, seminegrita y negrita), cursiva e interlineado a los estilos.
- Permite elegir el grosor del contorno, y su color se ve al instante en la muestra.
- El contorno negro ahora se nota de verdad, también en el título del versículo.
- Margen configurable en cada estilo, como porcentaje de la pantalla: el mismo 5 % en una tele chica que en una de 70".
- El control del celular se puede usar acostado: la pantalla y los botones a un lado, la lista al otro.
- Botón "Buscar actualizaciones" junto a la versión, y el avance de la descarga se ve en la barra de tareas.
- Incluye todos los grosores y la cursiva de las fuentes, para que se vean igual en cualquier PC.
- Pule la consola: transiciones suaves, foco visible en los campos, indicador de "Al aire" y barras de desplazamiento finas.

## 1.3.3

- Permite ajustar por separado fuente, color y tamaño de Biblia y canciones.
- Agrega un contorno opcional para las letras, con color configurable.
- Conserva el margen libre del 5 % al ajustar el tamaño del texto.

## 1.3.2

- Divide los versículos largos en dos diapositivas y permite recorrer ambas partes con las flechas.
- Ajusta el margen del texto al 5 % de la resolución de cada salida y adapta el tamaño al contenido disponible.

## 1.3.1

- Aumenta un poco el tamaño base de las letras proyectadas y conserva el ajuste automático para textos largos.

## 1.3.0

- Agrega un selector de versículos al panel de Biblia y permite abrir cada versículo en la vista previa.
- Consulta el texto del versículo elegido de forma puntual para limitar los datos retenidos en memoria.
- Comprueba actualizaciones publicadas en GitHub y permite descargarlas e instalarlas desde la aplicación.
- Limita la caché de información de biblias a la versión consultada más recientemente.

## 1.2.5

- Versión inicial de esta lista de cambios.
