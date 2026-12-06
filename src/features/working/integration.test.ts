import { describe, expect, it } from 'vitest';

import { canDropReference, integrationOffer, isDragRef, type DragRef } from './integration';

describe('isDragRef', () => {
  it('acepta una rama válida', () => {
    expect(isDragRef({ kind: 'branch', name: 'main' })).toBe(true);
  });

  it('acepta un tag válido', () => {
    expect(isDragRef({ kind: 'tag', name: 'v1.0.0' })).toBe(true);
  });

  it('conserva referencias completas opcionales y rechaza identidades mal formadas', () => {
    expect(isDragRef({ kind: 'branch', name: 'origin/dev', ref: 'refs/remotes/origin/dev' })).toBe(
      true,
    );
    expect(isDragRef({ kind: 'branch', name: 'dev', ref: 42 })).toBe(false);
  });

  it('rechaza null', () => {
    expect(isDragRef(null)).toBe(false);
  });

  it('rechaza un objeto sin kind', () => {
    expect(isDragRef({ name: 'main' })).toBe(false);
  });

  it('rechaza un objeto sin name', () => {
    expect(isDragRef({ kind: 'branch' })).toBe(false);
  });

  it('rechaza un kind inválido', () => {
    expect(isDragRef({ kind: 'stash', name: 'stash@{0}' })).toBe(false);
  });

  it('rechaza un nombre que no es cadena', () => {
    expect(isDragRef({ kind: 'branch', name: 42 })).toBe(false);
  });

  it('rechaza primitivos', () => {
    expect(isDragRef(undefined)).toBe(false);
    expect(isDragRef('')).toBe(false);
    expect(isDragRef(123)).toBe(false);
  });
});

describe('integrationOffer', () => {
  it('devuelve null cuando source y target son la misma rama', () => {
    const ref: DragRef = { kind: 'branch', name: 'main' };

    expect(integrationOffer(ref, ref)).toBe(null);
  });

  it('devuelve null cuando source y target son el mismo tag', () => {
    const ref: DragRef = { kind: 'tag', name: 'v1.0.0' };

    expect(integrationOffer(ref, ref)).toBe(null);
  });

  it('ofrece merge-rebase-compare entre dos ramas distintas', () => {
    const source: DragRef = { kind: 'branch', name: 'feature' };
    const target: DragRef = { kind: 'branch', name: 'main' };

    expect(integrationOffer(source, target)).toBe('merge-rebase-compare');
  });

  it('distingue una rama local y una remota que comparten el nombre', () => {
    const local: DragRef = { kind: 'branch', name: 'origin/dev', ref: 'refs/heads/origin/dev' };
    const remote: DragRef = { kind: 'branch', name: 'origin/dev', ref: 'refs/remotes/origin/dev' };

    expect(integrationOffer(remote, local)).toBe('merge-rebase-compare');
    expect(integrationOffer(local, remote)).toBe('compare-only');
    expect(integrationOffer(local, { ...local, name: 'dev' })).toBeNull();
  });

  it('ofrece compare-only cuando el source es un tag', () => {
    const source: DragRef = { kind: 'tag', name: 'v1.0.0' };
    const target: DragRef = { kind: 'branch', name: 'main' };

    expect(integrationOffer(source, target)).toBe('compare-only');
  });

  it('ofrece compare-only cuando el target es un tag', () => {
    const source: DragRef = { kind: 'branch', name: 'feature' };
    const target: DragRef = { kind: 'tag', name: 'v2.0.0' };

    expect(integrationOffer(source, target)).toBe('compare-only');
  });

  it('ofrece compare-only entre dos tags distintos', () => {
    const source: DragRef = { kind: 'tag', name: 'v1.0.0' };
    const target: DragRef = { kind: 'tag', name: 'v2.0.0' };

    expect(integrationOffer(source, target)).toBe('compare-only');
  });

  it('un branch y un tag con el mismo nombre no son la misma referencia', () => {
    const source: DragRef = { kind: 'branch', name: 'release' };
    const target: DragRef = { kind: 'tag', name: 'release' };

    expect(integrationOffer(source, target)).toBe('compare-only');
  });
});

describe('canDropReference', () => {
  const source: DragRef = { kind: 'branch', name: 'feature', ref: 'refs/heads/feature' };
  const target: DragRef = { kind: 'branch', name: 'dev', ref: 'refs/heads/dev' };

  it('admite una rama local de destino distinta de HEAD o con HEAD desacoplado', () => {
    expect(canDropReference(source, target, 'main')).toBe(true);
    expect(canDropReference(source, target, null)).toBe(true);
  });

  it('en HEAD desacoplado exige que la suelta pueda iniciar un merge en una local explícita', () => {
    const remote: DragRef = { kind: 'branch', name: 'origin/dev', ref: 'refs/remotes/origin/dev' };
    const tag: DragRef = { kind: 'tag', name: 'v1', ref: 'refs/tags/v1' };

    expect(canDropReference(source, remote, 'main')).toBe(true);
    expect(canDropReference(source, remote, null)).toBe(false);
    expect(canDropReference(source, tag, null)).toBe(false);
    expect(canDropReference(tag, target, null)).toBe(false);
    expect(canDropReference(source, { kind: 'branch', name: 'dev' }, null)).toBe(false);
    expect(canDropReference(target, target, null)).toBe(false);
  });
});
