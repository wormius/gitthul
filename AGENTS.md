# GitThul

GitThul es un cliente gráfico de Git de escritorio, multiplataforma y de código abierto.
Su propósito es hacer visibles el estado real y las operaciones de Git, con una
interfaz clara, terminal integrada y mecanismos de recuperación. La red responde
a acciones del usuario o preferencias explícitas; no introducir telemetría.
No incluye una función de IA dentro de la aplicación.

La búsqueda de actualizaciones consulta únicamente versiones estables publicadas
en GitHub Releases de wormius/gitthul. Se activa manualmente o mediante la
preferencia de consulta al iniciar, desactivada por defecto. No hay canales beta.
Las preferencias antiguas de canal se descartan al normalizar ajustes.
LinkPort.checkRelease no recibe argumentos; el backend compara SemVer y valida
el enlace exacto al tag oficial. Los fallos de red, HTTP o datos se muestran como
errores que permiten reintentar. No descargar, instalar ni reiniciar automáticamente.

UpdateOptInBridge ofrece activar la consulta después de 10 segundos, como máximo
una vez por sesión, sin consultar red. updates.promptDismissed suprime la oferta;
updates.nextPromptAt guarda en milisegundos el siguiente recordatorio. Persistir
un plazo de siete días antes de mostrar el aviso, incluso si se cierra la app sin
responder. Activar guarda la preferencia y usa ReleaseNotificationBridge para la
primera consulta; posponer o cerrar con × aplaza siete días hasta otra apertura.
Desactivar manualmente o restablecer Actualizaciones también suprime propuestas.
Los parches de updates deben completar flush; comprobar de nuevo las preferencias
actuales después de esperas y no mostrar avisos tras desmontar el bridge.
ToastProvider admite varias acciones asíncronas: espera el guardado, evita doble
ejecución y conserva el aviso ante fallos. onDismiss distingue close, timeout,
action y programmatic; una retirada programática nunca cambia la preferencia.

El código propio se distribuye bajo MIT. GitThul™ y su logotipo tienen una política
de marca separada, documentada en TRADEMARKS.md; los avisos de terceros se
conservan. Usar ™ en presentación de marca y reservar ® para un registro
confirmado. Los nombres técnicos, paquetes y rutas no llevan símbolos de marca.
Los textos de licencias de terceros están en THIRD_PARTY_NOTICES.md y licenses/.

## Arquitectura

- Escritorio: Tauri 2; backend Rust; lectura estructurada con gitoxide.
- Escrituras Git, hooks y red: Git CLI, respetando la configuración del usuario.
- Frontend: React 19, TypeScript estricto, Vite 7 y Zustand.
- Listas y grafos: TanStack Virtual; editores y diff: CodeMirror 6.
- Terminal: xterm.js y portable-pty; secretos: keyring del sistema.
- Pruebas: Vitest, Testing Library, jsdom y pruebas Rust con repos temporales.

src/app contiene shell, pestañas, proveedores y acciones globales.
src/features contiene repositorios, GitWorking, Resolver, Terminal y Configuración.
src/core/domain define datos y reglas; src/core/ports, contratos; los adaptadores
mock y Tauri implementan los mismos puertos. src/ui ofrece componentes compartidos
y galería. src/design reúne tokens, temas, variantes, densidad y fuentes locales.
src/i18n contiene los cinco catálogos; src/test, utilidades de pruebas.
src-tauri/src contiene Git, PTY, autenticación, persistencia, watchers y sistema.
src-tauri/capabilities contiene permisos; src-tauri/icons, activos de empaquetado.
src/assets/brand/logo.svg es el maestro del logotipo utilizado por la aplicación.

Los arrastres internos usan los eventos HTML5 del frontend. Mantener
app.windows[].dragDropEnabled=false en la configuración Tauri: su manejador
nativo sustituye al de WebView2 y bloquea esos gestos en Windows. La aplicación
no consume eventos nativos DragDropEvent de Tauri.
Aceptar un destino válido en dragenter y dragover aunque todavía no se haya
pintado el indicador. El puntero puede soltarse antes del siguiente dragover.
En el grafo, un destino único ocupa la celda Rama/Tag. En filas con varias
referencias, la suelta apunta a una etiqueta concreta. El resalte de arrastre
se pinta en la etiqueta.

En GitWorking, los separadores y los controles de plegado de referencias y
detalles no cierran el diff ni cambian la selección. El panel de detalles plegado
conserva una tira con su botón de despliegue y mantiene montado su contenido oculto para conservar
borradores y filtros. SplitPane recupera ratios inválidos con su reparto inicial;
cuando no caben ambos mínimos, distribuye el espacio en proporción a ellos.
En Seguimiento y Stage, el botón de plegado se alinea antes de la papelera y el
filtro. StagingPanel reserva su espacio; WorkingView conserva el botón fuera del
contenido inert y mantiene su nodo al plegar para conservar el foco del teclado.
El reparto inicial limita la anchura de ambos laterales en ventanas grandes;
los ratios guardados prevalecen y redimensionar no pliega paneles automáticamente.
Las ramas conservan la jerarquía por prefijos separados con / en el árbol.
CommitTable preserva mínimos legibles y desplaza horizontalmente la tabla cuando
no caben. Mantener accesible el scroll vertical, sincronizar cabecera/cuerpo y
reservar el espacio de las barras nativas; el grafo conserva su scroll propio.
Esta opción de DataGrid no se activa en el grafo de Terminal.

Las marcas de MarkerScrollbar son visuales. El control de desplazamiento
recibe el arrastre aunque se superponga a una marca y la pista centra la vista
en el punto pulsado.

Cerrar una terminal activa prioriza la pestaña del repositorio de su panel
activo; sin coincidencia usa el historial de foco de repositorios de la sesión.
closeTab, closeSurface y closeTabs comparten la regla; cerrar terminales de fondo
conserva el foco. Ese historial es efímero y no forma parte de SessionSnapshot.
Los cierres devuelven una promesa: la terminal activa revalida el repositorio de
su cwd observado y espera consultas pendientes sin bloquear la navegación.
Los resolutores y consultas son efímeros; revalidar foco y contexto tras la espera.

