import { fireEvent, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import { Menu } from './Menu';
import type { MenuEntry } from './menuUtils';

const items: MenuEntry[] = [
  {
    kind: 'submenu',
    key: 'nodes',
    label: 'Nodos',
    items: [{ key: 'circle', label: 'Círculos', onSelect: vi.fn() }],
  },
  { key: 'reset', label: 'Restaurar anchos', onSelect: vi.fn() },
];

describe('Menu', () => {
  it('enfoca la primera opción de cada menú sólo después de hacer visible su capa', async () => {
    const user = userEvent.setup();
    // Se invoca con .call(this) para conservar el receptor original bajo el espía.
    // eslint-disable-next-line @typescript-eslint/unbound-method
    const focus = HTMLElement.prototype.focus;
    const focused: { label: string | null; visibility: string }[] = [];
    const spy = vi.spyOn(HTMLElement.prototype, 'focus').mockImplementation(function (
      this: HTMLElement,
      options,
    ) {
      const layer = this.closest('[role="menu"]')?.parentElement;
      if (layer) focused.push({ label: this.textContent, visibility: layer.style.visibility });
      focus.call(this, options);
    });
    try {
      render(
        <Menu items={items} label="Configuración" anchor={{ x: 20, y: 30 }} onClose={vi.fn()} />,
      );
      const nodes = screen.getByRole('menuitem', { name: 'Nodos' });
      expect(nodes).toHaveFocus();

      await user.keyboard('{ArrowRight}');
      expect(screen.getByRole('menuitem', { name: 'Círculos' })).toHaveFocus();
      expect(focused.map(({ label }) => label)).toContain('Nodos');
      expect(focused.map(({ label }) => label)).toContain('Círculos');
      expect(focused.every(({ visibility }) => visibility === 'visible')).toBe(true);

      await user.keyboard('{ArrowLeft}');
      expect(nodes).toHaveFocus();
    } finally {
      spy.mockRestore();
    }
  });

  it('reposicionar una capa abierta no le devuelve el foco', () => {
    const onClose = vi.fn();
    const view = (x: number) => (
      <>
        <button type="button">Fuera del menú</button>
        <Menu items={items} label="Configuración" anchor={{ x, y: 30 }} onClose={onClose} />
      </>
    );
    const { rerender } = render(view(20));
    const outside = screen.getByRole('button', { name: 'Fuera del menú' });
    outside.focus();

    rerender(view(200));
    fireEvent.scroll(window);
    fireEvent.resize(window);

    expect(screen.getByRole('menu', { name: 'Configuración' })).toBeVisible();
    expect(outside).toHaveFocus();
    expect(onClose).not.toHaveBeenCalled();
  });
});
