import { useRef, type KeyboardEvent, type PointerEvent } from 'react';

import { markerBand, seekPosition, viewportBand, type ScrollMarker } from './markerScrollbarUtils';
import styles from './MarkerScrollbar.module.css';

interface MarkerScrollbarProps {
  markers: readonly ScrollMarker[];
  /** Nombre accesible del conjunto, p. ej. «Cambios de src/app/tabs.ts». */
  label: string;
  /**
   * Unidad en la que vienen las marcas: líneas, píxeles, elementos. Por defecto
   * `1`, con lo que `from` y `to` se leen como fracciones de 0 a 1.
   *
   * Que sea el total del documento y no el alto del contenido es lo que hace
   * que la barra sirva sobre una lista virtualizada, donde el alto real del DOM
   * no tiene nada que ver con cuánto hay.
   */
  total?: number;
  /** La parte que se está viendo, en la misma unidad. */
  viewport?: { from: number; to: number };
  /** Desplazar la ventana, con la nueva posición en la unidad de `total`. */
  onSeek?: (position: number) => void;
  className?: string;
}

/**
 * Barra de posición con las marcas de los cambios.
 *
 * **No desplaza nada, y no puede hacerlo**: se coloca fuera del flujo sobre el
 * borde del contenedor que scrollea, así que ni montarla, ni quitarla, ni
 * cambiarle las marcas mueve un píxel de lo que hay debajo. Es la invariante 1
 * resuelta por construcción y no por disciplina de CSS, que es lo que conviene
 * en algo cuyo contenido cambia con cada archivo que se abre. El contenedor que
 * la aloja tiene que estar posicionado; lo demás lo pone ella.
 *
 * No scrollea por su cuenta ni sustituye a la barra del navegador: la del
 * sistema sigue ahí, y esta se le superpone. Traducir un clic en un salto es
 * cosa de quien la usa, porque en una lista virtualizada «ir a la línea 4 000»
 * no es asignar un `scrollTop`.
 */
export function MarkerScrollbar({
  markers,
  label,
  total = 1,
  viewport,
  onSeek,
  className,
}: MarkerScrollbarProps) {
  const visible = viewport ? viewportBand(viewport.from, viewport.to, total) : null;
  const windowSize = viewport ? Math.abs(viewport.to - viewport.from) : 0;
  const maximum = Math.max(total - windowSize, 0);
  const current = viewport
    ? Math.min(Math.max(Math.min(viewport.from, viewport.to), 0), maximum)
    : 0;
  const draggable = onSeek !== undefined && maximum > 0;
  const dragOrigin = useRef<{ pointerId: number; y: number; position: number } | null>(null);

  const seekTo = (position: number) => {
    onSeek?.(Math.min(Math.max(position, 0), maximum));
  };

  const seek = (event: PointerEvent<HTMLDivElement>) => {
    if (!onSeek || event.button !== 0 || event.isPrimary === false || dragOrigin.current) return;

    const rail = event.currentTarget.getBoundingClientRect();
    onSeek(seekPosition(event.clientY - rail.top, rail.height, total, windowSize));
  };

  const drag = (event: PointerEvent<HTMLDivElement>) => {
    const origin = dragOrigin.current;
    if (!visible || !origin || origin.pointerId !== event.pointerId) return;

    const rail = event.currentTarget.parentElement?.getBoundingClientRect();
    const travel = (rail?.height ?? 0) * (1 - visible.height / 100);
    if (travel <= 0) return;
    seekTo(origin.position + ((event.clientY - origin.y) / travel) * maximum);
  };

  const stopDrag = (event: PointerEvent<HTMLDivElement>) => {
    if (dragOrigin.current?.pointerId !== event.pointerId) return;
    dragOrigin.current = null;
    if (event.currentTarget.hasPointerCapture?.(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (!draggable || event.altKey || event.ctrlKey || event.metaKey) return;
    const page = windowSize || total;
    const step = page / 10;
    let position: number;
    if (event.key === 'ArrowUp') position = current - step;
    else if (event.key === 'ArrowDown') position = current + step;
    else if (event.key === 'PageUp') position = current - page;
    else if (event.key === 'PageDown') position = current + page;
    else if (event.key === 'Home') position = 0;
    else if (event.key === 'End') position = maximum;
    else return;
    event.preventDefault();
    event.stopPropagation();
    seekTo(position);
  };

  return (
    <div
      className={[styles.scrollbar, className].filter(Boolean).join(' ')}
      role="group"
      aria-label={label}
      data-seekable={onSeek ? '' : undefined}
      onPointerDown={seek}
    >
      {visible && (
        <div
          className={styles.viewport}
          role="scrollbar"
          aria-label={label}
          aria-orientation="vertical"
          aria-valuemin={0}
          aria-valuemax={maximum}
          aria-valuenow={current}
          aria-disabled={!draggable || undefined}
          tabIndex={draggable ? 0 : undefined}
          style={{ top: `${String(visible.top)}%`, height: `${String(visible.height)}%` }}
          onKeyDown={onKeyDown}
          onPointerDown={(event) => {
            if (!draggable || event.button !== 0 || event.isPrimary === false || dragOrigin.current)
              return;
            event.preventDefault();
            event.stopPropagation();
            event.currentTarget.focus({ preventScroll: true });
            dragOrigin.current = {
              pointerId: event.pointerId,
              y: event.clientY,
              position: current,
            };
            event.currentTarget.setPointerCapture?.(event.pointerId);
          }}
          onPointerMove={drag}
          onPointerUp={stopDrag}
          onPointerCancel={stopDrag}
          onLostPointerCapture={stopDrag}
        />
      )}

      {markers.map((marker) => {
        const band = markerBand(marker, total);
        const style = { top: `${String(band.top)}%`, height: `${String(band.height)}%` };

        return (
          <span
            key={marker.id}
            className={styles.marker}
            data-tone={marker.tone}
            style={style}
            aria-hidden="true"
          />
        );
      })}
    </div>
  );
}