React consume los puertos de src/core/ports; las llamadas nativas pertenecen a sus
adaptadores Tauri. Los adaptadores mock permiten desarrollar y probar la interfaz
sin repositorios reales. Mantener ese contrato compartido, sin accesos directos
al sistema desde las vistas ni permisos globales del WebView para suplirlo.

Las lecturas IPC de repositorio e identidad ejecutan su descubrimiento, E/S y
procesos Git en spawn_blocking, sin retener el despacho de comandos síncronos.
Conservar sus resultados y errores tipados al ajustar la planificación.

El adaptador Git nativo implementa GitPort completo sin recibir ni extender un
mock: una operación omitida debe fallar al compilar. El simulador se carga solo
en las pruebas o en el modo explícito de desarrollo `npm run dev:mock`; nunca
como respaldo de un comando nativo. La producción exige el puente de Tauri y
muestra un error de arranque si falta. La compilación rechaza módulos del
simulador y de la galería en los chunks finales. PortsContext no crea servicios
al importarse; main construye una sola instancia de los puertos de producción.

## Antes de trabajar

Leer el estado Git, el diff y las instrucciones vigentes. Respetar cambios ajenos
y mantener el alcance solicitado. No deducir funciones actuales de referencias a
fases antiguas en comentarios; contrastarlas con código y pruebas. Identificar los consumidores compartidos y
seguir el contrato completo antes de cambiar una operación.

README presenta el producto y docs/ contiene exclusivamente ayuda para el usuario
final. Este AGENTS reúne las instrucciones técnicas necesarias para trabajar sobre
el código; mantenerlo actualizado al cambiar contratos o requisitos cruciales.
La documentación extensa de desarrollo, planes y herramientas particulares de
diagnóstico se conserva fuera de este repositorio. No añadir scripts de experimentos
o escenarios manuales a Producto ni convertirlos en requisitos de sus comprobaciones.
Este repositorio debe poder desarrollarse solo con sus archivos y herramientas
documentadas. No introducir dependencias de directorios privados externos.

## Invariantes de Git y privacidad

El repositorio en disco es la fuente de verdad. No deducir éxito de una vista,
banner o estado de interfaz sin comprobar el resultado Git cuando corresponda.
Preservar la serialización por repositorio, la revalidación previa a escrituras y
las protecciones frente a cambios concurrentes, worktrees y pérdida de datos.

Al soltar una rama sobre otra rama local desde el grafo o las referencias, la
vista previa fija ambas puntas. Si el destino no está activo, la confirmación
del merge cambia a ese destino bajo el mismo bloqueo y checkpoint. Mantener el
auto-stash del checkout habitual y detener la fusión si falla ese cambio.

No sustituir errores significativos por éxito ni confundir cancelación con fallo.
La lectura de referencias conserva el upstream configurado aunque su referencia
se haya eliminado: Branch.upstreamMissing indica esa ausencia y los conteos
ahead/behind no representan divergencia calculada en ese caso. Resolver el upstream
por su referencia completa y calcular entre OIDs, sin ambigüedades de nombres cortos.
La ausencia no impide abrir el repositorio; los fallos de lectura, objetos dañados
y errores de Git conservan su contexto y salida original en el diagnóstico.
Cuando cambie un puerto, actualizar dominio, mock, adaptador Tauri, backend y
consumidores afectados. Los secretos recordados usan el llavero; las llaves SSH
privadas permanecen en los archivos seleccionados por el usuario, fuera del repo.
No persistir credenciales efímeras ni incluir secretos o datos reales innecesarios
en registros y fixtures.

La comparación lista diferencias netas mediante GitPort.readDiffFiles con el mismo
DiffSource que readDiff. No formar esa lista uniendo archivos tocados en commits:
historias distintas pueden terminar en árboles idénticos. En range, from=null
representa el árbol vacío para selecciones que incluyen el commit raíz. Los dos
extremos históricos deben fijarse a SHAs antes de listar y abrir sus archivos;
workingRange compara esa revisión con el estado actual completo del árbol de trabajo.

WorkingView invalida las lecturas anteriores al comenzar una escritura. Los avisos
del watcher recibidos durante la operación se acumulan y se consultan al terminar;
una respuesta tardía no puede reemplazar el estado devuelto por stash, POP o Stage.

Ignorar desde GitWorking usa git_ignore_path para escribir el .gitignore de la
raíz, que queda pendiente sin pasar al Stage. Distinguir rutas literales de patrones
de extensión mediante options.patternKind; una ruta con comodines en su nombre no
puede ampliar la selección. Ignorar y dejar de seguir retira solo las coincidencias
del índice y conserva los archivos locales. La recuperación incluye .gitignore y el
índice del worktree; nunca delegar esta operación al mock en escritorio.

git_set_upstream configura una rama remota de seguimiento ya disponible en refs
locales, o la retira con upstream=null, sin contactar al remoto ni hacer checkout.
Serializar por common-dir y proteger la configuración con un checkpoint. Rechazar
sin escribir configuraciones ambiguas, heredadas o de worktree que Git branch no
pueda cambiar con seguridad; el seguimiento hacia otra rama local sigue fuera del
setter y debe producir un diagnóstico explícito. Mantener su menú deshabilitado.

El diff de un stash usa DiffSource.stash: la instantánea rastreada y el tercer padre
para las rutas sin seguimiento. El visor de archivo lee el blob que resolvió el diff,
también para archivos truncados; no buscar esos archivos en disco ni en el árbol
rastreado del stash. DiffSource.commit conserva la comparación contra el primer padre.

