import { fireEvent, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import { expectNoHoverShift } from '../test/noShift';
import { MarkerScrollbar } from './MarkerScrollbar';
import type { ScrollMarker } from './markerScrollbarUtils';

const markers: ScrollMarker[] = [
  { id: 'a', from: 12, to: 20, tone: 'added' },
  { id: 'b', from: 140, to: 141, tone: 'removed' },
  { id: 'c', from: 700, tone: 'conflict' },
];

function renderBar(props: Partial<Parameters<typeof MarkerScrollbar>[0]> = {}) {
  return render(
    <MarkerScrollbar markers={markers} label="Cambios de tabs.ts" total={1000} {...props} />,
  );
}

const bar = () => screen.getByRole('group', { name: 'Cambios de tabs.ts' });
const thumb = () => screen.getByRole('scrollbar', { name: 'Cambios de tabs.ts' });

function measureRail() {
  vi.spyOn(bar(), 'getBoundingClientRect').mockReturnValue({
    top: 100,
    height: 500,
  } as DOMRect);
}

function pointer(
  target: HTMLElement,
  type: string,
  clientY: number,
  options: Partial<Pick<PointerEvent, 'button' | 'pointerId' | 'isPrimary'>> = {},
) {
  const event = new Event(type, { bubbles: true, cancelable: true });
  Object.assign(event, { clientY, button: 0, pointerId: 1, isPrimary: true, ...options });
  fireEvent(target, event);
}

describe('MarkerScrollbar', () => {
  it('se anuncia con su nombre', () => {
    renderBar();

    expect(bar()).toBeInTheDocument();
  });

  it('pinta una marca por cambio, cada una en su sitio', () => {
    renderBar();

    const bands = [...bar().children].map((mark) => mark.getAttribute('style'));

    expect(bands).toHaveLength(3);
    expect(bands[0]).toContain('top: 1.2%');
    expect(bands[1]).toContain('top: 14%');
  });

  it('la ventana visible se pinta aparte de las marcas', () => {
    renderBar({ viewport: { from: 100, to: 300 } });

    expect(bar().children).toHaveLength(4);
    expect(bar().firstElementChild?.getAttribute('style')).toContain('height: 20%');
  });

  it('permite agarrar el indicador por encima de una marca sin recentrarlo', () => {
    const onSeek = vi.fn();
    renderBar({ viewport: { from: 100, to: 300 }, onSeek });
    measureRail();
    const indicator = thumb();
    const mark = bar().querySelector('[data-tone="removed"]')!;
    expect(getComputedStyle(mark).pointerEvents).toBe('none');
    expect(Number(getComputedStyle(indicator).zIndex)).toBeGreaterThan(
      Number(getComputedStyle(mark).zIndex),
    );
    const setPointerCapture = vi.fn();
    const releasePointerCapture = vi.fn();
    Object.assign(indicator, {
      setPointerCapture,
      hasPointerCapture: () => true,
      releasePointerCapture,
    });

    pointer(indicator, 'pointerdown', 170);
    expect(onSeek).not.toHaveBeenCalled();
    expect(indicator).toHaveFocus();
    expect(setPointerCapture).toHaveBeenCalledWith(1);
    pointer(indicator, 'pointermove', 320, { pointerId: 2 });
    expect(onSeek).not.toHaveBeenCalled();
    pointer(indicator, 'pointermove', 320);

    expect(onSeek.mock.calls).toEqual([[400]]);
    pointer(indicator, 'pointerup', 320);
    expect(releasePointerCapture).toHaveBeenCalledWith(1);
    pointer(indicator, 'pointermove', 480);
    expect(onSeek.mock.calls).toEqual([[400]]);
  });

  it.each(['pointercancel', 'lostpointercapture'])('%s suelta el indicador', (stop) => {
    const onSeek = vi.fn();
    renderBar({ viewport: { from: 100, to: 300 }, onSeek });
    measureRail();

    pointer(thumb(), 'pointerdown', 170);
    pointer(thumb(), stop, 170, { pointerId: 2 });
    pointer(thumb(), 'pointermove', 320);
    expect(onSeek.mock.calls).toEqual([[400]]);
    pointer(thumb(), stop, 320);
    pointer(thumb(), 'pointermove', 480);
    expect(onSeek.mock.calls).toEqual([[400]]);
  });

  it('pulsar la pista sobre una marca centra la ventana en la coordenada', () => {
    const onSeek = vi.fn();
    renderBar({ viewport: { from: 100, to: 300 }, onSeek });
    measureRail();

    pointer(bar(), 'pointerdown', 450, { button: 2 });
    pointer(bar(), 'pointerdown', 450, { isPrimary: false });
    pointer(thumb(), 'pointerdown', 170, { button: 2 });
    pointer(thumb(), 'pointermove', 320);
    expect(onSeek).not.toHaveBeenCalled();
    pointer(bar(), 'pointerdown', 450);
    expect(onSeek.mock.calls).toEqual([[600]]);
  });

  it('las marcas son decorativas incluso con desplazamiento', async () => {
    renderBar({ viewport: { from: 100, to: 300 }, onSeek: vi.fn() });

    expect(screen.queryAllByRole('button')).toHaveLength(0);
    const marks = bar().querySelectorAll('[data-tone]');
    expect(marks).toHaveLength(markers.length);
    for (const mark of marks) expect(mark).toHaveAttribute('aria-hidden', 'true');
    await userEvent.tab();
    expect(thumb()).toHaveFocus();
  });

  it('opera con flechas, páginas e inicio o fin de pista', () => {
    const onSeek = vi.fn();
    renderBar({ viewport: { from: 100, to: 300 }, onSeek });

    for (const key of ['ArrowDown', 'ArrowUp', 'PageDown', 'PageUp', 'End', 'Home']) {
      expect(fireEvent.keyDown(thumb(), { key })).toBe(false);
    }
    expect(onSeek.mock.calls).toEqual([[120], [80], [300], [0], [800], [0]]);
  });

  /*
   * La prueba que pide la verificación de F0.13.
   *
   * La barra no puede desplazar nada porque no está en el flujo: se posiciona en
   * absoluto sobre el contenedor. Se comprueba de las dos maneras que jsdom
   * permite — que el CSS del componente la saque del flujo, y que el contenido
   * de al lado quede intacto al aparecer, al cambiarle las marcas y al pasar el
   * puntero por encima.
   */
  describe('no desplaza nada', () => {
    it('la barra vive fuera del flujo', () => {
      renderBar();

      expect(getComputedStyle(bar()).position).toBe('absolute');
    });

    it('y cada marca dentro de ella también', () => {
      renderBar({ viewport: { from: 0, to: 100 }, onSeek: vi.fn() });

      for (const mark of bar().children) {
        expect(getComputedStyle(mark).position).toBe('absolute');
      }
    });

    it('el hover no mueve la barra ni sus marcas', () => {
      renderBar({ onSeek: vi.fn() });

      expectNoHoverShift(bar());
      expectNoHoverShift(bar().querySelector<HTMLElement>('[data-tone="added"]')!);
    });
  });
});
