# Apariencia y espacio de trabajo

La versión 1.3.0 refina las cabeceras, los controles, la selección y los estados de
GitThul. La barra inferior, los paneles de trabajo y las acciones habituales
conservan su ubicación. Terminal sigue siendo una pestaña independiente y el
resolver mantiene ambas versiones arriba y el resultado editable debajo.

## Ramas organizadas por carpetas

Las ramas con un prefijo común siguen agrupándose en el panel izquierdo. Por
ejemplo, `fix/rama1` y `fix/rama2` aparecen dentro de **fix**. Pulsa la flecha para
plegar o desplegar el grupo. Con el foco en el árbol, las flechas izquierda y
derecha permiten recorrer esa jerarquía; Enter alterna una carpeta.

## Trabajar en una ventana pequeña

La ventana admite un mínimo de 900 × 600. Puedes mover los separadores y plegar
los paneles de referencias y detalles cuando necesites más espacio para el diff.
El plegado es manual: reducir la ventana no cierra paneles ni cambia la selección.
Los filtros y el borrador del commit se conservan al volver a desplegarlos.
Plegar referencias o detalles tampoco cierra el diff que estés revisando.

El historial conserva un ancho mínimo legible para sus columnas. Si no caben,
puedes desplazar la tabla horizontalmente sin perder su desplazamiento vertical.
El grafo mantiene además su propio desplazamiento entre carriles.

Las pestañas mantienen su anchura legible. Cuando no caben, la tira se desplaza
horizontalmente; el foco del teclado mantiene visible la pestaña activa. Las
acciones globales siguen disponibles en la barra inferior.

En una ventana grande, el reparto inicial deja más anchura para el área central.
Los separadores y anchos de columna que ya hayas ajustado siguen teniendo
preferencia sobre ese reparto inicial.

## Elegir paleta y tamaño

Abre **Configuraciones → Apariencia**. Thul, Sargazo, Abismo, Dual, Grimorio,
Arcano y Contraste conservan sus modos claro y oscuro y sus variantes. Al pasar
el puntero sobre una paleta puedes previsualizarla; elegirla guarda el cambio.

La variante **Dense** cambia el tratamiento del color. La **densidad** controla
por separado el espacio entre elementos. También puedes elegir las fuentes y
los tamaños de la interfaz y del código de forma independiente. Los ajustes se
aplican al momento y conservan tus preferencias anteriores.

## Reconocer acciones y estados

La selección y el foco del teclado tienen señales distintas. Los estados de
carga, error y deshabilitado conservan sus etiquetas y ayudas; el color no
sustituye la explicación de una operación.

**Quitar del staging** conserva los cambios en tus archivos. **Descartar** elimina
los cambios seleccionados y tiene un tratamiento destructivo. Restaurar un
respaldo sigue creando una carpeta nueva; no reemplaza el repositorio original.

- [Diff e historial](diff-historial.md).
- [Resolver conflictos](resolver-conflictos.md).
- [Terminal](terminal.md).
- [Respaldos y caché](recuperacion-persistente.md).