GitPort.cherryPick con noCommit aplica la selección en el orden confirmado y
deja los cambios en el índice con HEAD fijo. En conflictos, continuar aplica
los commits pendientes sin crear un commit. Conservar el staging cierra la
secuencia y mantiene lo aplicado hasta ese punto. El aborto restaura los
cambios que pertenecen a la operación y conserva el trabajo previo y ajeno.
Al resolver los conflictos de un cherry-pick sin commit, ofrecer la acción de
cierre en Resolver. Mostrar la opción de omitir únicamente si quedan commits
por aplicar o si GitThul no puede determinar cuántos quedan.
Acotar el checkpoint a las rutas que Git puede modificar cuando se pueda
determinar su alcance. Usar una captura completa ante escrituras de alcance incierto.
La proyección de un cherry-pick individual con merge-tree escribe objetos solo
en un almacén temporal. Si Git proyecta una ruta que no existía en los árboles
de entrada, usar una captura completa para cubrir los nombres que genere.
Para omitir un cherry-pick sin commit, verificar el delta de cada commit contra
su padre y el contenido y modo de las rutas afectadas en el índice.

El grafo del historial de archivo proyecta ancestros por cada padre real.
FileHistoryEntry.parentConnections alimenta el dibujo en orden topológico y
Commit.parents sigue siendo el dato que gobierna el diff. Solo kind=change
cuenta como commit del archivo y abre el visor desde el grafo. Las entradas
merge y fork representan conexiones sin cambios respecto al primer padre.
Conservar merges de conexión solo si incorporan cambios del archivo al recorrido
del primer padre y mantener únicamente las conexiones de los caminos proyectados.
Conservar el padre común directo de carriles visibles como fork aunque sea
anterior al primer cambio del archivo.
Señalar la base solo para el diff de commit activo. La selección y la base
modifican el resaltado y el resumen sin alterar las filas, sus alturas, los
carriles ni las conexiones de la proyección. Si el primer padre queda fuera
del grafo, identificarlo por su SHA en el resumen. Al abrir una revisión anterior
a un renombrado, conservar la ruta de consulta del historial y abrir el visor
con la ruta histórica de esa revisión.
FileHistoryEntry.mergedFrom identifica el primer padre entrante cuya entrada
coincide en ruta, objeto y modo con el archivo resultante de un merge que
cambia el archivo respecto al primer padre. La etiqueta usa ese SHA y el diff
usa el primer padre real.

GitPort.applyStash con options.paths aplica únicamente esa selección al árbol de
trabajo y conserva el índice y el stash. Verificar el OID del stash y el estado
observado antes y después del checkpoint; incluir ambos extremos de los renombrados
y el tercer padre para archivos sin seguimiento. Comprobar el parche completo antes
de escribir, usar rutas literales y conservar Deshacer/Rehacer con alcance limitado.
Los conflictos y colisiones rechazan el lote; no usar checkout para sobrescribir
archivos ni combinar esta modalidad con drop. Los gitlinks requieren aplicar el
stash completo y producen un error explícito en la aplicación parcial.

TextDiff.lineEndingChange explica CRLF/LF cuando los textos decodificados coinciden
al normalizar sus finales y Git registra blobs distintos. No normalizar los
terminadores ni sus bytes de escritura; omitir el aviso si Git ya normaliza la
conversión o hay errores de decodificación. Los cambios de modo también deben verse sin hunks.
El diff normal refina los tramos de reemplazo del parche por contenido y presencia
del salto final, con búsqueda acotada. Conserva rangos, IDs, precondiciones y el
orden exacto de cada lado. Las coincidencias con bytes idénticos son contexto;
las parejas que solo cambian LF/CRLF siguen siendo eliminadas/añadidas y llevan
DiffLine.lineEndingChange para mostrarlas de forma discreta y explícita. La lectura
del visor y la relectura previa a Stage/Unstage/Descartar usan el mismo refinado:
no alinear únicamente las columnas ni emparejar selecciones por posiciones de un
reemplazo global. Preparar un bloque incluye todas sus modificaciones reales,
también los terminadores; las líneas de contexto no son selecciones preparables.
Las escrituras parciales preservan el orden original también al revertir solo un
lado de una pareja. Rechazar con write.partialLineBoundary una selección que
dejaría una línea sin terminador antes de otra línea de salida; no añadir saltos
ni unir contenido implícitamente.
TextDiff.textChanges conserva datos de espacios y salto final, y avisos de BOM/codificación
detectada, normalización canónica NFC/NFD y caracteres invisibles con sus puntos
de código. Analizar solo blobs distintos y decodificaciones sin errores; no usar
NFKC ni equiparar ediciones semánticas. Los avisos no añaden afirmaciones de contenido
idéntico o equivalente. Los renombrados/copias muestran ambas rutas e indican si
también cambió el contenido según los OIDs. La lista de
avisos tiene desplazamiento propio para conservar visible el editor.
No mostrar avisos de espacios/tabuladores ni salto final: CodeSurface superpone
␣ a los espacios y una flecha del ancho nativo a los tabuladores dentro de los
tramos por palabra cambiados, sin sustituir el documento ni el texto copiado.
El salto final se representa con una fila vacía numerada solo en el lado que
lo tiene; las filas displayOnly no son referencias de línea Git para Stage.
La vista completa de un enlace simbólico muestra los bytes de su destino textual,
igual que el blob Git; no seguir el enlace para leer el contenido del archivo destino.

CodeSurface ofrece copia por selección mediante SystemPort en diffs y en todos
los editores de Resolver. En solo lectura, clipboard.sourceText puede conservar
la fuente sin relleno de alineación; el resultado editable copia siempre el
documento actual. Seleccionar, copiar o abrir el menú no modifica decisiones del
conflicto ni activa los espacios de edición reservados al clic izquierdo.
El diff oculta el cursor de escritura. Al pulsar texto en la otra columna,
conserva la posición visible al cambiar el foco, antes de resolver la selección.

Resolver comprueba una vez por operación si hay resoluciones automáticas. El
checkpoint solo cubre las rutas con una resolución prevista. Revalidar las
etapas del índice antes de aplicar el plan.

