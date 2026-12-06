/**
 * Tipos y lógica del arrastre de referencias — F2.7.
 *
 * `DragRef` es lo que viaja cuando se arrastra una rama o un tag, y
 * `integrationOffer` decide qué acciones se ofrecen al soltar. El guardián
 * `isDragRef` lo necesita `useDropTarget`, que recibe `unknown` porque el
 * primitivo `DragLayer` no sabe qué es una rama.
 */

/** Lo que viaja cuando se arrastra una referencia. */
export type DragRef = {
  kind: 'branch' | 'tag';
  name: string;
  /** Identidad completa para comparar; la integración conserva el nombre. */
  ref?: string;
};

export function isDragRef(payload: unknown): payload is DragRef {
  if (payload === null || typeof payload !== 'object') return false;

  const p = payload as Record<string, unknown>;

  return (
    (p.kind === 'branch' || p.kind === 'tag') &&
    typeof p.name === 'string' &&
    (p.ref === undefined || typeof p.ref === 'string')
  );
}

export type IntegrationOffer = 'merge-rebase-compare' | 'compare-only';

/**
 * Qué acciones ofrecer cuando se suelta `source` sobre `target`.
 *
 * Devuelve `null` cuando no tiene sentido —la misma referencia sobre sí misma—.
 * Un tag en cualquiera de los dos lados o una rama remota como destino
 * reduce la oferta a solo comparar.
 */
export function integrationOffer(source: DragRef, target: DragRef): IntegrationOffer | null {
  const sameReference =
    source.ref === undefined || target.ref === undefined
      ? source.kind === target.kind && source.name === target.name
      : source.ref === target.ref;
  if (sameReference) return null;

  if (source.kind === 'tag' || target.kind === 'tag' || target.ref?.startsWith('refs/remotes/')) {
    return 'compare-only';
  }

  return 'merge-rebase-compare';
}

/** Un destino local explícito permite preparar un merge incluso con HEAD desacoplado. */
export function canDropReference(source: DragRef, target: DragRef, headBranch: string | null) {
  const offer = integrationOffer(source, target);
  return (
    offer !== null &&
    (headBranch !== null ||
      (offer === 'merge-rebase-compare' && target.ref?.startsWith('refs/heads/') === true))
  );
}
