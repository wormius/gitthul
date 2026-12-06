# Diff e historial de un archivo

## Ajustar los paneles

Arrastra los separadores para cambiar el tamaño de los paneles sin cerrar el
diff ni cambiar la selección. También puedes enfocar un separador con Tab y
ajustarlo con las flechas.

El botón de flecha de la cabecera del panel derecho pliega el panel de detalles.
Al plegarlo queda una tira con la flecha **Desplegar el panel de detalles** para
recuperarlo. El doble clic o Enter sobre su separador también alternan el plegado.
El panel conserva su contenido y recupera el reparto anterior al desplegarlo.

Las marcas de la barra vertical indican dónde hay cambios. Arrastra el control
de desplazamiento incluso cuando se superpone a una marca. Pulsa en el resto de
la pista para centrar la vista en ese punto.

## Copiar texto y SHA

En los diffs de commits, WIP y stashes, selecciona texto y abre el menú contextual
para **Copiar selección** o **Seleccionar todo**. También puedes copiar con
**Ctrl+C** en Linux y Windows, o **Cmd+C** en macOS. En la vista dividida,
Seleccionar todo se aplica al lado del diff donde abriste el menú.

La copia conserva el texto del visor, sin los números de línea ni las marcas
visuales de espacios y tabuladores. Al seleccionar un commit o stash, el botón
junto a su SHA en la cabecera del panel derecho copia el identificador completo.

## Consultar el historial

Al abrir un archivo desde Cambios, Staging, un commit o una comparación, la
barra del diff incluye un botón con un reloj para consultar su historial.
El reloj es el primer control de la barra.

En el árbol de un commit, **Todos los archivos** también permite abrir los que
no cambiaron en ese commit. Estos se muestran directamente como archivo, con
el contenido de esa revisión en una sola vista. Los controles de comparación
vuelven al abrir un archivo modificado, con tus ajustes anteriores.

Al estrechar el panel, la barra oculta primero el origen de la comparación
(por ejemplo, **En el commit** y su SHA). Si hace falta más espacio, muestra
la ruta y el origen arriba, y mueve todos los controles juntos a una fila
inferior: las opciones quedan centradas y cerrar permanece a la derecha.

El historial aparece en el panel derecho y la comparación actual permanece
abierta. El grafo conserva las ramas, bifurcaciones y merges que conectan los
cambios del archivo. Las conexiones pueden saltar commits que no tocaron el
archivo. Si el mismo cambio llegó por dos ramas, puedes seguir cada commit
hasta su integración.

El contador incluye los commits que cambiaron el archivo respecto de su primer
padre. Las bifurcaciones y los merges necesarios para unir cambios del archivo
aparecen como conexiones compactas. Un padre común directo puede aparecer
como bifurcación aunque el archivo todavía no existiera en ese commit.

Pulsa un commit con cambios para abrir su diff. El resumen identifica su
primer padre real como **Base de comparación** y el grafo resalta su fila
cuando el padre está visible. Si el padre queda fuera del filtro, su SHA
aparece en el resumen. La selección conserva el trazado del grafo.
Para un commit raíz, la base es el árbol vacío. El visor usa el nombre
que tenía el archivo en la revisión seleccionada.

**Incorporado por merge desde** identifica el padre entrante que tenía la
misma versión del archivo en esa ruta. El diff muestra lo que llegó a la
rama receptora al comparar el resultado con el primer padre.

Puedes volver a pulsar el reloj para cerrar solo el historial, o cerrar el diff
y conservar el grafo. El botón también está disponible al ver el archivo completo
y para archivos binarios.

Git también registra el permiso de ejecución de los archivos. Por eso un archivo
puede aparecer como modificado aunque su texto sea idéntico. El visor indica si
se añadió o eliminó ese permiso y muestra los modos anterior y nuevo, por ejemplo
`100644 → 100755`. El aviso se conserva al ver el archivo completo o un binario.
**Sin diferencias de texto** indica que no hay líneas distintas con las opciones
actuales del visor; también puede ocurrir al ignorar espacios o en un renombrado.

El visor alinea las partes comunes incluso cuando un cambio de contenido se
mezcla con una conversión entre finales de línea `CRLF` y `LF`. Una inserción o
eliminación no desplaza las parejas de las líneas siguientes en la vista dividida.
Las líneas cuyo único cambio es su terminador se muestran con una marca discreta
y los finales `LF` o `CRLF` junto a su número. Siguen siendo cambios reales:
preparar esas líneas o su bloque también prepara sus terminadores.