Resolver alinea las líneas por contenido y conserva sus terminadores originales.
La clave equipara CRLF/LF y conserva la presencia del salto final para no alinear
una última línea sin terminador con una repetición completa dentro del archivo.
Los cambios CRLF/LF se comparan contra la base por separado: no unen por mera
adyacencia todo el archivo en un conflicto. Un cambio de terminador solapado con
otra edición sigue requiriendo decisión; añadir o quitar el salto final conserva
las guardias de contacto. Los bloques incompatibles y las creaciones sin base
se refinan por coincidencias exactas de A/B, incluidas una sola vez en el resultado.
Al agotarse el presupuesto de Myers, el alineado por anclas conserva coincidencias
interiores con memoria acotada, sin prometer el diff mínimo en grandes reescrituras.

Resolver conserva en sesión elecciones, texto por bloque, posición y edición
manual al cancelar o alternar archivos. Revalida la revisión al abrir y descarta
esas decisiones si cambian las etapas o se confirma otra codificación. La revisión
incluye modo y OID; la autoresolución también compara ambos. CodeSurface solicita
la línea de un bloque a CodeMirror antes de alinear su cabecera, incluso fuera
del viewport; elegir líneas o bloques no repite ese desplazamiento.

ConflictContents.wholeFileOnly identifica symbolicLink y submodule. Los enlaces
se resuelven tomando una versión completa para conservar su tipo; los submódulos
se resuelven en la terminal y después se marcan como resueltos. No leer gitlinks
con cat-file blob, autorresolverlos ni ofrecerles keepSide. El backend rechaza
escritura textual de ambos tipos antes de modificar el archivo o el índice.
Tomar un lado publica exactamente su modo y OID después de materializarlo;
no inferir el tipo mediante git add, especialmente con core.symlinks=false o
core.filemode=false. Las fichas de archivo completo esperan la escritura,
evitan ejecuciones duplicadas y conservan el error para reintentar.

Las pruebas de escritura usan repositorios descartables. No experimentar con
reset, limpieza o recuperación destructiva sobre repositorios del usuario.

AvatarPicker comparte el catálogo de repositorios y perfiles. avatarGlyphs reúne
los dibujos de cinco módulos por categoría; conservar los IDs persistidos al
redibujar y mostrar solo nombres en sus pestañas. Los detalles recortados usan
--avatar-cutout, ligado al mismo --avatar-background que el disco, incluidos los
colores personalizados. Mantener geometría legible a tamaño de fila y etiquetas
en los cinco idiomas.

La selección de Repositorios usa selectedIds, únicos entre listas y espacios.
Library.aliases conserva nombres locales por RepoId mediante LibraryPort.setAlias.
Un alias vacío retira la etiqueta; Repository.name, rutas e identidades de pestañas
permanecen canónicas. Resolver el nombre visible desde la biblioteca actual en listas,
espacios, búsquedas, pestañas y GitWorking, también después de restaurar una sesión.
La edición inline por doble clic en una pestaña usa el mismo setAlias: Enter o
salir del campo guarda; Escape cancela. Conservar el borrador si falla la escritura,
evitar guardados duplicados y respetar la composición IME. Durante la edición, las
flechas y los gestos del campo no deben navegar, arrastrar ni cerrar pestañas.
selected solo contiene un repositorio si la selección es singular. Filtrar y
recargar descartan los IDs ocultos o retirados. Abrir/olvidar por lotes procesa
los IDs en orden, evita duplicados y conserva los errores por entrada; olvidar
retira entradas del catálogo sin borrar carpetas ni historial de Git.
El arrastre guarda una copia de los repositorios seleccionados al comenzar.
Los lotes se agregan sin retirar membresías anteriores; el arrastre singular
desde una tarjeta conserva su traslado. Agregar o crear un espacio con un lote
persiste miembros y navegación en una sola escritura de LibraryPort.
Quitar repositorios recibe un espacio concreto y elimina solamente sus membresías,
en una escritura. Cada acción afecta a un espacio a la vez.
Los menús de tarjetas reciben el ID de su espacio; no deducir ese destino de
library.view, que puede apuntar a otra zona. El catálogo y las pestañas se conservan.

## Recuperación y persistencia

El historial de Deshacer/Rehacer es de sesión. Las operaciones compuestas usan
checkpoints persistentes; las capturas locales pequeñas siguen en memoria. Mantener
capturas de alcance limitado para operaciones predecibles y completas para terminal,
integraciones, hooks, auto-stash y otras escrituras cuyo alcance no se conoce antes.
Cubrir colisiones con ignorados, flags del índice y los tres padres de un stash.
La limpieza automática comprueba los límites de cantidad, tamaño y edad antes de
validar los hashes. Toda eliminación sigue exigiendo la validación completa.
Verificar cada objeto compartido una vez por recorrido e iniciar el intervalo
entre limpiezas automáticas al terminar cada recorrido.

Antes de cambiar de revisión con auto-stash, verificar que Git dejó limpio el
trabajo rastreado. Si tras el guardado persisten cambios, cancelar el checkout
y recuperar el estado anterior con su checkpoint, conservando los bytes del
árbol de trabajo, el índice y la pila de stashes. No abrir el resolutor en este caso.

Una integración puede terminar antes de que la reaplicación de su auto-stash
genere conflictos. WorkingStatus.recoveryOperation = autoStash identifica esa
recuperación independiente, también tras reabrir el repositorio. Abortar cancela
la reaplicación, conserva el HEAD ya actualizado y mantiene el stash original;
terminar retira únicamente ese stash después de resolver todos los conflictos.
Registrar solo un auto-stash cuyo origen e identidad se hayan comprobado; los
conflictos externos sin recuperación conocida no autorizan un reset ni un aborto
ficticio. Conservar el diagnóstico Git aunque el comando haya devuelto exitCode 0.
Las refs de recuperación automática pertenecen al gitdir canónico de cada
worktree; publicarlas y retirarlas mediante transacciones con OIDs esperados,
sin seguir referencias simbólicas hacia ramas del usuario.

