import { describe, expect, it } from 'vitest';

import { initialWorkingRatios } from './workingLayout';

describe('initialWorkingRatios', () => {
  it('reserves usable references and a composer at the native minimum', () => {
    const ratios = initialWorkingRatios(900);
    const remaining = 900 * (1 - ratios.refs);

    expect(900 * ratios.refs).toBeCloseTo(200);
    expect(remaining * (1 - ratios.details)).toBeCloseTo(280);
    expect(remaining * ratios.details).toBeCloseTo(420);
  });

  it('gives wide windows to the central work area rather than stretching both sidebars', () => {
    const ratios = initialWorkingRatios(2560);
    const remaining = 2560 * (1 - ratios.refs);

    expect(2560 * ratios.refs).toBeCloseTo(320);
    expect(remaining * (1 - ratios.details)).toBeCloseTo(420);
    expect(remaining * ratios.details).toBeCloseTo(1820);
  });

  it.each([0, -1, Number.NaN, Number.POSITIVE_INFINITY])(
    'handles an unavailable width: %s',
    (width) => {
      expect(initialWorkingRatios(width)).toEqual(initialWorkingRatios(1280));
    },
  );
});