Cuando todo el texto coincide al normalizar sus finales y Git registra contenido
distinto, el visor también explica la conversión en su aviso. Stage, retirar del
Stage y Descartar conservan los bytes originales de las líneas seleccionadas y
dejan intactas las modificaciones que no se seleccionaron.
La conversión que Git ya normaliza mediante atributos o configuración no se
presenta como un cambio pendiente de finales de línea.

El aviso ámbar también explica otras diferencias que pueden pasar inadvertidas:

- Cambios de la codificación detectada o de la marca BOM. La detección sin BOM
  sigue siendo una estimación; puedes reinterpretar el archivo con el selector.
- Texto Unicode canónicamente equivalente, como una `é` y una `e` seguida de un
  acento combinado. El aviso distingue NFC y NFD; no modifica los caracteres.
- Caracteres invisibles, como un espacio no separable o de ancho cero. El aviso
  muestra el punto de código y las cantidades anterior y nueva, por ejemplo
  `U+200B (0 → 1)`.
- Renombrados y copias, con la ruta anterior y nueva e indicación de si también
  cambió el contenido.

Los cambios de espacios y tabuladores se representan directamente en el diff,
sin aviso adicional. Dentro de los fragmentos modificados, cada espacio aparece
como `␣` y cada tabulador lleva una flecha que abarca el ancho que ocupa. Son
marcas visuales: copiar y preparar conserva los caracteres originales.

La adición o eliminación del salto final tampoco muestra un aviso. Su fila vacía
se numera en el lado correspondiente: por ejemplo, `uno\ndos\ntres` termina en
la línea 3 y `uno\ndos\ntres\n` en la 4. El hueco del otro lado no recibe un
número ni una acción para preparar una línea inexistente de Git.

Si una selección parcial dejaría una línea sin terminador antes de otra línea,
el visor pide seleccionar ambos lados del cambio o el hunk completo. Así se
conservan los bytes sin añadir un salto de línea que no seleccionaste.

La explicación de las marcas LF/CRLF aparece mientras se muestra el diff.
Los avisos sobre el archivo se conservan en Staging, commits, stashes,
comparaciones y vista de archivo completo, incluso cuando «Ignorar cambios de
espacios» oculta los hunks.
Si hay varios avisos, su lista se desplaza para dejar espacio al editor. El visor
no confunde texto con errores de decodificación con contenido equivalente.

Al seleccionar dos revisiones, la lista muestra los archivos que difieren entre
sus versiones finales, igual que `git diff <origen> <destino>`. Dos ramas pueden
tener commits distintos y mostrar **Sin diferencias** si su contenido es igual.
Los recuentos de commits describen su historial, no diferencias de archivos.

Al seleccionar varios commits consecutivos que forman una cadena de primeros
padres, el diff combinado compara desde el padre del primero hasta el último.
En las demás selecciones se comparan los dos extremos. Si el diff combinado
incluye el commit inicial, empieza en el árbol vacío. Los cambios intermedios
que se deshicieron no aparecen como diferencias. Las comparaciones con WIP
muestran el efecto neto hasta los archivos actuales, incluidos los archivos
nuevos que Git no ignora.

## Hacer merge arrastrando ramas

Arrastra la rama de origen y suéltala sobre la rama local de destino en el grafo
o en el panel de referencias. La vista previa indica la dirección del merge y
los commits que se incorporarían. Si estás en otra rama, verás un botón como
**Cambiar a main y hacer merge**. Al confirmar, GitThul cambia a la rama de
destino y realiza el merge. Si hay conflictos en el merge, Resolver se abre ahí.

## Aplicar commits sin hacer commit

Selecciona uno o varios commits en el grafo, abre su menú contextual y elige
**Hacer cherry-pick**. Marca **Aplicar sin hacer commit** y confirma con
**Aplicar al staging**. Los cambios se acumulan en el staging de la rama activa.
Puedes revisarlos, retirar partes del staging o reunirlos en un solo commit manual.

Al resolver todos los conflictos, **Finalizar y dejar en staging** cierra el
cherry-pick sin crear un commit. Si quedan commits de la selección, Resolver
ofrece **Aplicar commits pendientes** o **Conservar el staging y omitir lo pendiente**
para revisar lo aplicado hasta ese punto.