src-tauri/src/git/recovery_store.rs guarda las copias bajo
app_local_data_dir()/recovery, separadas por gitdir e identidad de instancia.
Resolver gitdir y common-dir mediante Git: un worktree puede tener un archivo .git
y referencias/configuración compartidas. Un repositorio recreado en la misma ruta
no debe heredar automáticamente copias de otra instancia.
Al comprobar pertenencia de un worktree, exigir una ruta absoluta y comparar
también las rutas canónicas existentes. Git puede devolver /private/var en macOS
o una forma distinta de la ruta Windows. Conservar las protecciones de principal,
actual, bloqueo y trabajo pendiente al aceptar un alias del mismo directorio.

Las capturas operativas son internas, con depuración automática predeterminada
(100 puntos, 30 días y 1024 MiB por repositorio); los valores recovery heredados
se validan para conservar configuraciones inválidas, pero no son controles de UI.
Los límites son blandos: nunca eliminar puntos activos, pendientes, parejas
incompletas ni copias referidas por una restauración interrumpida. Ante corrupción
o ambigüedad, conservar el almacén afectado. No depurar refs/gitthul/undo/objects/:
pueden proteger puntos antiguos y otros worktrees. recovery_read y recovery_cleanup
solo sirven al resumen y limpieza manual de caché; no exponer restauración,
importación o exportación de capturas individuales por IPC.

Los respaldos de emergencia son independientes de la caché operativa.
backup_store.rs guarda manifiestos y chunks comprimidos/deduplicados bajo
app_local_data_dir()/backups. Un punto publicado debe ser autónomo: datos Git,
índice, trabajo local y archivos sin seguimiento no ignorados, con worktrees
normalizados a repositorios independientes, objetos alternativos locales,
submódulos inicializados y objetos LFS necesarios. No presentar como completo
un repositorio bare, clone superficial/parcial, submódulo ausente, LFS incompleto o configuración
externa no cubierta. Preservar symlinks como enlaces, sin recorrer sus destinos.
En Windows, codificar las claves relativas del inventario y manifiesto con /
para que rutas recorridas y sintéticas representen una sola entrada. Conservar
la representación nativa de rutas absolutas y destinos de symlinks. La validación
sigue rechazando entradas equivalentes duplicadas. Desactivar hooks al verificar
mediante una carpeta vacía real, nunca un dispositivo NUL. Los fixtures Git usan
un archivo global inexistente de su carpeta en lugar de dispositivos del sistema.
Validar Git y contenido antes de publicar; restaurar exclusivamente en una carpeta
nueva, con rutas de manifiesto verificadas y sin reemplazar destinos existentes.
Una captura no debe ejecutar hooks, contactar al remoto ni mantener un bloqueo de
escritura Git durante toda la copia. Revalidar fuentes para rechazar cambios
concurrentes; cancelar al cambiar política o terminar la aplicación.

BackupSchedulingBridge programa las pestañas abiertas/restauradas sin bloquear
navegación. backup.rs ejecuta una sola tarea con prioridad baja: primera
comprobación tras 30 segundos, luego cada hora en sesiones largas, con mínimo
24 horas entre puntos nuevos y solo cuando hay cambios. La retención 7 diarios,
4 semanales y 3 mensuales comparte un límite GLOBAL de 1024 MiB iniciales;
sujeta a espacio, sin duplicar puntos entre categorías. Proteger indefinidamente
el último punto válido de cada repositorio aunque desaparezca, se olvide o quede
inactivo. La depuración global corre al arrancar y diariamente. Si no cabe una
copia completa, conservar la anterior e informar falta de espacio. La consulta
IPC devuelve metadatos en memoria, sin esperar compresión ni validación de datos.
Antes de rechazar una captura por espacio, calcular los bytes únicos nuevos y
los temporales de verificación, y planificar la eliminación mínima de extras
globales por antigüedad. No eliminar puntos para un intento que ya se sabe que
no cabe; conservar todos los últimos puntos y sus empates hasta que el nuevo
punto sea durable y verificado. Proteger también los chunks que usará el
candidato al retirar otros puntos. lastAutoPrune informa la última liberación
automática de espacio sin suponer que la captura posterior terminó bien.
Mantener un bloqueo de archivo del almacén durante su vida para impedir que otro
proceso elimine temporales de una captura activa. Una configuración ilegible
suspende también la depuración de respaldos hasta guardar una política válida.
Un manifiesto dañado no oculta respaldos independientes sanos; mostrar advertencia
y suspender eliminación/capturas ante contenido ambiguo. Limpiar caché nunca borra
respaldos. Mantener dominio, BackupPort, mock, adaptador Tauri, IPC y cinco idiomas
alineados y comprobar restauración con el repositorio fuente eliminado.

BackupPort.delete y backup_delete retiran un punto anterior y devuelven el catálogo
actualizado. El backend revalida bajo el bloqueo del almacén, protege todos los
puntos con la fecha máxima de cada repository_id y verifica la integridad de los
datos conservados antes de borrar. Nunca retirar chunks compartidos con otro
punto ni barrer archivos inciertos durante el borrado individual. Rechazar datos
corruptos, políticas suspendidas y operaciones manuales simultáneas. Una acción
manual reserva su turno antes de cancelar una captura automática; espera a que
terminen esa captura o el mantenimiento ya iniciado y su publicación del catálogo.
Impedir que arranque otra captura durante la reserva, despertar a todos los
esperadores y comprobar cierre/fallos antes de borrar. Devolver el snapshot antes
de soltar la reserva para que la cola no publique un estado intermedio al caller.
La confirmación muestra repositorio y fecha; un fallo conserva
el diálogo y las respuestas atrasadas no reemplazan el catálogo de la operación.
La barra de uso toma totalBytes del almacén y el límite global configurado, sin
sumar tamaños de puntos que pueden compartir datos ni confundirlo con disco libre.

BackupSnapshot.scanning distingue la revisión nativa del catálogo de una lista
vacía: empieza activo antes de la primera lectura y cubre mantenimiento y
actualizaciones del catálogo, conservando los datos previos. Termina también
ante errores, que siguen siendo explícitos. RecoverySection muestra ProgressBar
indeterminado durante la primera carga o una actualización solicitada; los sondeos
automáticos posteriores son silenciosos, incluidos los scanning posteriores.
Sondear mientras scanning aunque los respaldos estén desactivados; una lectura
pendiente debe poder terminar si cambia la frecuencia de sondeo. No mostrar
ausencia de puntos durante la primera revisión ni congelar estados anteriores al
recibir un snapshot completo. Con catálogo confirmado, delete y prune comparten
disponibilidad: scanning y status.running no bloquean esas acciones; la seguridad
y la prioridad frente a tareas automáticas pertenecen al backend.
BackupPort.prune y backup_prune depuran todos los puntos no protegidos con una
sola reserva y bloqueo, revalidación y verificación completa antes del primer
borrado. Mantener latest por repositorio, empates y chunks compartidos; no barrer
huérfanos ajenos. La confirmación y el progreso de depuración son independientes
de Limpiar caché, y devuelven el catálogo real actualizado.

BackupPort.previewLimit y backup_preview_limit calculan un BackupLimitPlan
con uso actual/proyectado, mínimo conservable, cantidad de puntos y token del
catálogo. El preview no borra ni cambia la política. Reducir maxMiB mediante
SettingsPort.patch conserva el flujo serializado de ajustes; backupLimitToken
autoriza solamente el plan revisado. No agrupar ese token con otro límite.
Un parche con maxMiB espera su propia persistencia antes de resolver; publicar
el valor en la UI solo después de esa confirmación, sin atribuirle fallos de
parches ajenos que un flush posterior pudiera ejecutar.
Mantener o aumentar maxMiB no requiere preview ni borra puntos, incluso si el
catálogo está dañado o no disponible; los demás ajustes deben seguir guardándose.
settings_write revalida bajo reserva/bloqueo, rechaza límites inferiores al mínimo
y exige nueva confirmación si cambió el plan. Guardar el límite y depurar fuera
del hilo de la ventana; ante fallo de persistencia no borrar, y ante fallo posterior
restaurar el archivo completo de ajustes y refrescar el catálogo. El error sigue
siendo explícito aunque ya se hayan retirado algunos puntos anteriores.
Mantener rollback exacto de preferencias y no reintroducir en parches posteriores
un límite que fue rechazado. La UI distingue revisión del límite, confirmación,
cancelación, mínimo imposible y plan desactualizado; los últimos puntos y empates
son intocables también en esta operación.

Los ajustes y biblioteca usan los directorios de configuración del usuario;
los logs, recovery y backups usan sus directorios de datos. Resolverlos con Tauri, sin rutas
personales fijas ni almacenamiento dentro del repositorio fuente. Una configuración
ilegible suspende la depuración automática y permite arrancar; conservar sus bytes
antes de repararla y mantener la suspensión al escribir otras preferencias.
La recuperación de ajustes nativos exige un observador del error original para
registrar el fallo de lectura. La base editable desactiva también los respaldos;
no presentar una lectura fallida como una carga normal ni fingir persistencia.

## Acceso al sistema

Los comandos internos usan `process::command` para ejecutar Git, SSH y sus
auxiliares sin crear ventanas de consola en Windows (`CREATE_NO_WINDOW`).
Conservar los pipes, argumentos y códigos de salida de cada operación. El shell
interactivo usa `portable-pty`/ConPTY y no pasa por esta fábrica.
Al entregar el cwd al shell Windows, usar la forma de unidad o UNC sin prefijo
verbatim solo si resuelve al mismo directorio. Conservar el cwd canónico para
identidad y recovery; esta adaptación no elimina la limitación de CMD con UNC.

Leer la identidad efectiva de Git. Seleccionar un perfil escribe user.name/user.email
en la configuración local o de worktree; no pasar el perfil como autor de todos los
commits. Amend conserva el autor original salvo una acción explícita distinta.

Conservar los credential helpers y useHttpPath del sistema al consultar accesos.
Los accesos propios distinguen repositorio canónico y URL completa. No mezclar
autenticación SSH con firma de commits; quitar una llave del catálogo no borra su
archivo privado. Los auxiliares de autenticación usan credenciales ficticias al probarse.

El PTY ejecuta el shell del usuario; transportar bytes y secuencias ANSI sin reconstruir
comandos. Mantener TERM=xterm-256color, COLORTERM=truecolor y tamaño tomado del PTY.
Leer el portapapeles solo al pegar; Ctrl+C sin selección debe poder interrumpir.
La captura de recuperación y el arranque/cierre del PTY se ejecutan con
spawn_blocking. La terminal muestra progreso mientras prepara la sesión;
cerrarla durante ese periodo cancela su arranque. Conservar la captura completa
antes de abrir el shell y permitir sus respuestas de protocolo durante el inicio.
TerminalPaneTree mantiene los emuladores en una lista estable por pane.id y
mueve sus contenedores mediante portales al árbol de distribución. Dividir,
redimensionar o cerrar un vecino no debe desmontar las sesiones que sobreviven;
solo retirar un panel o cerrar la superficie libera su PTY.
Crear y detener observadores recursivos del repositorio también se ejecuta fuera
del hilo de la ventana, incluido el cambio entre GitWorking y Terminal.
En ConPTY, drenar la salida antes de redimensionar o escribir y mantener la
lectura hasta EOF incluso si se desconecta la UI: el cierre puede emitir un
último frame y bloquear Windows anteriores a 11 24H2 si nadie consume el pipe.
La prueba PTY sin interfaz responde la consulta inicial de cursor que activa
portable-pty con PSEUDOCONSOLE_INHERIT_CURSOR; en la aplicación responde xterm.
Los logs conservan errores útiles y redactan secretos antes de persistir o notificar;
no registrar contenido libre de archivos, credenciales, mensajes de commit, PTY o
portapapeles. Un fallo del logger no cambia el resultado de una operación Git.
Serializar cada entrada JSONL redactada en memoria y escribirla completa bajo el
mismo bloqueo, conservando rotación, permisos y errores de escritura; no enviar
cada fragmento del serializador directamente al archivo.
El formato 3 conserva diagnóstico estructurado, causas, etapa, argumentos protegidos,
exitCode/signal o ioKind/osCode y correlación frontend/nativa. Mantener los códigos
de error y cancelación existentes al añadir evidencia; los sondeos negativos esperados
no son fallos. Los errores de parsers pueden contener bytes privados: filtrar también
las fuentes internas. No capturar stdout de Git como diagnóstico genérico.
Los fallos incluyen un contexto previo acotado sin datos libres, incluso en modo normal.
Limpiar registros elimina también ese contexto. La exportación JSONL agrega una
primera entrada diagnostic.report con entorno y resumen; conserva las entradas
seleccionadas y hace explícitos los límites, recortes y pérdidas conocidas.

## Convenciones

Seguir TypeScript estricto, imports de tipos explícitos, ESLint y Prettier ya
configurados. Seguir el estilo del módulo Rust y comprobar formato con cargo fmt.
Reutilizar puertos y componentes existentes. Mantener cambios funcionales y
refactorizaciones independientes cuando no sean necesarios para la misma tarea.
Conservar package-lock.json y Cargo.lock; no actualizarlos sin una causa del cambio.
Los módulos auxiliares compartidos usan nombres distintos de los componentes,
por ejemplo Menu.tsx y menuUtils.ts. No distinguir módulos únicamente por
mayúsculas o por .ts/.tsx: TypeScript puede resolverlos como el mismo archivo
en los sistemas de archivos habituales de Windows y macOS.

## Diseño e internacionalización

Usar tokens de src/design y patrones de src/ui; no añadir colores literales o
controles inconsistentes. Respetar temas, variantes, densidades y fuentes locales.
Comprobar teclado, foco, accesibilidad, paneles estrechos y edición de texto segura.
Los atajos no deben interceptar entrada normal ni composición de texto. No comunicar
un estado solo por color; mantener foco visible y contraste verificable.

El grafo de Terminal usa anillos para todos los commits. WIP es un círculo sólido
y stash un cuadrado sólido; las ramas se distinguen por tono. Las conexiones entre
commits son continuas; los enlaces WIP/stash son finos y punteados. Conservar el
dibujante compartido y la simbología especial al ajustar su paleta. El motor
conserva el tipo de cada enlace hasta el nodo de llegada; HEAD continúa hacia
sus padres con enlaces de rama normales.
Terminal usa DataGrid para compartir los anchos entre cabeceras y filas;
el separador Grafo/Mensaje reparte el espacio dentro del panel y recuerda
el ajuste mediante PaneStorage. No añadir una barra horizontal al grafo.
El progreso del grafo ocupa el espacio bajo el filtro mediante posición absoluta;
su aparición y desaparición no debe alterar la geometría de cabeceras ni filas.

Todo texto de la interfaz de usuario del producto usa i18n. Las muestras internas
de la galería conservan su convención actual; no requieren una traducción global
por esta reorganización. Mantener es-MX, es-ES, en, de y fr coherentes en claves,
parámetros, etiquetas, ayuda y menús. Usar terminología habitual de Git en cada
comunidad lingüística. Redactar cada idioma a partir del significado de la operación,
sin traducir mecánicamente desde español. Conservar términos reconocibles como
commit, stash, rebase, merge, fetch, pull, push, diff, tag, HEAD, upstream y worktree
cuando su comunidad los utiliza. Distinguir autor/committer, Stage/árbol de trabajo,
autenticación/firma y cancelar/rechazar/fallar. Los parámetros deben concordar entre
los cinco catálogos; src/i18n/i18n.test.ts comprueba claves, vacíos y placeholders.

## Desarrollo y validación

Las herramientas seleccionadas son Node.js 24.22.1 (en .nvmrc), npm 11.19.1 y
Rust/Cargo 1.97.0 (en rust-toolchain.toml), además de Git y las dependencias nativas
de Tauri 2 para la plataforma. rust-version = 1.89 declara el límite del grafo
y de File::try_lock para la exclusión del almacén entre procesos,
sin afirmar que se haya certificado como mínimo efectivo en todos los sistemas.
Python y Bash sirven a herramientas externas opcionales, no a las comprobaciones
ordinarias. OpenSSH proporciona ssh y ssh-keygen para los remotos y las funciones
de llaves SSH de la aplicación.
package.json limita Node a la rama 24 corregida desde 24.22.1. npm 11 permite
el instalador de esbuild mediante allowScripts fijado a su versión del lockfile;
revisar ese instalador antes de autorizar una versión nueva.
build.rs incorpora windows-common-controls.manifest mediante /MANIFESTINPUT
también a los ejecutables de pruebas Windows, como hace Tauri en su propio
workspace. En MSVC, WindowsAttributes::new_without_app_manifest conserva los
recursos de icono/versión y evita duplicar el manifiesto en resource.lib y el
enlazador. Evitar atributos con comillas anidadas en /MANIFESTDEPENDENCY: el
enlazador puede dividirlos en argumentos de archivos. Los recursos del binario
Tauri no alcanzan por sí solos los tests de la
librería. Los fixtures comparan rutas canónicas. Las pruebas de bytes no UTF-8
se ejecutan en todas las plataformas; los fixtures con nombres no UTF-8 en disco
excluyen macOS porque APFS/HFS+ rechaza esos nombres antes de que intervenga Git.
Los fixtures con bytes LF usan core.autocrlf=false o atributos eol=lf propios;
no dependen de la conversión global del runner Windows. Los nombres con tab o
salto de línea se prueban en disco únicamente donde el sistema los admite;
Windows conserva cobertura con nombres Unicode y espacios. Los IDs de recovery
del contrato usan / en todas las plataformas, incluidos los fixtures.
Al crear o clonar, usar el nombre de destino relativo al padre ya validado y
establecido como cwd. Git for Windows rechaza los destinos canónicos con prefijo
verbatim; conservar las rutas canónicas para identidad y comprobaciones de seguridad.

Instalar con npm ci. npm run tauri dev ejecuta el escritorio con Git real;
npm run dev inicia solo su servidor web y requiere el puente nativo. Usar
npm run dev:mock para trabajar en navegador con datos simulados y abrir la
galería en /dev/tokens. El puerto fijo es 5183. La galería y los mocks quedan
fuera de las compilaciones de producción, incluido --mode mock al construir.

Desde la raíz: npm run typecheck, npm run lint, npm run format:check,
npm test y npm run build. Desde src-tauri: cargo fmt --all -- --check,
cargo check --locked y cargo test --locked.
La aplicación nativa se construye con npm run tauri build -- --no-bundle;
npm run tauri build crea paquetes locales según src-tauri/tauri.conf.json.
Los activos, lanzadores, fuentes y avisos de licencias se resuelven desde este
repositorio. Los binarios empaquetados funcionan sin Vite ni carpetas privadas.

.github/workflows/ci.yml valida versiones, SHA-256 y cobertura de avisos,
frontend y Rust en Linux x64, Windows x64 y macOS Intel/Apple Silicon. Sus
acciones se fijan por commit; contrastar las revisiones upstream al actualizarlas.
La versión Node sigue .nvmrc y Rust sigue rust-toolchain.toml. Los lockfiles son
obligatorios: npm ci, cargo --locked y tauri build pasando -- --locked a Cargo.
El CLI Tauri está fijado en 2.12.1 por las correcciones del empaquetador AppImage
para Mesa reciente y módulos GIO. Al actualizarlo, conservar las comprobaciones
del paquete: no incluir libwayland-client, no forzar X11 y cargar módulos GIO
del AppImage. CI genera y comprueba el AppImage en cada ejecución Linux, aunque
los demás instaladores se generen solo para Release. Verificar el arranque nativo
en un Linux reciente además de construir en el runner de compatibilidad Ubuntu 22.04.
Los AppImages para Ubuntu 22.04/24.04 se compilan y empaquetan completos en
Ubuntu 22.04. Trasladar solo el ejecutable no basta: el empaquetador incorpora
bibliotecas de su entorno. Comprobar que todos los ELF del paquete requieren
como máximo GLIBC 2.35 y probar el arranque con un perfil aislado en Ubuntu 24.04.
beforeBundleCommand prepara Google Brotli 1.0.10 en cada empaquetado Linux x64 desde la fuente
oficial y los SHA-256 de .github/appimage-brotli.json, en src-tauri/target, sin
instalar bibliotecas en el sistema. Requiere CMake, compilador C, curl, tar,
binutils y patchelf. El AppImage incorpora las tres bibliotecas, su licencia y
el manifiesto de origen; DEB/RPM siguen usando las bibliotecas de la distribución.
El gancho también se ejecuta al pedir solo DEB/RPM porque Tauri no le comunica
los formatos seleccionados; esas compilaciones requieren las mismas herramientas.
No sustituirlas por libbrotli1 de Ubuntu 22.04: contiene una versión anterior
a la corrección de CVE-2026-111497. Para una compilación sin red se admite
GITTHUL_BROTLI_ARCHIVE; su contenido debe coincidir con el mismo SHA-256 fijado.
.github/scripts/inventory-appimage.js valida los bytes finales contra los
preparados, rechaza copias adicionales de Brotli y verifica GLIBC, GIO y Wayland;
requiere squashfs-tools y genera los avisos junto al AppImage. Ejecutarlo también
al validar paquetes locales. El inventario distingue Brotli compilado desde
upstream de las bibliotecas de la distribución. Las pruebas de estas guardas se
ejecutan con node --test .github/scripts/appimage-security.test.js.

.github/workflows/release.yml se activa con tags vX.Y.Z o manualmente con un tag
existente. Resuelve su commit, exige coincidencia con la versión y notas en
docs/releases/X.Y.Z.md, y reutiliza CI para construir todos los instaladores.
Solo tras pasar todos los jobs crea una release borrador con sumas SHA-256.
No modifica una release ya publicada. El token automático de GitHub basta;
contents:write se concede únicamente al job que prepara el borrador.
Windows no tiene certificado comercial; macOS usa firma ad hoc, sin notarización.
Revisar instalación nativa, avisos y fuentes de bibliotecas adicionales de AppImage
antes de publicar el borrador. No confundir compilación con pruebas de instalación.

Ejecutar las comprobaciones pertinentes al cambio y las requeridas para cerrar
su alcance. Las pruebas mock/browser no demuestran integración Git o conducta
nativa. Para cambios visuales, inspeccionar geometría renderizada y variantes
afectadas; para comportamiento de plataforma, probar en esa plataforma.

Para comprobar independencia, usar una copia o clon descartable con almacén Git
propio, sin alternates, symlinks privados, node_modules, dist, target ni gen heredados.
Instalar dependencias y construir desde sus archivos, con herramientas de sistema.
Comparar contenido, índice y referencias con Git CLI cuando se validen escrituras.
Usar remotos bare locales para comprobaciones de red; no sustituirlas por cuentas
o repositorios personales. Los scripts de escenarios particulares son opcionales
y ninguna validación ordinaria de Producto puede depender de su ubicación externa.

## Entrega de cambios

Explicar el problema, el comportamiento resultante, la validación y los límites
reales. Actualizar contratos y documentación de comportamiento junto al código.
No registrar bitácoras personales, secretos o artefactos generados en el producto.
Conservar una historia comprensible y commits acordes al alcance solicitado.
Las ramas de agentes usan feature/ salvo indicación humana distinta. Mantener la
documentación de uso junto al comportamiento; los registros de ejecución y criterios
detallados de investigación quedan fuera del producto.

La creación de un repositorio local no autoriza publicación, push, releases ni
distribución externa. Las pruebas ignoradas que necesitan red o un repositorio
externo solo se ejecutan cuando ese alcance esté autorizado.
